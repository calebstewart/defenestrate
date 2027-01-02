//! What apps copy and paste, and the pages of your clipboard (`clipboard.rs`) between them.
//!
//! An app that copies something keeps it, and hands it out itself for as long as it can. We
//! read it once, for the page. Nobody waits for an app here: what we read from one and write
//! to another goes over pipes, each in a thread that gives up on an app that hangs.

use crate::{
    app::App,
    clipboard::{
        Live, News,
        history::{Copied, FILES, Gift, HTML, LARGEST, TEXT, files_in},
    },
    render::clipboard::Scan,
};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    io::{Errno, read, write},
    pipe::{PipeFlags, pipe_with},
    process::{Pid, PidfdFlags, pidfd_open},
};
use smithay::{
    delegate_ext_data_control,
    input::Seat,
    reexports::{
        calloop::{Interest, Mode, PostAction, generic::Generic},
        wayland_server::{Client, Resource},
    },
    wayland::selection::{
        SelectionHandler, SelectionSource, SelectionTarget,
        data_device::{
            SelectionRequestError, clear_data_device_selection,
            request_data_device_client_selection, set_data_device_focus, set_data_device_selection,
        },
        ext_data_control::{DataControlHandler, DataControlState},
    },
};
use std::{
    io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    sync::Arc,
    thread,
    time::Duration,
};

/// How long an app may take for its next byte.
pub const PATIENCE: Duration = Duration::from_secs(10);
/// How password managers mark what nobody is to keep.
const SECRET: &str = "x-kde-passwordManagerHint";
/// Which pictures we would rather have. Apps often offer many kinds of the same.
const PICTURES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];
/// No app has ever heard of this.
const NOTHING: &str = "application/x-defenestrate-nothing";

impl SelectionHandler for App {
    /// The number of a page.
    type SelectionUserData = u32;

    /// An app has copied something, or has nothing any more.
    fn new_selection(
        &mut self,
        to: SelectionTarget,
        source: Option<SelectionSource>,
        _: Seat<App>,
    ) {
        // What you have only marked is pasted with the middle button, and is no copy.
        if to != SelectionTarget::Clipboard {
            return;
        }
        let kinds = source.map(|source| source.mime_types());
        self.clipboard.stop_reading();
        let copy = self.clipboard.copies;
        // Smithay knows of it only after this.
        self.events.insert_idle(move |app| {
            if copy == app.clipboard.copies {
                app.copied(kinds);
            }
        });
    }

    /// Somebody pastes a page of ours.
    fn send_selection(
        &mut self,
        to: SelectionTarget,
        kind: String,
        fd: OwnedFd,
        _: Seat<App>,
        page: &u32,
    ) {
        if to != SelectionTarget::Clipboard || self.outside() {
            return;
        }
        let page = self.clipboard.history.get(*page);
        let Some(gift) = page.and_then(|page| page.what.give(&kind)) else {
            return;
        };
        let patience = self.clipboard.patience;
        in_a_thread(move || {
            if let Err(error) = hand_out(gift, &fd, patience) {
                tracing::debug!("something was not pasted: {error}");
            }
        });
    }
}

impl DataControlHandler for App {
    fn data_control_state(&self) -> &DataControlState {
        &self.protocols.data_control
    }
}

delegate_ext_data_control!(App);

/// A client of our own that never says anything. Smithay only notices that what was copied
/// has gone when somebody else is to be told about it.
pub struct Nobody {
    client: Client,
    /// It would be gone without.
    _end: UnixStream,
}

impl App {
    fn copied(&mut self, kinds: Option<Vec<String>>) {
        let Some(kinds) = kinds else {
            // Nobody else has anything now.
            return self.take_over();
        };
        let old = self.clipboard.live.take();
        if let Some(Live { page, .. }) = old {
            self.clipboard.history.forget_what_only_an_app_had(page);
        }
        self.clipboard.live = Some(Live {
            page: None,
            window: self.focused().map(|window| window.id),
            unread: None,
            pictures: Vec::new(),
        });
        if kinds.iter().any(|kind| kind == SECRET) {
            return self.seal(true);
        }
        self.seal(false);
        if self.outside() {
            // Once you are back in.
            if let Some(live) = &mut self.clipboard.live {
                live.unread = Some(kinds);
            }
            return;
        }
        self.read_new_copy(kinds);
    }

    /// You are back in, and an app has copied something meanwhile.
    pub fn read_missed_copy(&mut self) {
        let live = self.clipboard.live.as_mut();
        if let Some(kinds) = live.and_then(|live| live.unread.take()) {
            self.read_new_copy(kinds);
        }
    }

    fn read_new_copy(&mut self, kinds: Vec<String>) {
        let (from, at) = (self.who_copies(), self.clock.written("%-H:%M"));
        self.read_copy(&kinds, from, at);
        if let Some(live) = &mut self.clipboard.live
            && !wanted(&kinds)
                .iter()
                .any(|(part, _)| *part == Part::Picture)
        {
            live.pictures = kinds;
            live.pictures.retain(|kind| kind.starts_with("image/"));
        }
    }

    /// There was nothing in what we read, so there may be a picture. Or only the app can do
    /// something with it, if that is still there.
    pub fn read_rest(&mut self, from: String, at: String) {
        let Some(live) = &mut self.clipboard.live else {
            return;
        };
        let pictures = std::mem::take(&mut live.pictures);
        if !pictures.is_empty() {
            return self.read_copy(&pictures, from, at);
        }
        self.add_page(only_theirs(&from), &from, &at);
        self.look_after_copy();
    }

    fn read_copy(&mut self, kinds: &[String], from: String, at: String) {
        let copy = self.clipboard.copies;
        let mut parts = Vec::new();
        for (part, kind) in wanted(kinds) {
            let Ok((ours, theirs)) = pipe_with(PipeFlags::CLOEXEC) else {
                break;
            };
            let asked = request_data_device_client_selection(&self.seat, kind.clone(), theirs);
            if asked.is_ok() {
                parts.push((part, kind, ours));
            }
        }
        // It hears from us once nobody wants it any more.
        let Ok((unwanted, wanted)) = pipe_with(PipeFlags::CLOEXEC) else {
            return;
        };
        self.clipboard.wanted = Some(wanted);
        let (news, patience) = (self.clipboard.news.clone(), self.clipboard.patience);
        in_a_thread(move || {
            let Some(what) = understand(parts, &unwanted, patience, &from) else {
                return;
            };
            // Nobody listens any more once we quit.
            let _ = news.send(News::Read {
                copy,
                what,
                from,
                at,
            });
        });
    }

    /// Have our page on top pasted from now on, if there is one.
    pub fn serve(&mut self) {
        let page = self.clipboard.history.pages.first();
        let (id, kinds) = page.map_or((0, Vec::new()), |page| (page.id, page.what.offers()));
        if kinds.is_empty() {
            clear_data_device_selection(&self.display, &self.seat);
        } else {
            set_data_device_selection(&self.display, &self.seat, kinds, id);
        }
    }

    /// Take over from an app that has gone, or that does not have its copy any more.
    pub fn look_after_copy(&mut self) {
        if self.clipboard.live.is_none() {
            return;
        }
        if self.clipboard.nobody.is_none() {
            self.clipboard.nobody = self.nobody();
        }
        let typing = self.keyboard.current_focus();
        let typing = typing.and_then(|surface| self.display.get_client(surface.id()).ok());
        if let Some(Nobody { client, .. }) = &self.clipboard.nobody {
            set_data_device_focus(&self.display, &self.seat, Some(client.clone()));
            set_data_device_focus(&self.display, &self.seat, typing);
        }
        self.see_whether_it_went();
    }

    fn nobody(&self) -> Option<Nobody> {
        let (ours, end) = UnixStream::pair().ok()?;
        let state = Arc::new(super::ClientState::default());
        let client = self.display.clone().insert_client(ours, state).ok()?;
        Some(Nobody { client, _end: end })
    }

    /// The same, as far as Smithay has noticed already.
    pub fn see_whether_it_went(&mut self) {
        if self.clipboard.live.is_none() {
            return;
        }
        let Ok((_, fd)) = pipe_with(PipeFlags::CLOEXEC) else {
            return;
        };
        let asked = request_data_device_client_selection(&self.seat, NOTHING.into(), fd);
        if matches!(asked, Err(SelectionRequestError::NoSelection)) {
            // An app that has just copied something may not have got that far.
            let copy = self.clipboard.copies;
            self.events.insert_idle(move |app| {
                if copy == app.clipboard.copies && app.clipboard.live.is_some() {
                    app.clipboard.stop_reading();
                    app.take_over();
                }
            });
        }
    }

    /// A window has closed. Of one that needs X11, what it copied stays with the program that
    /// stands between us, which has nothing to paste then and does not say so.
    pub fn copier_closed(&mut self, window: &crate::windows::AppWindow) {
        let live = self.clipboard.live.as_ref();
        if window.behind.is_none() || live.and_then(|live| live.window) != Some(window.id) {
            return;
        }
        let same = |other: &crate::windows::AppWindow| {
            other.behind.is_some() && (window.pid.is_none() || other.pid == window.pid)
        };
        if let Some(other) = self.windows.iter().find(|other| same(other)) {
            let id = other.id;
            if let Some(live) = &mut self.clipboard.live {
                live.window = Some(id);
            }
            return;
        }
        // It may go on without a window.
        let copy = self.clipboard.copies;
        if let Some(pid) = window.pid.and_then(|pid| Pid::from_raw(pid.cast_signed()))
            && let Ok(process) = pidfd_open(pid, PidfdFlags::empty())
        {
            let ended = Generic::new(process, Interest::READ, Mode::Level);
            let watched = self
                .events
                .insert_source(ended, move |_, _, app: &mut App| {
                    app.copier_ended(copy);
                    Ok(PostAction::Remove)
                });
            if watched.is_ok() {
                return;
            }
        }
        // Without its process nobody knows, and nothing could stand in for a secret.
        if window.pid.is_some() || !self.clipboard.secret {
            self.copier_ended(copy);
        }
    }

    fn copier_ended(&mut self, copy: u64) {
        if copy == self.clipboard.copies && self.clipboard.live.is_some() {
            self.clipboard.stop_reading();
            self.take_over();
        }
    }
}

fn in_a_thread(work: impl FnOnce() + Send + 'static) {
    if let Err(error) = thread::Builder::new().name("copying".into()).spawn(work) {
        tracing::warn!("nothing can be copied: {error}");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Files,
    Text,
    Html,
    Picture,
}

/// What we ask an app for that has all of these, and as what.
fn wanted(kinds: &[String]) -> Vec<(Part, String)> {
    let has = |kind: &&str| kinds.iter().any(|has| has == kind);
    let text = TEXT.iter().find(|kind| has(kind));
    let picture = PICTURES.iter().copied().find(has);
    let picture = picture.or_else(|| {
        let mut all = kinds.iter().map(String::as_str);
        all.find(|kind| kind.starts_with("image/"))
    });
    let mut all = Vec::new();
    all.extend(has(&FILES).then_some((Part::Files, FILES)));
    match (text, picture) {
        (Some(text), _) => {
            all.push((Part::Text, text));
            all.extend(has(&HTML).then_some((Part::Html, HTML)));
        }
        (None, Some(picture)) => all.push((Part::Picture, picture)),
        (None, None) => {}
    }
    all.into_iter()
        .map(|(part, kind)| (part, kind.to_owned()))
        .collect()
}

/// A page for what we have no way to show or keep.
fn only_theirs(from: &str) -> Copied {
    Copied::Theirs {
        title: "Something".into(),
        says: [
            format!("Only {from} knows what it is,"),
            "and can paste it".into(),
        ],
    }
}

#[derive(Debug)]
enum Trouble {
    /// Nobody wants it any more.
    Unwanted,
    Silent,
    TooLarge,
    Broken,
}

/// Read all there is of these, and make a page of it. None if nobody wants one any more.
fn understand(
    parts: Vec<(Part, String, OwnedFd)>,
    unwanted: &OwnedFd,
    patience: Duration,
    from: &str,
) -> Option<Copied> {
    if parts.is_empty() {
        return Some(only_theirs(from));
    }
    let title = |part| match part {
        Part::Files => "Files",
        Part::Text | Part::Html => "Text",
        Part::Picture => "Picture",
    };
    let mut text = None;
    let mut trouble = None;
    for (part, kind, fd) in parts {
        let bytes = match read_all(&fd, unwanted, patience) {
            Ok(bytes) => bytes,
            Err(Trouble::Unwanted) => return None,
            Err(error) => {
                let silent = matches!(error, Trouble::Silent);
                trouble.get_or_insert((part, error));
                if silent {
                    break;
                }
                continue;
            }
        };
        match part {
            Part::Files => {
                let files = files_in(&bytes);
                if !files.is_empty() {
                    return Some(Copied::files(files));
                }
            }
            Part::Text => text = Some(bytes).filter(|text| !text.is_empty()),
            Part::Html => {
                if let Some(text) = text {
                    return Some(Copied::text(&text, Some(bytes)));
                }
            }
            Part::Picture if bytes.is_empty() => {}
            Part::Picture => {
                let file = Arc::new(bytes);
                return Some(Copied::Picture {
                    mime: kind,
                    scan: Scan::read(&file),
                    file,
                });
            }
        }
    }
    if let Some(text) = text {
        return Some(Copied::text(&text, None));
    }
    Some(match trouble {
        Some((part, Trouble::TooLarge)) => Copied::Theirs {
            title: format!("{}, over {} MB", title(part), LARGEST >> 20),
            says: [
                "Too large to keep:".into(),
                format!("it goes when {from} does"),
            ],
        },
        Some((part, Trouble::Silent)) => Copied::Theirs {
            title: title(part).into(),
            says: [format!("{from} did not say"), "what it is".into()],
        },
        _ => Copied::Nothing,
    })
}

/// Seconds, for the kernel.
fn timespec(patience: Duration) -> Timespec {
    Timespec::try_from(patience).unwrap_or(Timespec {
        tv_sec: i64::MAX,
        tv_nsec: 0,
    })
}

fn read_all(from: &OwnedFd, unwanted: &OwnedFd, patience: Duration) -> Result<Vec<u8>, Trouble> {
    let (mut all, mut some) = (Vec::new(), vec![0; 64 << 10]);
    let patience = timespec(patience);
    loop {
        let mut fds = [
            PollFd::new(from, PollFlags::IN),
            PollFd::new(unwanted, PollFlags::empty()),
        ];
        match poll(&mut fds, Some(&patience)) {
            Ok(0) => return Err(Trouble::Silent),
            Ok(_) if !fds[1].revents().is_empty() => return Err(Trouble::Unwanted),
            Ok(_) => {}
            Err(Errno::INTR) => continue,
            Err(_) => return Err(Trouble::Broken),
        }
        match read(from, &mut some[..]) {
            Ok(0) => return Ok(all),
            Ok(count) if all.len() + count > LARGEST => return Err(Trouble::TooLarge),
            Ok(count) => all.extend_from_slice(&some[..count]),
            Err(Errno::INTR | Errno::AGAIN) => {}
            Err(_) => return Err(Trouble::Broken),
        }
    }
}

fn hand_out(gift: Gift, to: &OwnedFd, patience: Duration) -> io::Result<()> {
    let bytes = gift.bytes()?;
    write_all(&bytes, to, patience)
}

fn write_all(mut bytes: &[u8], to: impl AsFd, patience: Duration) -> io::Result<()> {
    // It may be a pipe that somebody reads slowly, or not at all.
    fcntl_setfl(&to, fcntl_getfl(&to)? | OFlags::NONBLOCK)?;
    let patience = timespec(patience);
    while !bytes.is_empty() {
        match write(&to, bytes) {
            Ok(count) => bytes = &bytes[count..],
            Err(Errno::INTR) => {}
            Err(Errno::AGAIN) => {
                let mut fds = [PollFd::new(&to, PollFlags::OUT)];
                match poll(&mut fds, Some(&patience)) {
                    Ok(0) => return Err(io::ErrorKind::TimedOut.into()),
                    Ok(_) | Err(Errno::INTR) => {}
                    Err(error) => return Err(error.into()),
                }
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Duration = Duration::from_millis(50);

    fn kinds(all: &[&str]) -> Vec<(Part, String)> {
        let all: Vec<String> = all.iter().map(|kind| kind.to_string()).collect();
        wanted(&all)
    }

    fn pipe() -> (OwnedFd, OwnedFd) {
        pipe_with(PipeFlags::CLOEXEC).unwrap()
    }

    /// The page for parts with this in them. None says nothing.
    fn page(parts: &[(Part, Option<&[u8]>)]) -> Option<Copied> {
        let (unwanted, _wanted) = pipe();
        let mut silent = Vec::new();
        let parts = parts.iter().map(|(part, says)| {
            let (ours, theirs) = pipe();
            match says {
                Some(says) => assert_eq!(write(&theirs, says), Ok(says.len())),
                None => silent.push(theirs),
            }
            (*part, "image/x".into(), ours)
        });
        let parts = parts.collect();
        understand(parts, &unwanted, SHORT, "GIMP")
    }

    #[test]
    fn it_asks_for_files_then_text_then_the_best_picture() {
        let image = |kind: &str| vec![(Part::Picture, kind.to_owned())];
        let firefox = ["text/html", "image/bmp", "image/jpeg", "image/png"];
        assert_eq!(kinds(&firefox), image("image/png"));
        assert_eq!(kinds(&["image/bmp"]), image("image/bmp"));
        let parts =
            |all: &[&str]| -> Vec<Part> { kinds(all).into_iter().map(|(part, _)| part).collect() };
        let cells = ["text/plain", "text/html", "image/png", "text/rtf"];
        assert_eq!(parts(&cells), [Part::Text, Part::Html]);
        let files = ["text/uri-list", "UTF8_STRING"];
        assert_eq!(parts(&files), [Part::Files, Part::Text]);
        assert!(kinds(&["application/x-cells"]).is_empty());
    }

    #[test]
    fn a_page_is_made_of_what_an_app_says() {
        use Part::*;
        let says = |parts: &[(Part, Option<&[u8]>)]| page(parts).unwrap().flag().0;
        assert_eq!(says(&[(Text, Some(b"hey\nyou"))]), "hey");
        // A link is no file.
        let link = (Files, Some(&b"https://calebstew.art\r\n"[..]));
        assert_eq!(says(&[link, (Text, Some(b"link"))]), "link");
        assert_eq!(says(&[(Files, Some(b"file:///a/b%20c"))]), "b c");
        assert_eq!(says(&[(Picture, Some(b"no picture"))]), "Picture");
        // The rest may hang.
        assert_eq!(says(&[(Text, Some(b"hey")), (Html, None)]), "hey");
        assert!(matches!(page(&[(Text, None)]), Some(Copied::Theirs { .. })));
        assert!(matches!(page(&[(Text, Some(b""))]), Some(Copied::Nothing)));
        // What is in the HTML is no text yet, but it is not that nobody wants it.
        let empty = [(Text, Some(&b""[..])), (Html, Some(b"<b></b>"))];
        assert!(matches!(page(&empty), Some(Copied::Nothing)));
        assert!(matches!(page(&[]), Some(Copied::Theirs { .. })));
    }

    #[test]
    fn nobody_waits_for_what_nobody_wants() {
        let ((from, _to), (unwanted, wanted)) = (pipe(), pipe());
        drop(wanted);
        let read = read_all(&from, &unwanted, Duration::MAX);
        assert!(matches!(read, Err(Trouble::Unwanted)));
    }

    #[test]
    fn too_much_is_left_with_its_app() {
        let ((from, to), (unwanted, _wanted)) = (pipe(), pipe());
        let writes = thread::spawn(move || write_all(&vec![7; LARGEST + (1 << 20)], to, PATIENCE));
        let read = read_all(&from, &unwanted, PATIENCE);
        assert!(matches!(read, Err(Trouble::TooLarge)));
        drop(from);
        assert!(writes.join().unwrap().is_err());
    }

    #[test]
    fn an_app_that_does_not_read_is_given_up_on() {
        let (_from, to) = pipe();
        let error = write_all(&vec![7; 1 << 20], to, SHORT).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }
}
