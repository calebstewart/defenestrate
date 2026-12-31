//! Reading a directory. Nothing here, or anywhere in this crate, writes to the
//! file system.

use std::{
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
}

pub fn scan(path: &Path) -> io::Result<Listing> {
    let path = path.canonicalize()?;
    let mut entries = Vec::new();
    for entry in fs::read_dir(&path)? {
        // One entry vanishing or being unreadable must not hide the others.
        let Ok(entry) = entry else { continue };
        let name = entry.file_name();
        if name.as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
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
        entries.push(Entry { name, kind });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Listing { path, entries })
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
    fn a_missing_directory_is_an_error() {
        assert!(scan(Path::new("/nowhere/at/all")).is_err());
    }
}
