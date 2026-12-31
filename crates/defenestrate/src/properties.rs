//! What an open folder says about its file. Only reads.

use crate::{files::pretty, render::lift::grouped};
use defenestrate_world::{
    apps::data_dirs,
    room::{File, Look},
};
use rustix::{
    fs::{Access, access},
    process::getuid,
};
use std::{
    fs::{self, FileType, Metadata},
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Each with what it is called.
pub type Properties = Vec<(String, String)>;

pub fn properties(file: &File) -> Properties {
    let mut all = Properties::new();
    let mut say = |what: &str, value: String| all.push((what.into(), value));
    if file.look != Look::Plain
        && let Ok(to) = fs::read_link(&file.path)
    {
        say("Leads to", pretty(&to));
    }
    match fs::metadata(&file.path) {
        Ok(stat) => {
            say("Kind", kind(&file.path, stat.file_type(), &data_dirs()));
            if stat.is_file() {
                say("Size", size(stat.len()));
            }
            if let Some(when) = stat.modified().ok().and_then(date) {
                say("Changed", when);
            }
            say("You may", rights(&file.path));
            if stat.uid() != getuid().as_raw() {
                say("Owner", owner(&stat));
            }
        }
        Err(_) if file.look == Look::Broken => say("Kind", "Symlink that leads nowhere".into()),
        Err(error) => say("Kind", crate::parcels::plain(&error)),
    }
    if let Some(dir) = file.path.parent() {
        say("In", pretty(dir));
    }
    all
}

pub fn size(bytes: u64) -> String {
    let mut size = bytes as f64;
    if bytes == 1 {
        return "1 byte".into();
    }
    if bytes < 1000 {
        return format!("{bytes} bytes");
    }
    let mut unit = "";
    for next in ["kB", "MB", "GB", "TB", "PB", "EB"] {
        // What would be rounded up to 1000 is one of the next.
        if size < 999.5 {
            break;
        }
        size /= 1000.0;
        unit = next;
    }
    if size < 9.95 {
        format!("{size:.1} {unit}")
    } else {
        format!("{} {unit}", grouped(size.round() as usize))
    }
}

fn date(when: SystemTime) -> Option<String> {
    let when = jiff::Timestamp::try_from(when).ok()?;
    let when = when.to_zoned_datetime(jiff::tz::TimeZone::system());
    Some(when.strftime("%-d %B %Y, %H:%M").to_string())
}

fn rights(path: &Path) -> String {
    let may = |what| access(path, what).is_ok();
    match (may(Access::READ_OK), may(Access::WRITE_OK)) {
        (true, true) => "read and change it",
        (true, false) => "only read it",
        (false, true) => "only write to it",
        (false, false) => "neither read nor change it",
    }
    .into()
}

fn owner(stat: &Metadata) -> String {
    let id = stat.uid().to_string();
    let users = fs::read_to_string("/etc/passwd").unwrap_or_default();
    let name = users.lines().find_map(|line| {
        let mut fields = line.split(':');
        let name = fields.next()?;
        (fields.nth(1)? == id).then(|| name.to_owned())
    });
    name.unwrap_or(format!("user {id}"))
}

fn kind(path: &Path, file: FileType, dirs: &[PathBuf]) -> String {
    let special = [
        (file.is_fifo(), "Pipe"),
        (file.is_socket(), "Socket"),
        (file.is_char_device() || file.is_block_device(), "Device"),
        (file.is_dir(), "Directory"),
    ];
    if let Some((_, what)) = special.into_iter().find(|(is, _)| *is) {
        return what.into();
    }
    kind_by_name(path, dirs)
}

/// Of a regular file.
pub fn kind_by_name(path: &Path, dirs: &[PathBuf]) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if let Some(what) = known_kind(&name, dirs) {
        return what;
    }
    match path.extension() {
        Some(ending) => format!("{} file", ending.display().to_string().to_uppercase()),
        None => "File".into(),
    }
}

/// As the system's list of kinds of files has it, from the name alone.
fn known_kind(name: &str, dirs: &[PathBuf]) -> Option<String> {
    let lower = name.to_lowercase();
    // The heaviest rule counts, and of those the longest.
    let mut best: Option<((u32, usize), String)> = None;
    for dir in dirs {
        let rules = fs::read_to_string(dir.join("mime/globs2")).unwrap_or_default();
        for rule in rules.lines().filter(|line| !line.starts_with('#')) {
            let mut fields = rule.split(':');
            let (Some(weight), Some(mime), Some(glob)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let exact = fields.next().is_some_and(|flags| flags.contains("cs"));
            let name = if exact { name } else { &lower };
            let fits = match glob.strip_prefix('*') {
                Some(end) if !end.contains(['*', '?', '[']) => name.ends_with(end),
                Some(_) => false,
                None => name == glob,
            };
            let rank = (weight.parse().unwrap_or(0), glob.len());
            if fits && best.as_ref().is_none_or(|(other, _)| rank > *other) {
                best = Some((rank, mime.to_owned()));
            }
        }
    }
    let (_, mime) = best?;
    dirs.iter().find_map(|dir| {
        let about = fs::read_to_string(dir.join(format!("mime/{mime}.xml"))).ok()?;
        // The one with no language is English.
        let (_, rest) = about.split_once("<comment>")?;
        let (what, _) = rest.split_once("</comment>")?;
        let what = what.replace("&amp;", "&");
        let mut letters = what.chars();
        let first = letters.next()?;
        Some(first.to_uppercase().chain(letters).collect())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_short() {
        for (bytes, says) in [
            (0, "0 bytes"),
            (1, "1 byte"),
            (999, "999 bytes"),
            (1000, "1.0 kB"),
            (2_411_724, "2.4 MB"),
            (18_230, "18 kB"),
            (999_700, "1.0 MB"),
            (4_000_000_000, "4.0 GB"),
        ] {
            assert_eq!(size(bytes), says);
        }
    }

    #[test]
    fn knows_kinds_by_name() {
        let tmp = tempfile::tempdir().unwrap();
        let mime = tmp.path().join("mime");
        fs::create_dir_all(mime.join("application")).unwrap();
        fs::create_dir_all(mime.join("text")).unwrap();
        let rules = "# a comment\n50:application/pdf:*.pdf\n50:application/gz:*.gz\n\
                     50:application/tgz:*.tar.gz\n50:text/make:makefile\n50:text/c:*.C:cs\n";
        fs::write(mime.join("globs2"), rules).unwrap();
        for (file, what) in [
            ("application/pdf", "PDF document"),
            ("application/tgz", "tar &amp; gzip"),
            ("text/make", "Makefile"),
            ("text/c", "C++ source"),
        ] {
            let about = format!("<comment xml:lang=\"de\">x</comment><comment>{what}</comment>");
            fs::write(mime.join(format!("{file}.xml")), about).unwrap();
        }
        let dirs = [tmp.path().to_owned()];
        let kind = |name: &str| known_kind(name, &dirs);
        assert_eq!(kind("Report.PDF").as_deref(), Some("PDF document"));
        assert_eq!(kind("a.tar.gz").as_deref(), Some("Tar & gzip"));
        assert_eq!(kind("Makefile").as_deref(), Some("Makefile"));
        assert_eq!(kind("a.C").as_deref(), Some("C++ source"));
        assert_eq!(kind("a.c"), None);
    }

    #[test]
    fn tells_what_there_is_to_tell() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("notes.qqq");
        fs::write(&path, "hello").unwrap();
        let link = tmp.path().join("link.txt");
        std::os::unix::fs::symlink("nowhere", &link).unwrap();
        let of = |path: &Path, look| {
            properties(&File {
                name: path.file_name().unwrap().into(),
                path: path.to_owned(),
                look,
            })
        };
        let plain = of(&path, Look::Plain);
        let names: Vec<_> = plain.iter().map(|(what, _)| what.as_str()).collect();
        assert_eq!(names, ["Kind", "Size", "Changed", "You may", "In"]);
        assert_eq!(plain[0].1, "QQQ file");
        assert_eq!(plain[1].1, "5 bytes");
        let broken = of(&link, Look::Broken);
        assert_eq!(broken[0], ("Leads to".into(), "nowhere".into()));
        assert_eq!(broken.len(), 3);
    }
}
