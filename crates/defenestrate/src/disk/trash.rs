//! What is in the trash: finding it, putting it back and deleting it for good, as
//! <https://specifications.freedesktop.org/trash/latest/> has it.
//!
//! Other programs use the same directories at the same time, and on a disk from
//! elsewhere anyone may have made them. So:
//!
//! - A trash directory, its `files` and its `info` must be real directories of
//!   yours. A job opens them once, and after that goes through those open
//!   directories, not by path. In between none is open, or nobody could unmount
//!   the disk.
//! - What is deleted first gets out of `files`, into `expunged` beside it, with one
//!   rename. Only if it still is what we listed does the rest follow. Else it goes
//!   back. So a directory is in the trash whole, or not at all.
//! - Nothing is followed on the way down: no symlinks and no mounts.
//! - A note is believed only as far as it may be. See `origin`.
//! - A note without a file is left alone, since whoever puts something in the trash
//!   writes the note first.

#![expect(clippy::disallowed_methods, reason = "disks have real time")]

use super::{
    Control, DIRECTORY, Identity, Original, Outcome, REGULAR, SYMLINK, Trouble, crosses,
    home_trash, identity, is, move_across, rename_new_at, stat_at, stat_open,
};
use jiff::civil::DateTime;
use rustix::{
    fd::{AsFd, BorrowedFd},
    fs::{
        Access, AtFlags, CWD, Dir, FileType, Mode, OFlags, ResolveFlags, Statx, accessat, inotify,
        mkdirat, open, openat, openat2, readlinkat, renameat, unlinkat,
    },
    io::Errno,
    process::getuid,
};
use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::PermissionsExt,
        },
    },
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

/// Notes are a few lines. Whatever is longer than this is none.
const LONGEST_NOTE: u64 = 64 << 10;
/// The same for the list of directories' sizes, which has many.
const LONGEST_LIST: u64 = 16 << 20;
/// How long a disk gets to say what is in its trash.
const PATIENCE: Duration = Duration::from_secs(3);
/// How far down we look when adding up a directory. Each level is an open file.
const DEEPEST: usize = 100;

const LOOK: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::NOCTTY)
    .union(OFlags::CLOEXEC);

/// Which disks may have a trash of their own.
#[derive(Debug, Clone)]
pub enum Mounts {
    /// All that are mounted.
    System,
    /// These. For tests, which must stay out of yours.
    Only(Vec<PathBuf>),
}

impl Mounts {
    /// Their topmost directories.
    fn tops(&self) -> Vec<PathBuf> {
        match self {
            Mounts::Only(tops) => tops.clone(),
            Mounts::System => {
                let table = fs::read("/proc/self/mountinfo").unwrap_or_default();
                let mounts = mounted(&table).filter(|(_, kind)| !NOT_DISKS.contains(kind));
                let mut tops: Vec<_> = mounts.map(|(top, _)| top).collect();
                tops.sort();
                tops.dedup();
                tops
            }
        }
    }
}

/// These hold no files of yours. Looking into the first would mount something.
const NOT_DISKS: [&[u8]; 22] = [
    b"autofs",
    b"binfmt_misc",
    b"bpf",
    b"cgroup",
    b"cgroup2",
    b"configfs",
    b"debugfs",
    b"devpts",
    b"devtmpfs",
    b"efivarfs",
    b"fuse.gvfsd-fuse",
    b"fuse.portal",
    b"fusectl",
    b"hugetlbfs",
    b"mqueue",
    b"nsfs",
    b"proc",
    b"pstore",
    b"ramfs",
    b"securityfs",
    b"sysfs",
    b"tracefs",
];

/// Where something is mounted, and what kind it is, by the kernel's table.
pub fn mounted(table: &[u8]) -> impl Iterator<Item = (PathBuf, &[u8])> {
    table.split(|b| *b == b'\n').filter_map(|line| {
        let mut fields = line.split(|b| *b == b' ');
        let top = fields.nth(4)?;
        // How many fields come before the dash differs.
        let kind = fields.skip_while(|field| *field != b"-").nth(1)?;
        Some((OsString::from_vec(unoctal(top)).into(), kind))
    })
}

/// Spaces and such are written like `\040` there.
fn unoctal(text: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((first, after)) = rest.split_first() {
        let digits = after.get(..3).and_then(|d| str::from_utf8(d).ok());
        let byte = digits.and_then(|d| u8::from_str_radix(d, 8).ok());
        match byte.filter(|_| *first == b'\\') {
            Some(byte) => {
                plain.push(byte);
                rest = &after[3..];
            }
            None => {
                plain.push(*first);
                rest = after;
            }
        }
    }
    plain
}

/// Where a trash directory is, and which one that was.
#[derive(Debug)]
struct Place {
    path: PathBuf,
    identity: Identity,
    /// What paths in its notes start from.
    base: PathBuf,
    /// It is for its own disk alone.
    own_disk: bool,
}

impl Place {
    /// Open it again, if it still is the same one.
    fn open(&self) -> Outcome<Can> {
        let cans = if self.own_disk {
            Can::on(&self.base)
        } else {
            Can::home(&self.path).into_iter().collect()
        };
        let mut cans = cans.into_iter();
        let same = cans.find(|can| can.place.identity == self.identity);
        same.ok_or(Trouble::Gone)
    }
}

/// One trash directory, open.
#[derive(Debug)]
struct Can {
    place: Arc<Place>,
    dir: OwnedFd,
    files: OwnedFd,
    info: OwnedFd,
}

/// A directory of yours in another, and no symlink to one.
fn yours(at: BorrowedFd, name: &Path) -> Option<OwnedFd> {
    let dir = openat(at, name, LOOK | OFlags::DIRECTORY, Mode::empty()).ok()?;
    let stat = stat_at(dir.as_fd(), Path::new(".")).ok()?;
    (stat.stx_uid == getuid().as_raw()).then_some(dir)
}

impl Can {
    fn open(
        at: BorrowedFd,
        name: &Path,
        path: PathBuf,
        base: &Path,
        own_disk: bool,
    ) -> Option<Can> {
        let dir = yours(at, name)?;
        let place = Place {
            path,
            identity: identity(&stat_at(dir.as_fd(), Path::new(".")).ok()?),
            base: base.to_owned(),
            own_disk,
        };
        Some(Can {
            place: Arc::new(place),
            files: yours(dir.as_fd(), "files".as_ref())?,
            info: yours(dir.as_fd(), "info".as_ref())?,
            dir,
        })
    }

    /// The one that files from your home's disk go to.
    fn home(path: &Path) -> Option<Can> {
        Can::open(CWD, path, path.to_owned(), path.parent()?, false)
    }

    /// Those on another disk. There may be two.
    fn on(top: &Path) -> Vec<Can> {
        let user = getuid().as_raw().to_string();
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let Ok(dir) = open(top, flags, Mode::empty()) else {
            return Vec::new();
        };
        let shared = openat(&dir, ".Trash", LOOK | OFlags::DIRECTORY, Mode::empty()).ok();
        // Without the sticky bit anyone could have put yours there.
        let shared = shared.filter(|shared| {
            let stat = stat_at(shared.as_fd(), Path::new("."));
            stat.is_ok_and(|stat| stat.stx_mode & 0o1000 != 0)
        });
        let shared = shared.and_then(|shared| {
            let path = top.join(".Trash").join(&user);
            Can::open(shared.as_fd(), user.as_ref(), path, top, true)
        });
        let name = format!(".Trash-{user}");
        let own = Can::open(dir.as_fd(), name.as_ref(), top.join(&name), top, true);
        shared.into_iter().chain(own).collect()
    }

    fn list(&self) -> Vec<Thing> {
        let sizes = self.sizes();
        let names = names(self.files.as_fd()).unwrap_or_default();
        let things = names.into_iter().filter_map(|(entry, _)| {
            let stat = stat_at(self.files.as_fd(), entry.as_ref()).ok()?;
            let note = self.note(&entry);
            let origin = note
                .as_ref()
                .and_then(|note| origin(&note.path, &self.place.base, self.place.own_disk));
            let name = origin.as_ref().and_then(|path| path.file_name());
            let kind = if is(&stat, DIRECTORY) {
                Kind::Folder
            } else if is(&stat, SYMLINK) {
                let to = readlinkat(&self.files, &entry, Vec::new()).ok()?;
                Kind::Link(OsString::from_vec(to.into_bytes()).into())
            } else if is(&stat, REGULAR) {
                Kind::File
            } else {
                Kind::Special
            };
            let size = if kind == Kind::Folder {
                let known = sizes.get(&entry);
                let same = |(_, written): &&(u64, i64)| {
                    note.as_ref().is_some_and(|note| note.written == *written)
                };
                known.filter(same).map(|(size, _)| *size)
            } else {
                Some(stat.stx_size)
            };
            Some(Thing {
                name: name.unwrap_or(&entry).to_owned(),
                origin,
                when: note.as_ref().and_then(|note| note.when),
                kind,
                size,
                note: note.map(|note| note.identity),
                key: Key {
                    can: self.place.identity,
                    entry,
                    own: identity(&stat),
                },
                place: self.place.clone(),
            })
        });
        things.collect()
    }

    fn note(&self, entry: &OsStr) -> Option<Note> {
        let file = openat(&self.info, noted(entry), LOOK, Mode::empty()).ok()?;
        let file = File::from(file);
        let stat = stat_open(&file).ok()?;
        if !is(&stat, REGULAR) || stat.stx_size > LONGEST_NOTE {
            return None;
        }
        let mut text = Vec::new();
        file.take(LONGEST_NOTE).read_to_end(&mut text).ok()?;
        let (path, when) = read_note(&text)?;
        Some(Note {
            path,
            when,
            written: stat.stx_mtime.tv_sec,
            identity: identity(&stat),
        })
    }

    /// Sizes of directories in here, by the list that some programs keep: each
    /// with when its note was written.
    fn sizes(&self) -> HashMap<OsString, (u64, i64)> {
        let list = self.size_list().unwrap_or_default();
        let lines = list.split(|b| *b == b'\n').filter_map(size_line);
        lines.collect()
    }

    fn size_list(&self) -> Option<Vec<u8>> {
        let file = File::from(openat(&self.dir, SIZES, LOOK, Mode::empty()).ok()?);
        let stat = stat_open(&file).ok()?;
        let fits = is(&stat, REGULAR) && stat.stx_size <= LONGEST_LIST;
        let mut text = Vec::new();
        fits.then_some(file)?.read_to_end(&mut text).ok()?;
        Some(text)
    }

    /// Leave those out of that list that are gone. Another program may write it at
    /// the same time. Then one of us loses, which the specification allows for.
    fn tidy_sizes(&self) {
        let Some(list) = self.size_list() else {
            return;
        };
        let mut kept = Vec::with_capacity(list.len());
        for line in list.split_inclusive(|b| *b == b'\n') {
            let text = line.strip_suffix(b"\n").unwrap_or(line);
            let there = size_line(text)
                .is_some_and(|(name, _)| stat_at(self.files.as_fd(), name.as_ref()).is_ok());
            if there {
                kept.extend(line);
            }
        }
        if kept.len() == list.len() {
            return;
        }
        let draft = format!(".{SIZES}-{}", std::process::id());
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
        let _ = unlinkat(&self.dir, &draft, AtFlags::empty());
        let Ok(file) = openat(&self.dir, &draft, flags, Mode::from_raw_mode(0o600)) else {
            return;
        };
        let written = File::from(file).write_all(&kept).is_ok();
        if !written || renameat(&self.dir, &draft, &self.dir, SIZES).is_err() {
            let _ = unlinkat(&self.dir, &draft, AtFlags::empty());
        }
    }

    fn check(&self, key: &Key) -> Outcome<Statx> {
        match stat_at(self.files.as_fd(), key.entry.as_ref()) {
            Ok(stat) if identity(&stat) == key.own => Ok(stat),
            Ok(_) => Err(Trouble::Replaced),
            Err(Errno::NOENT) => Err(Trouble::Gone),
            Err(error) => Err(error.into()),
        }
    }

    /// Take a thing out of `files` under a name that is free. If it turns out to be
    /// another, that goes back.
    fn take_out(&self, thing: &Thing, to: BorrowedFd, name: &Path) -> Outcome<()> {
        let entry: &Path = thing.key.entry.as_ref();
        let files = self.files.as_fd();
        let shut = move_folder((files, entry), (to, name))?;
        let same = stat_at(to, name).is_ok_and(|stat| identity(&stat) == thing.key.own);
        if !same {
            if let Err(error) = rename_new_at((to, name), (files, entry)) {
                let path = self.place.path.display();
                tracing::error!("could not put {} back in {path}: {error:?}", name.display());
            } else if let Some(mode) = shut {
                set_mode(files, entry, mode);
            }
            return Err(Trouble::Replaced);
        }
        if let Some(mode) = shut {
            set_mode(to, name, mode);
        }
        Ok(())
    }

    /// Its note says nothing any more, now that it is gone. That note only: while it
    /// was there, nobody else could use its name.
    fn forget(&self, thing: &Thing) {
        let name = noted(&thing.key.entry);
        let there = stat_at(self.info.as_fd(), name.as_ref()).map(|stat| identity(&stat));
        if thing.note.is_some() && there.ok() == thing.note {
            let _ = unlinkat(&self.info, &name, AtFlags::empty());
        }
    }

    /// Where things go that are being deleted. Other programs use it like that too.
    fn aside(&self) -> Outcome<OwnedFd> {
        match mkdirat(&self.dir, ASIDE, Mode::from_raw_mode(0o700)) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }
        yours(self.dir.as_fd(), ASIDE.as_ref()).ok_or(Trouble::Unsafe)
    }

    /// What a crash of ours left there.
    fn sweep(&self, control: &Control) {
        let Ok(aside) = self.aside() else {
            return;
        };
        for (name, _) in names(aside.as_fd()).unwrap_or_default() {
            let owner = name.to_str().and_then(|name| {
                let (process, _) = name.strip_prefix(OURS)?.split_once('-')?;
                process.parse::<u32>().ok()
            });
            let ended = |id: u32| !Path::new(&format!("/proc/{id}")).exists();
            if owner.is_some_and(ended) {
                let _ = unmake(aside.as_fd(), name, control);
            }
        }
    }
}

const SIZES: &str = "directorysizes";
const ASIDE: &str = "expunged";
/// How the names of what we put there start. The number of our process follows.
const OURS: &str = "defenestrate-";

fn noted(entry: &OsStr) -> OsString {
    let mut name = entry.to_owned();
    name.push(".trashinfo");
    name
}

struct Note {
    path: PathBuf,
    when: Option<DateTime>,
    written: i64,
    identity: Identity,
}

/// The path in a note, as it is written there, and the date.
fn read_note(text: &[u8]) -> Option<(PathBuf, Option<DateTime>)> {
    let mut lines = text.split(|b| *b == b'\n').map(<[u8]>::trim_ascii_end);
    if lines.next() != Some(b"[Trash Info]") {
        return None;
    }
    let (mut path, mut when) = (None, None);
    for line in lines {
        // Only the first of each counts.
        if let Some(value) = line.strip_prefix(b"Path=") {
            path.get_or_insert(value);
        } else if let Some(value) = line.strip_prefix(b"DeletionDate=") {
            when.get_or_insert(value);
        }
    }
    let when = str::from_utf8(when.unwrap_or_default()).ok();
    let when = when.and_then(|when| when.parse().ok());
    // A note with no path can still say when.
    let path = path.and_then(unescaped).unwrap_or_default();
    Some((OsString::from_vec(path).into(), when))
}

/// The bytes that were escaped as in a URL.
fn unescaped(text: &[u8]) -> Option<Vec<u8>> {
    let mut plain = Vec::with_capacity(text.len());
    let mut rest = text.iter();
    while let Some(byte) = rest.next() {
        plain.push(match byte {
            b'%' => {
                let mut digit = || char::from(*rest.next()?).to_digit(16);
                (digit()? * 16 + digit()?) as u8
            }
            byte => *byte,
        });
    }
    (!plain.contains(&0)).then_some(plain)
}

/// Where something was, if its note may say so. `..` is not allowed at all, and a
/// disk knows only of what was on it.
fn origin(path: &Path, base: &Path, own_disk: bool) -> Option<PathBuf> {
    let own = |part: Component| matches!(part, Component::Normal(_) | Component::RootDir);
    if !path.components().all(own) || path.file_name().is_none() {
        return None;
    }
    let whole = base.join(path);
    (!own_disk || whole.starts_with(base) && whole != base).then_some(whole)
}

fn size_line(line: &[u8]) -> Option<(OsString, (u64, i64))> {
    let mut parts = line.splitn(3, |b| *b == b' ');
    let mut number = || str::from_utf8(parts.next()?).ok();
    let (size, written) = (number()?.parse().ok()?, number()?.parse().ok()?);
    let name = unescaped(parts.next()?)?;
    let one = !name.is_empty() && !name.contains(&b'/') && name != b"." && name != b"..";
    one.then(|| (OsString::from_vec(name), (size, written)))
}

/// What is in a directory, but for itself and the one above.
fn names(dir: BorrowedFd) -> Result<Vec<(OsString, FileType)>, Errno> {
    let mut all = Vec::new();
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_bytes();
        if name != b"." && name != b".." {
            let name = OsStr::from_bytes(name).to_owned();
            all.push((name, entry.file_type()));
        }
    }
    Ok(all)
}

/// Which thing in the trash.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key {
    can: Identity,
    entry: OsString,
    own: Identity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    /// And where it leads.
    Link(PathBuf),
    Special,
}

/// A file or directory in the trash, as it was when we looked.
#[derive(Debug, Clone)]
pub struct Thing {
    pub key: Key,
    /// What it was called, if we know that. Else what it is called in there.
    pub name: OsString,
    /// Where it was.
    pub origin: Option<PathBuf>,
    pub when: Option<DateTime>,
    pub kind: Kind,
    /// Missing for a directory that nobody has added up.
    pub size: Option<u64>,
    note: Option<Identity>,
    place: Arc<Place>,
}

impl Thing {
    /// The topmost directory of the disk it is on, unless that is your home's.
    pub fn disk(&self) -> Option<&Path> {
        self.place.own_disk.then_some(&self.place.base)
    }
}

/// How much there is in a directory, and in how many files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Weight {
    pub bytes: u64,
    pub files: u64,
}

fn weigh(thing: &Thing) -> Weight {
    let mut weight = Weight::default();
    let Ok(can) = thing.place.open() else {
        return weight;
    };
    let entry = thing.key.entry.as_ref();
    let _ = survey(can.files.as_fd(), entry, 0, false, &mut weight, &|| Ok(()));
    weight
}

/// Go through a directory without changing anything. If `strictly`, stop at what
/// would keep us from deleting it.
fn survey(
    at: BorrowedFd,
    name: &Path,
    depth: usize,
    strictly: bool,
    weight: &mut Weight,
    go_on: &dyn Fn() -> Outcome<()>,
) -> Outcome<()> {
    let outer = stat_at(at, name)?;
    let dir = match openat(at, name, LOOK | OFlags::DIRECTORY, Mode::empty()) {
        Ok(dir) => dir,
        // Yours, so it can be opened up.
        Err(Errno::ACCESS) if !strictly || outer.stx_uid == getuid().as_raw() => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let entries = names(dir.as_fd())?;
    if strictly && !entries.is_empty() && outer.stx_uid != getuid().as_raw() {
        let all = Access::READ_OK | Access::WRITE_OK | Access::EXEC_OK;
        accessat(&dir, ".", all, AtFlags::empty())?;
    }
    for (name, _) in entries {
        go_on()?;
        let name: &Path = name.as_ref();
        let Ok(stat) = stat_at(dir.as_fd(), name) else {
            continue;
        };
        if stat.stx_mnt_id != outer.stx_mnt_id {
            if strictly {
                return Err(Trouble::Mounted);
            }
        } else if !is(&stat, DIRECTORY) {
            weight.bytes += stat.stx_size;
            weight.files += 1;
        } else if depth < DEEPEST {
            survey(dir.as_fd(), name, depth + 1, strictly, weight, go_on)?;
        }
    }
    Ok(())
}

/// Change what you may do with a directory, whatever that is now, but never
/// through a symlink. Fails quietly: what needs it fails after that.
fn set_mode(at: BorrowedFd, name: &Path, mode: u32) {
    let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::DIRECTORY | OFlags::CLOEXEC;
    if let Ok(dir) = openat(at, name, flags, Mode::empty()) {
        let path = format!("/proc/self/fd/{}", dir.as_raw_fd());
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    }
}

/// Give a thing another name, if that is free. A directory you may not write to
/// cannot change places, as `..` in it changes too. If it is yours that is lifted,
/// and this says what its mode was.
fn move_folder(from: (BorrowedFd, &Path), to: (BorrowedFd, &Path)) -> Outcome<Option<u32>> {
    let denied = |trouble: &Trouble| matches!(trouble, Trouble::Io(e) if e.kind() == io::ErrorKind::PermissionDenied);
    match rename_new_at(from, to) {
        Err(trouble) if denied(&trouble) => {
            let stat = stat_at(from.0, from.1)?;
            let mode = u32::from(stat.stx_mode) & 0o7777;
            let shut = is(&stat, DIRECTORY) && mode & 0o200 == 0;
            if !shut || stat.stx_uid != getuid().as_raw() {
                return Err(trouble);
            }
            set_mode(from.0, from.1, mode | 0o700);
            let moved = rename_new_at(from, to);
            if moved.is_err() {
                set_mode(from.0, from.1, mode);
            }
            moved.map(|()| Some(mode))
        }
        result => result.map(|()| None),
    }
}

/// Delete these for good. Says which would not go, and why.
pub fn erase(things: &[Thing], control: &Control) -> Vec<(Key, Trouble)> {
    control.all.store(things.len() as u64, Relaxed);
    let mut cans: HashMap<Identity, Can> = HashMap::new();
    for thing in things {
        if !cans.contains_key(&thing.key.can)
            && let Ok(can) = thing.place.open()
        {
            can.sweep(control);
            cans.insert(thing.key.can, can);
        }
    }
    let mut kept = Vec::new();
    for thing in things {
        let can = cans.get(&thing.key.can).ok_or(Trouble::Gone);
        if let Err(trouble) = can.and_then(|can| erase_one(can, thing, control)) {
            tracing::info!("deleting {}: {trouble:?}", thing.name.display());
            kept.push((thing.key.clone(), trouble));
        }
        control.done.fetch_add(1, Relaxed);
    }
    for can in cans.values() {
        can.tidy_sizes();
        // Only if there is nothing in it.
        let _ = unlinkat(&can.dir, ASIDE, AtFlags::REMOVEDIR);
    }
    kept
}

fn erase_one(can: &Can, thing: &Thing, control: &Control) -> Outcome<()> {
    control.go_on()?;
    let there = can.check(&thing.key)?;
    if is(&there, DIRECTORY) {
        // Better known while it is still whole.
        let entry = thing.key.entry.as_ref();
        let go_on = || control.go_on();
        survey(
            can.files.as_fd(),
            entry,
            0,
            true,
            &mut Weight::default(),
            &go_on,
        )?;
    }
    let aside = can.aside()?;
    let name = free_name(aside.as_fd());
    can.take_out(thing, aside.as_fd(), name.as_ref())?;
    // It is out of the trash, and from here on there is no way back.
    can.forget(thing);
    unmake(aside.as_fd(), name, control).map_err(|trouble| {
        tracing::warn!("some of {} remains: {trouble:?}", thing.name.display());
        Trouble::Remains
    })
}

/// A name of ours for something that is being deleted.
fn free_name(aside: BorrowedFd) -> OsString {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let next = NEXT.fetch_add(1, Relaxed);
        let name = format!("{OURS}{}-{next}", std::process::id());
        if stat_at(aside, name.as_ref()).is_err() {
            return name.into();
        }
    }
}

/// Delete something that was set aside, with all that is in it. Directories in it
/// are set aside too before we go into them, so none is ever out of our sight and
/// it does not matter how deep they go.
fn unmake(aside: BorrowedFd, name: OsString, control: &Control) -> Outcome<()> {
    let mut trouble = Ok(());
    let own_mount = stat_at(aside, Path::new("."))?.stx_mnt_id;
    let mut left = vec![name];
    while let Some(name) = left.pop() {
        let result = unmake_level(aside, name.as_ref(), own_mount, &mut left, control);
        if matches!(result, Err(Trouble::Stopped)) {
            return result;
        }
        // The rest can still go.
        trouble = trouble.and(result);
    }
    trouble
}

fn unmake_level(
    aside: BorrowedFd,
    name: &Path,
    own_mount: u64,
    left: &mut Vec<OsString>,
    control: &Control,
) -> Outcome<()> {
    control.go_on()?;
    let stat = stat_at(aside, name)?;
    if stat.stx_mnt_id != own_mount {
        return Err(Trouble::Mounted);
    }
    if !is(&stat, DIRECTORY) {
        return Ok(unlinkat(aside, name, AtFlags::empty())?);
    }
    if stat.stx_mode & 0o700 != 0o700 && stat.stx_uid == getuid().as_raw() {
        set_mode(aside, name, 0o700);
    }
    let dir = openat(aside, name, LOOK | OFlags::DIRECTORY, Mode::empty())?;
    let mut trouble = Ok(());
    for (inner, kind) in names(dir.as_fd())? {
        control.go_on()?;
        let folder = match kind {
            FileType::Unknown => {
                stat_at(dir.as_fd(), inner.as_ref()).is_ok_and(|stat| is(&stat, DIRECTORY))
            }
            kind => kind == FileType::Directory,
        };
        let result = if !folder {
            unlinkat(&dir, &inner, AtFlags::empty()).map_err(Trouble::from)
        } else if unlinkat(&dir, &inner, AtFlags::REMOVEDIR).is_ok() {
            Ok(())
        } else {
            let own = free_name(aside);
            // Something mounted there does not let itself be moved.
            let moved = move_folder((dir.as_fd(), inner.as_ref()), (aside, own.as_ref()));
            moved.map(|_| left.push(own))
        };
        trouble = trouble.and(result);
    }
    trouble?;
    Ok(unlinkat(aside, name, AtFlags::REMOVEDIR)?)
}

/// Put it back where it was, if that is free. Says where that is.
pub fn restore(thing: &Thing, control: &Control) -> Outcome<PathBuf> {
    control.go_on()?;
    let can = &thing.place.open()?;
    can.check(&thing.key)?;
    let origin = thing.origin.as_ref().ok_or(Trouble::NoNote)?;
    let (Some(above), Some(name)) = (origin.parent(), origin.file_name()) else {
        return Err(Trouble::NoNote);
    };
    let name: &Path = name.as_ref();
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let to = if can.place.own_disk {
        // Not even a symlink on that disk leads out of it.
        let top = open(&can.place.base, flags, Mode::empty())?;
        let inside = above.strip_prefix(&can.place.base).unwrap_or(above);
        let inside = Path::new(".").join(inside);
        let within = ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS;
        openat2(&top, inside, flags, Mode::empty(), within)
    } else {
        open(above, flags, Mode::empty())
    };
    let to = match to {
        Err(Errno::NOENT | Errno::NOTDIR) => return Err(Trouble::NoFolder),
        Err(Errno::NOSYS) => return Err(Trouble::Unsafe),
        Err(Errno::XDEV) => return Err(Trouble::NoNote),
        to => to?,
    };
    match can.take_out(thing, to.as_fd(), name) {
        // It is in your home's trash, but from elsewhere.
        Err(trouble) if crosses(&trouble) && can.place.own_disk => return Err(Trouble::NoNote),
        Err(trouble) if crosses(&trouble) && thing.kind == Kind::Folder => {
            return Err(Trouble::Across);
        }
        Err(trouble) if crosses(&trouble) => {
            let file = Original {
                path: fd_path(&can.files).join(&thing.key.entry),
                identity: thing.key.own,
            };
            let dir = fd_path(&to);
            move_across(&file, &dir, &dir.join(name), control)?;
        }
        result => result?,
    }
    can.forget(thing);
    can.tidy_sizes();
    Ok(origin.clone())
}

fn fd_path(dir: &OwnedFd) -> PathBuf {
    format!("/proc/self/fd/{}", dir.as_raw_fd()).into()
}

/// What there is to tell about the trash.
pub enum News {
    Listed(Listing),
    /// All that is in this directory.
    Weighed(Key, Weight),
}

/// Everything in the trash, what was trashed last first.
#[derive(Debug, Default)]
pub struct Listing {
    pub things: Vec<Thing>,
    /// How many disks did not answer.
    pub silent: usize,
    /// The number of the request that this answers.
    pub asked: u64,
}

/// Looks at the trash, on threads of its own that change nothing. Nobody waits for
/// them, since a disk that is gone can hold them up forever.
pub struct Scanner {
    ask: mpsc::Sender<u64>,
    weigh: mpsc::Sender<Thing>,
}

impl Scanner {
    /// `tell` hears the news on another thread. `watch` is told to look out for
    /// changes.
    pub fn new(
        mounts: Mounts,
        watch: OwnedFd,
        tell: impl Fn(News) + Send + Clone + 'static,
    ) -> io::Result<Scanner> {
        let (ask, asked) = mpsc::channel();
        let (weigh_it, to_weigh) = mpsc::channel::<Thing>();
        let say = tell.clone();
        thread::Builder::new().name("trash".into()).spawn(move || {
            let busy = Arc::default();
            while let Ok(mut number) = asked.recv() {
                // One look answers all who ask.
                while let Ok(newer) = asked.try_recv() {
                    number = newer;
                }
                let mut listing = look(home_trash(), &mounts, &busy, &watch);
                listing.asked = number;
                say(News::Listed(listing));
            }
        })?;
        thread::Builder::new().name("weigh".into()).spawn(move || {
            for thing in to_weigh {
                tell(News::Weighed(thing.key.clone(), weigh(&thing)));
            }
        })?;
        Ok(Scanner {
            ask,
            weigh: weigh_it,
        })
    }

    /// Look again. The answer has this number, or a higher one.
    pub fn look(&self, number: u64) {
        let _ = self.ask.send(number);
    }

    /// Add up what is in this directory.
    pub fn weigh(&self, thing: Thing) {
        let _ = self.weigh.send(thing);
    }
}

type Busy = Arc<Mutex<HashSet<PathBuf>>>;

fn look(home: Option<PathBuf>, mounts: &Mounts, busy: &Busy, watch: &OwnedFd) -> Listing {
    let (tell, told) = mpsc::channel();
    let mut waiting = 0;
    let mut silent = 0;
    let home = home.into_iter().map(|path| (path, true));
    let tops = mounts.tops().into_iter().map(|path| (path, false));
    for (place, (path, home)) in home.chain(tops).enumerate() {
        let mut hung = busy.lock().unwrap_or_else(|e| e.into_inner());
        if !hung.insert(path.clone()) {
            // It has not answered the last time yet.
            silent += 1;
            continue;
        }
        let (tell, done, watch) = (tell.clone(), busy.clone(), watch.try_clone());
        let started = thread::Builder::new().name("disk".into()).spawn({
            let path = path.clone();
            move || {
                let cans = if home {
                    Can::home(&path).into_iter().collect()
                } else {
                    Can::on(&path)
                };
                for can in &cans {
                    if let Ok(watch) = &watch {
                        // First, so that nothing slips through.
                        let changes = inotify::WatchFlags::CREATE
                            | inotify::WatchFlags::DELETE
                            | inotify::WatchFlags::MOVED_FROM
                            | inotify::WatchFlags::MOVED_TO;
                        let _ = inotify::add_watch(watch, fd_path(&can.files), changes);
                    }
                }
                let found: Vec<_> = cans
                    .iter()
                    .map(|can| (can.place.identity, can.list()))
                    .collect();
                done.lock().unwrap_or_else(|e| e.into_inner()).remove(&path);
                let _ = tell.send((place, found));
            }
        });
        if started.is_ok() {
            waiting += 1;
        } else {
            hung.remove(&path);
            silent += 1;
        }
    }
    let until = Instant::now() + PATIENCE;
    let mut answers = Vec::new();
    while waiting > 0 {
        match told.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(answer) => {
                waiting -= 1;
                answers.push(answer);
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    // A disk can be mounted twice. The first place counts, whichever was faster.
    answers.sort_by_key(|(place, _)| *place);
    let mut cans = HashSet::new();
    let mut things = Vec::new();
    for (can, list) in answers.into_iter().flat_map(|(_, found)| found) {
        if cans.insert(can) {
            things.extend(list);
        }
    }
    sort(&mut things);
    Listing {
        things,
        silent: silent + waiting,
        asked: 0,
    }
}

/// What was trashed last comes first, and what nobody knows about at the end.
fn sort(things: &mut [Thing]) {
    things.sort_by(|a, b| {
        let newer = b.when.cmp(&a.when);
        newer.then_with(|| a.name.cmp(&b.name))
    });
}

#[cfg(test)]
mod tests;
