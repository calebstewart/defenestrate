//! The pages of the clipboard, the one on top first, and how many there may be.

use crate::{
    disk::{Named, Seen},
    files::pretty,
    keepsakes::Negative,
    render::clipboard::{Kind, NAMES, Page as Sheet, START, Scan, Shows},
};
use defenestrate_world::clerk::plain;
use std::{
    cell::OnceCell,
    fs::File,
    io,
    os::unix::ffi::OsStrExt,
    path::Path,
    sync::{Arc, Mutex},
};

/// How many pages there are at most, and how large one and all of them may be.
const PAGES: usize = 30;
pub const LARGEST: usize = 64 << 20;
const ALL: usize = 256 << 20;

/// What apps call text.
pub const TEXT: [&str; 5] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "TEXT",
    "STRING",
];
pub const HTML: &str = "text/html";
pub const FILES: &str = "text/uri-list";
/// What GNOME's file manager wants to know besides: whether they were copied or cut.
const COPIED_FILES: &str = "x-special/gnome-copied-files";

/// What is on a page.
pub enum Copied {
    Text {
        text: Arc<Vec<u8>>,
        html: Option<Arc<Vec<u8>>>,
        lines: usize,
    },
    Picture {
        mime: String,
        file: Arc<Vec<u8>>,
        /// None if it is of a kind that we cannot read.
        scan: Option<Scan>,
    },
    /// Each with whether it is gone.
    Files(Vec<(Seen, bool)>),
    Photo {
        negative: Arc<Mutex<Negative>>,
        place: String,
        scan: Option<Scan>,
        size: usize,
    },
    Tape {
        file: Arc<File>,
        seen: Seen,
        gone: bool,
        /// Its name goes with this.
        _named: Named,
        /// Where and when it is of, and how long it is.
        label: [String; 3],
    },
    /// Only its app has it: what it is, and why.
    Theirs { title: String, says: [String; 2] },
    /// The app had nothing to say.
    Nothing,
}

impl Copied {
    pub fn text(text: &[u8], html: Option<Vec<u8>>) -> Copied {
        let text = String::from_utf8_lossy(text).into_owned();
        Copied::Text {
            lines: text.trim_end().matches('\n').count() + 1,
            text: Arc::new(text.into_bytes()),
            html: html.filter(|html| !html.is_empty()).map(Arc::new),
        }
    }

    pub fn files(files: Vec<Seen>) -> Copied {
        let gone = |file: Seen| {
            let gone = !file.is_there();
            (file, gone)
        };
        Copied::Files(files.into_iter().map(gone).collect())
    }

    /// Whether it is this again.
    fn is(&self, other: &Copied) -> bool {
        match (self, other) {
            (Copied::Text { text: a, .. }, Copied::Text { text: b, .. }) => a == b,
            (Copied::Picture { file: a, .. }, Copied::Picture { file: b, .. }) => a == b,
            (Copied::Files(a), Copied::Files(b)) => {
                let (a, b) = (
                    a.iter().map(|(file, _)| file),
                    b.iter().map(|(file, _)| file),
                );
                a.eq(b)
            }
            (Copied::Photo { negative: a, .. }, Copied::Photo { negative: b, .. }) => {
                Arc::ptr_eq(a, b)
            }
            (Copied::Tape { file: a, .. }, Copied::Tape { file: b, .. }) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    pub fn is_photo(&self, this: &Arc<Mutex<Negative>>) -> bool {
        matches!(self, Copied::Photo { negative, .. } if Arc::ptr_eq(negative, this))
    }

    pub fn is_tape(&self, this: &Arc<File>) -> bool {
        matches!(self, Copied::Tape { file, .. } if Arc::ptr_eq(file, this))
    }

    pub fn is_file(&self, this: &Seen) -> bool {
        matches!(self, Copied::Files(files) if matches!(&files[..], [(file, _)] if file == this))
    }

    /// How much memory it takes.
    fn size(&self) -> usize {
        match self {
            Copied::Text { text, html, .. } => {
                text.len() + html.as_ref().map_or(0, |html| html.len())
            }
            Copied::Picture { file, .. } => file.len(),
            Copied::Photo { size, .. } => *size,
            _ => 0,
        }
    }

    /// The files it is, whether they are there or not.
    fn seen(&self) -> Vec<Seen> {
        match self {
            Copied::Files(files) => files.iter().map(|(file, _)| file.clone()).collect(),
            Copied::Tape { seen, .. } => vec![seen.clone()],
            _ => Vec::new(),
        }
    }

    /// Nothing of it can be pasted any more.
    pub fn is_gone(&self) -> bool {
        match self {
            Copied::Files(files) => files.iter().all(|(_, gone)| *gone),
            Copied::Tape { gone, .. } => *gone,
            _ => false,
        }
    }

    /// All the types it can be pasted as.
    pub fn offers(&self) -> Vec<String> {
        let mut all: Vec<&str> = Vec::new();
        match self {
            Copied::Text { html, .. } => {
                all.extend(TEXT);
                all.extend(html.is_some().then_some(HTML));
            }
            Copied::Picture { mime, .. } => all.push(mime),
            Copied::Files(_) | Copied::Tape { .. } if !self.is_gone() => {
                all.extend([FILES, COPIED_FILES]);
                all.extend(TEXT);
            }
            Copied::Photo { .. } => all.push("image/png"),
            _ => {}
        }
        all.into_iter().map(str::to_owned).collect()
    }

    /// What is pasted as this type.
    pub fn give(&self, mime: &str) -> Option<Gift> {
        let text = TEXT.contains(&mime);
        match self {
            Copied::Text { text: own, .. } if text => Some(Gift::Ready(own.clone())),
            Copied::Text { html, .. } if mime == HTML => html.clone().map(Gift::Ready),
            Copied::Picture {
                mime: own, file, ..
            } if mime == own => Some(Gift::Ready(file.clone())),
            Copied::Photo { negative, .. } if mime == "image/png" => {
                Some(Gift::Photo(negative.clone()))
            }
            Copied::Files(_) | Copied::Tape { .. } if text => {
                Some(Gift::Files(self.seen(), List::Paths))
            }
            Copied::Files(_) | Copied::Tape { .. } => match mime {
                FILES => Some(Gift::Files(self.seen(), List::Addresses)),
                COPIED_FILES => Some(Gift::Files(self.seen(), List::Gnome)),
                _ => None,
            },
            _ => None,
        }
    }

    /// What its flag says.
    pub fn flag(&self) -> (String, Kind) {
        match self {
            Copied::Text { text, .. } => {
                let text = start(text);
                let mut lines = text.lines().map(str::trim);
                let first = lines.find(|line| !line.is_empty()).unwrap_or("Blank");
                (plain(first, 24), Kind::Text)
            }
            Copied::Picture { scan, .. } => {
                let size = scan
                    .as_ref()
                    .map(|scan| format!("Picture, {}", size_of(scan)));
                (size.unwrap_or_else(|| "Picture".into()), Kind::Picture)
            }
            Copied::Files(files) => {
                let first = files.first().map(|(file, _)| name_of(&file.path));
                let first = first.unwrap_or_default();
                let says = match files.len() {
                    0 | 1 => plain(&first, 24),
                    n => format!("{} and {} more", plain(&first, 15), n - 1),
                };
                (says, Kind::Files)
            }
            Copied::Photo { place, .. } => (plain(&format!("Photo of {place}"), 24), Kind::Picture),
            Copied::Tape { label, .. } => {
                (plain(&format!("Tape of {}", label[0]), 24), Kind::Files)
            }
            Copied::Theirs { title, .. } => (title.clone(), Kind::Picture),
            Copied::Nothing => (String::new(), Kind::Text),
        }
    }

    fn shows(&self) -> Shows {
        match self {
            Copied::Text { text, lines, .. } => Shows::Text {
                start: start(text).into_owned(),
                lines: *lines,
            },
            Copied::Picture { mime, scan, .. } => Shows::Picture {
                says: scan.as_ref().map_or_else(|| mime.clone(), size_of),
                scan: scan.clone(),
            },
            Copied::Files(files) => {
                let dir = |file: &Seen| file.path.parent().map(pretty).unwrap_or_default();
                let first = files.first().map(|(file, _)| dir(file)).unwrap_or_default();
                let together = files.iter().all(|(file, _)| dir(file) == first);
                let gone = self.is_gone();
                let more = files.len().saturating_sub(NAMES);
                let below = match (gone, together, more) {
                    (true, true, _) => format!("No longer in {first}"),
                    (true, false, _) => "No longer there".into(),
                    (_, true, 0) => format!("In {first}"),
                    (_, true, more) => format!("and {more} more, in {first}"),
                    (_, false, 0) => "From several places".into(),
                    (_, false, more) => format!("and {more} more, from several places"),
                };
                let names = files.iter().take(NAMES);
                Shows::Files {
                    names: names
                        .map(|(file, gone)| (name_of(&file.path), *gone))
                        .collect(),
                    below,
                    gone,
                }
            }
            Copied::Photo { scan, place, .. } => Shows::Photo {
                scan: scan.clone(),
                says: format!("Photo of {place}"),
            },
            Copied::Tape {
                seen, gone: true, ..
            } => Shows::Files {
                names: vec![(name_of(&seen.path), true)],
                below: "Somebody moved it away".into(),
                gone: true,
            },
            Copied::Tape { label, .. } => {
                let [place, date, length] = label.clone();
                Shows::Tape {
                    says: format!("{length}, as an MP4 file"),
                    place,
                    date,
                    length,
                }
            }
            Copied::Theirs { title, says } => Shows::Note {
                title: title.clone(),
                says: says.clone(),
            },
            Copied::Nothing => Shows::Nothing,
        }
    }
}

/// Something to paste.
pub enum Gift {
    Ready(Arc<Vec<u8>>),
    /// It may yet have to be made.
    Photo(Arc<Mutex<Negative>>),
    /// Those that are there, which may take a while to find out.
    Files(Vec<Seen>, List),
}

/// How files are pasted.
#[derive(Debug, Clone, Copy)]
pub enum List {
    /// As text.
    Paths,
    Addresses,
    Gnome,
}

impl Gift {
    pub fn bytes(self) -> io::Result<Arc<Vec<u8>>> {
        match self {
            Gift::Ready(bytes) => Ok(bytes),
            Gift::Photo(negative) => crate::keepsakes::developed(&negative).map(Arc::new),
            Gift::Files(files, list) => {
                let there = files.iter().filter(|file| file.is_there());
                let paths: Vec<&Path> = there.map(|file| &*file.path).collect();
                let addresses = || paths.iter().map(|path| uri(path));
                Ok(Arc::new(match list {
                    List::Paths => {
                        let all: Vec<&[u8]> =
                            paths.iter().map(|p| p.as_os_str().as_bytes()).collect();
                        all.join(&b'\n')
                    }
                    List::Addresses => {
                        let all: String =
                            addresses().flat_map(|uri| [uri, "\r\n".into()]).collect();
                        all.into_bytes()
                    }
                    // Never as cut: pasting moves nothing.
                    List::Gnome => {
                        let all: Vec<String> = addresses().collect();
                        format!("copy\n{}", all.join("\n")).into_bytes()
                    }
                }))
            }
        }
    }
}

/// As much of a text as could be seen.
fn start(text: &[u8]) -> std::borrow::Cow<'_, str> {
    let mut end = text.len().min(START);
    // Not in the middle of a letter.
    while end < text.len() && text[end] & 0xc0 == 0x80 {
        end -= 1;
    }
    String::from_utf8_lossy(&text[..end])
}

fn size_of(scan: &Scan) -> String {
    format!("{} × {}", scan.size.0, scan.size.1)
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .display()
        .to_string()
}

fn uri(path: &Path) -> String {
    let mut all = String::from("file://");
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' => {
                all.push(char::from(*byte));
            }
            other => all.push_str(&format!("%{other:02X}")),
        }
    }
    all
}

/// The files in a list of addresses.
pub fn files_in(list: &[u8]) -> Vec<Seen> {
    let lines = list.split(|byte| matches!(byte, b'\n' | b'\r' | 0));
    let files = lines.filter_map(|line| {
        let rest = line.strip_prefix(b"file://")?;
        // The name of this computer may come first.
        let rest = &rest[rest.iter().position(|byte| *byte == b'/')?..];
        let (mut path, mut at) = (Vec::with_capacity(rest.len()), 0);
        while let Some(byte) = rest.get(at) {
            let hex = rest.get(at + 1..at + 3).filter(|_| *byte == b'%');
            let hex = hex.and_then(|hex| std::str::from_utf8(hex).ok());
            match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                Some(byte) => {
                    path.push(byte);
                    at += 3;
                }
                None => {
                    path.push(*byte);
                    at += 1;
                }
            }
        }
        (!path.contains(&0)).then(|| Seen::look(Path::new(std::ffi::OsStr::from_bytes(&path))))
    });
    files.collect()
}

pub struct Page {
    pub id: u32,
    pub what: Copied,
    from: String,
    at: String,
    /// What is seen of it, until that changes.
    sheet: OnceCell<Sheet>,
}

impl Page {
    pub fn sheet(&self) -> &Sheet {
        self.sheet.get_or_init(|| Sheet {
            shows: self.what.shows(),
            foot: format!("From {}, {}", self.from, self.at),
        })
    }
}

/// The files of some pages, by the numbers of those.
pub type Files = Vec<(u32, Vec<Seen>)>;
/// The same, each with whether it is gone.
pub type Checked = Vec<(u32, Vec<(Seen, bool)>)>;

/// Look at all of these. That may take long, or for good if a disk does not answer.
pub fn check(files: Files) -> Checked {
    let gone = |file: Seen| {
        let gone = !file.is_there();
        (file, gone)
    };
    let all = files.into_iter();
    all.map(|(page, files)| (page, files.into_iter().map(gone).collect()))
        .collect()
}

#[derive(Default)]
pub struct History {
    pub pages: Vec<Page>,
    next: u32,
}

impl History {
    pub fn get(&self, id: u32) -> Option<&Page> {
        self.pages.iter().find(|page| page.id == id)
    }

    /// Put this on top. Gives the number of its page.
    pub fn add(&mut self, what: Copied, from: &str, at: &str) -> u32 {
        let same = self.pages.iter().position(|page| page.what.is(&what));
        let (id, what) = match same.map(|same| self.pages.remove(same)) {
            // What was seen of the photo stays seen.
            Some(Page {
                id,
                what: old @ Copied::Photo { .. },
                ..
            }) => (id, old),
            // Whoever pasted a tape knows it by the name it has.
            Some(Page {
                id,
                what: old @ Copied::Tape { gone: false, .. },
                ..
            }) => (id, old),
            Some(old) => (old.id, what),
            None => {
                self.next += 1;
                (self.next, what)
            }
        };
        let page = Page {
            id,
            what,
            from: from.into(),
            at: at.into(),
            sheet: OnceCell::new(),
        };
        self.pages.insert(0, page);
        self.trim(PAGES, ALL);
        id
    }

    /// The oldest go until there is room for the rest.
    fn trim(&mut self, pages: usize, most: usize) {
        let all = |pages: &[Page]| pages.iter().map(|page| page.what.size()).sum::<usize>();
        while self.pages.len() > 1 && (self.pages.len() > pages || all(&self.pages) > most) {
            self.pages.pop();
        }
    }

    pub fn raise(&mut self, id: u32) {
        if let Some(at) = self.pages.iter().position(|page| page.id == id) {
            let page = self.pages.remove(at);
            self.pages.insert(0, page);
        }
    }

    pub fn tear(&mut self, id: u32) {
        self.pages.retain(|page| page.id != id);
    }

    /// This page is worth nothing without its app, if it is one of those.
    pub fn forget_what_only_an_app_had(&mut self, page: Option<u32>) {
        let theirs = |page: &Page| matches!(page.what, Copied::Theirs { .. });
        self.pages.retain(|p| Some(p.id) != page || !theirs(p));
    }

    /// Whether this is a photo that nobody has looked at yet.
    pub fn unseen(&self, id: u32) -> bool {
        let page = self.get(id);
        page.is_some_and(|page| matches!(page.what, Copied::Photo { size: 0, .. }))
    }

    pub fn scanned(&mut self, id: u32, seen: Option<Scan>, bytes: usize) {
        if let Some(page) = self.pages.iter_mut().find(|page| page.id == id)
            && let Copied::Photo { scan, size, .. } = &mut page.what
        {
            (*scan, *size) = (seen, bytes);
            page.sheet.take();
        }
        self.trim(PAGES, ALL);
    }

    /// All the files there are on it.
    pub fn files(&self) -> Files {
        let pages = self.pages.iter().map(|page| (page.id, page.what.seen()));
        pages.filter(|(_, files)| !files.is_empty()).collect()
    }

    /// Somebody has looked at the files. True if any came or went.
    pub fn checked(&mut self, all: Checked) -> bool {
        let mut changed = false;
        for (id, files) in all {
            let Some(page) = self.pages.iter_mut().find(|page| page.id == id) else {
                continue;
            };
            let mut differs = false;
            let mut heed = |own: &Seen, gone: &mut bool, (file, now): (Seen, bool)| {
                // It may have been followed somewhere else meanwhile.
                if *own == file {
                    differs |= std::mem::replace(gone, now) != now;
                }
            };
            match &mut page.what {
                Copied::Files(own) => {
                    for ((own, gone), file) in own.iter_mut().zip(files) {
                        heed(own, gone, file);
                    }
                }
                Copied::Tape { seen, gone, .. } => {
                    for file in files {
                        heed(seen, gone, file);
                    }
                }
                _ => {}
            }
            if differs {
                page.sheet.take();
                changed = true;
            }
        }
        changed
    }

    /// This file is somewhere else from now on. True if it is on any page.
    pub fn follow(&mut self, from: &Seen, to: &Path) -> bool {
        let mut any = false;
        for page in &mut self.pages {
            if let Copied::Files(files) = &mut page.what {
                for (file, gone) in files.iter_mut().filter(|(file, _)| file == from) {
                    (*file, *gone) = (Seen::look(to), false);
                    any = true;
                    page.sheet.take();
                }
            }
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn text(text: &str) -> Copied {
        Copied::text(text.as_bytes(), None)
    }

    fn flags(history: &History) -> Vec<String> {
        history
            .pages
            .iter()
            .map(|page| page.what.flag().0)
            .collect()
    }

    fn given(what: &Copied, mime: &str) -> String {
        let gift = what.give(mime).unwrap_or_else(|| panic!("no {mime}"));
        String::from_utf8(gift.bytes().unwrap().to_vec()).unwrap()
    }

    #[test]
    fn the_same_again_comes_back_on_top() {
        let mut history = History::default();
        let [a, b] = ["a", "b"].map(|says| history.add(text(says), "app", "9:51"));
        assert_ne!(a, b);
        assert_eq!(history.add(text("a"), "other", "9:52"), a);
        assert_eq!(flags(&history), ["a", "b"]);
        assert_eq!(history.pages[0].sheet().foot, "From other, 9:52");
        history.raise(b);
        assert_eq!(flags(&history), ["b", "a"]);
        history.tear(b);
        assert_eq!(flags(&history), ["a"]);
    }

    #[test]
    fn the_oldest_go_when_there_are_too_many_or_they_are_too_large() {
        let mut history = History::default();
        for n in 0..40 {
            history.add(text(&format!("page {n}")), "app", "");
        }
        assert_eq!(history.pages.len(), PAGES);
        assert_eq!(flags(&history)[..2], ["page 39", "page 38"]);
        history.trim(PAGES, 7 * 3);
        assert_eq!(flags(&history), ["page 39", "page 38", "page 37"]);
        // The one that gets pasted stays whatever it is.
        history.trim(PAGES, 1);
        assert_eq!(flags(&history), ["page 39"]);
    }

    #[test]
    fn files_are_pasted_as_themselves_and_never_moved() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        for name in ["a b.txt", "ü%.txt"] {
            fs::write(at(name), name).unwrap();
        }
        let list = format!(
            "# a comment\r\nfile://localhost{}\r\n{}\r\nhttps://calebstew.art\r\n",
            at("a b.txt").display().to_string().replace(' ', "%20"),
            uri(&at("ü%.txt"))
        );
        let files = files_in(list.as_bytes());
        let paths: Vec<_> = files.iter().map(|file| file.path.clone()).collect();
        assert_eq!(paths, [at("a b.txt"), at("ü%.txt")]);
        let mut history = History::default();
        history.add(Copied::files(files), "files", "");
        let what = &history.pages[0].what;
        let (a, b) = (uri(&at("a b.txt")), uri(&at("ü%.txt")));
        assert!(a.ends_with("/a%20b.txt") && b.ends_with("/%C3%BC%25.txt"));
        assert_eq!(given(what, FILES), format!("{a}\r\n{b}\r\n"));
        assert_eq!(given(what, COPIED_FILES), format!("copy\n{a}\n{b}"));
        let plain = format!("{}\n{}", at("a b.txt").display(), at("ü%.txt").display());
        assert_eq!(given(what, "text/plain"), plain);

        // Of several, those that are left.
        let moved = Seen::look(&at("a b.txt"));
        fs::remove_file(at("ü%.txt")).unwrap();
        let look = |history: &mut History| history.checked(check(history.files()));
        assert!(look(&mut history) && !look(&mut history));
        assert_eq!(given(&history.pages[0].what, FILES), format!("{a}\r\n"));
        // One that you dropped elsewhere is followed.
        fs::rename(at("a b.txt"), at("c")).unwrap();
        assert!(history.follow(&moved, &at("c")));
        let what = &history.pages[0].what;
        assert_eq!(given(what, FILES), format!("{}\r\n", uri(&at("c"))));
        fs::remove_file(at("c")).unwrap();
        assert!(look(&mut history));
        let what = &history.pages[0].what;
        assert!(what.is_gone() && what.offers().is_empty());
    }

    #[test]
    fn a_long_text_is_cut_between_letters() {
        let long = format!("{}ü\nend", "x".repeat(START - 1));
        let Shows::Text { start, lines } = text(&long).shows() else {
            panic!("no text");
        };
        assert_eq!((start.len(), lines), (START - 1, 2));
    }

    #[test]
    fn what_only_an_app_had_goes_with_it() {
        let mut history = History::default();
        let note = || Copied::Theirs {
            title: "Picture".into(),
            says: ["Too large to keep".into(), String::new()],
        };
        let old = history.add(text("a"), "app", "");
        let id = history.add(note(), "GIMP", "");
        history.forget_what_only_an_app_had(Some(old));
        assert_eq!(history.pages.len(), 2);
        history.forget_what_only_an_app_had(Some(id));
        assert_eq!(flags(&history), ["a"]);
    }
}
