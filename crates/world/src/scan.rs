//! Reading a directory. Nothing here, or anywhere in this crate, writes to the
//! file system.

use crate::room::{MAX_ROOM_DOORS, MAX_ROOM_PORTALS};
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Dir,
    File,
    /// A symlink to a directory, with its resolved target.
    DirLink(PathBuf),
    /// A symlink to anything else, with its resolved target.
    FileLink(PathBuf),
    /// A symlink whose target is missing, with the target as written.
    BrokenLink(PathBuf),
}

/// What an entry is in the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Door,
    Portal,
    Folder,
}

impl Kind {
    pub fn role(&self) -> Role {
        match self {
            Kind::Dir => Role::Door,
            Kind::DirLink(_) => Role::Portal,
            // Nothing says what a missing target was, so guess: files tend to
            // have an extension and directories do not.
            Kind::BrokenLink(to) if to.extension().is_none() => Role::Portal,
            _ => Role::Folder,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: OsString,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub path: PathBuf,
    /// Sorted by name. Hidden entries are left out, as `ls` does.
    pub entries: Vec<Entry>,
    /// Whether the directory above has too many ways out for doors.
    pub crowded_above: bool,
    /// Whether it is your home directory.
    pub home: bool,
}

/// Whether this many subdirectories and symlinks to directories are too many
/// for a room's walls.
pub fn crowded(dirs: usize, links: usize) -> bool {
    dirs > MAX_ROOM_DOORS || links > MAX_ROOM_PORTALS
}

/// Your home directory, if there is one.
pub fn home() -> Option<PathBuf> {
    env::home_dir()?.canonicalize().ok()
}

pub fn scan(path: &Path) -> io::Result<Listing> {
    let path = path.canonicalize()?;
    let mut entries = Vec::new();
    // One entry vanishing or being unreadable must not hide the others.
    entries.extend(fs::read_dir(&path)?.flatten().filter_map(look));
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let crowded_above = path.parent().is_some_and(is_crowded);
    Ok(Listing {
        home: home().as_ref() == Some(&path),
        path,
        entries,
        crowded_above,
    })
}

/// What a directory entry is, unless it is hidden or already gone.
fn look(entry: fs::DirEntry) -> Option<Entry> {
    let name = entry.file_name();
    if name.as_encoded_bytes().starts_with(b".") {
        return None;
    }
    let file_type = entry.file_type().ok()?;
    let kind = if file_type.is_dir() {
        Kind::Dir
    } else if file_type.is_symlink() {
        match entry.path().canonicalize() {
            Ok(target) if target.is_dir() => Kind::DirLink(target),
            Ok(target) => Kind::FileLink(target),
            Err(_) => Kind::BrokenLink(fs::read_link(entry.path()).unwrap_or_default()),
        }
    } else {
        Kind::File
    };
    Some(Entry { name, kind })
}

/// Counts no further than it has to. A directory you may not read is not
/// crowded as far as anyone can tell.
fn is_crowded(path: &Path) -> bool {
    let Ok(entries) = fs::read_dir(path) else {
        return false;
    };
    let (mut dirs, mut links) = (0, 0);
    entries.flatten().filter_map(look).any(|entry| {
        match entry.kind.role() {
            Role::Door => dirs += 1,
            Role::Portal => links += 1,
            Role::Folder => {}
        }
        crowded(dirs, links)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn sorts_entries_into_kinds() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("README"), "hi").unwrap();
        fs::write(root.join(".hidden"), "").unwrap();
        symlink("src", root.join("a-dir-link")).unwrap();
        symlink("README", root.join("file-link")).unwrap();
        symlink("/nowhere/at/all", root.join("gone")).unwrap();
        symlink("loop", root.join("loop")).unwrap();

        let listing = scan(&root).unwrap();
        let got: Vec<_> = listing
            .entries
            .iter()
            .map(|e| (e.name.to_str().unwrap(), e.kind.clone()))
            .collect();
        assert_eq!(
            got,
            [
                ("README", Kind::File),
                ("a-dir-link", Kind::DirLink(root.join("src"))),
                ("file-link", Kind::FileLink(root.join("README"))),
                ("gone", Kind::BrokenLink("/nowhere/at/all".into())),
                ("loop", Kind::BrokenLink("loop".into())),
                ("src", Kind::Dir),
            ]
        );
    }

    #[test]
    fn counts_the_ways_out_of_the_directory_above() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for i in 0..MAX_ROOM_DOORS {
            fs::create_dir(root.join(format!("d{i}"))).unwrap();
        }
        fs::create_dir(root.join(".hidden")).unwrap();
        fs::write(root.join("file"), "").unwrap();
        for i in 0..MAX_ROOM_PORTALS {
            symlink("d0", root.join(format!("l{i}"))).unwrap();
        }
        let above = || scan(&root.join("d0")).unwrap().crowded_above;
        assert!(!above());

        symlink("nowhere", root.join("l9")).unwrap();
        assert!(above(), "a fourth portal, though boarded up");
        fs::remove_file(root.join("l9")).unwrap();
        assert!(!above());
        fs::create_dir(root.join("d9")).unwrap();
        assert!(above(), "a seventh door");
    }

    #[test]
    fn a_missing_directory_is_an_error() {
        assert!(scan(Path::new("/nowhere/at/all")).is_err());
    }
}
