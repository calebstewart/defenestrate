//! Moving, copying, trashing and saving files, and in `disk/trash.rs` restoring and
//! deleting what is in the trash. **Nothing else in this repo changes the user's
//! files**, and this only does when they drop one somewhere, restore one, or
//! throw trash out of the window.
//!
//! A photo or a tape dropped into a cabinet becomes a new file there. Until then a
//! photo is only in memory, and a tape a file in the cache directory that has no
//! name. A tape on the clipboard has one there for as long as its page is, or nothing
//! could paste it.
//!
//! - It never overwrites: the kernel is asked to put a file under a name only if
//!   that is free, instead of looking first and writing then.
//! - A half-done copy never has a name, so nobody can take it for a whole one.
//! - It never acts on a file other than the one that was picked.
//! - It deletes two things for good: the original of a move to another disk, once
//!   its copy is complete and written out, and what is in the trash when the user
//!   empties that or picks "Delete forever".

pub mod trash;

use rustix::{
    fd::BorrowedFd,
    fs::{
        Access, AtFlags, CWD, FlockOperation, Mode, OFlags, RenameFlags, Statx, StatxFlags,
        Timespec, Timestamps, XattrFlags, access, copy_file_range, fchmod, fgetxattr, flistxattr,
        flock, fsetxattr, futimens, linkat, open, renameat_with, statx, unlinkat,
    },
    io::Errno,
    process::getuid,
};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Read, Write},
    os::{
        fd::{AsFd, AsRawFd},
        unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, symlink},
        },
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc,
    },
    thread::{self, JoinHandle},
};

/// How much is copied between looks at whether to stop.
const CHUNK: usize = 8 << 20;
/// Names tried before giving up.
const NAMES: usize = 10_000;

/// Why it did not happen. The file is where it was, unless this says otherwise.
#[derive(Debug)]
pub enum Trouble {
    /// There is something by that name already.
    Taken,
    /// The file is no longer there.
    Gone,
    /// Another file goes by its name now.
    Replaced,
    /// Someone wrote to it in the meantime.
    Changed,
    /// It has no contents to copy: a socket, say, or a broken symlink.
    NotCopyable,
    /// The disk cannot promise not to overwrite anything.
    Unsafe,
    /// Its disk has no trash, and none can be made there.
    NoTrash,
    /// You stopped it.
    Stopped,
    /// It was copied to the other disk, but the original is still there too.
    Kept,
    /// The directory it goes back to is not there.
    NoFolder,
    /// Nothing says where in the world it was, or nothing believable.
    NoNote,
    /// A directory that would have to go to another disk.
    Across,
    /// Another disk is mounted in it.
    Mounted,
    /// It is gone from the trash, but some of it still takes up room.
    Remains,
    /// This run was not told that it may.
    Forbidden,
    Io(io::Error),
}

impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Trouble {
        match error.kind() {
            io::ErrorKind::AlreadyExists => Trouble::Taken,
            _ => Trouble::Io(error),
        }
    }
}

impl From<Errno> for Trouble {
    fn from(error: Errno) -> Trouble {
        io::Error::from(error).into()
    }
}

type Outcome<T> = Result<T, Trouble>;

/// What makes a file that file, whatever it is called and holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Identity {
    disk: (u32, u32),
    number: u64,
    /// Numbers are used again. Not every disk knows this.
    born: Option<(i64, u32)>,
}

/// What changes when someone writes to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    size: u64,
    written: (i64, u32),
    touched: (i64, u32),
}

fn identity(stat: &Statx) -> Identity {
    let knows = StatxFlags::from_bits_retain(stat.stx_mask).contains(StatxFlags::BTIME);
    let born = (stat.stx_btime.tv_sec, stat.stx_btime.tv_nsec);
    Identity {
        disk: (stat.stx_dev_major, stat.stx_dev_minor),
        number: stat.stx_ino,
        born: knows.then_some(born),
    }
}

fn stamp(stat: &Statx) -> Stamp {
    let time = |t: rustix::fs::StatxTimestamp| (t.tv_sec, t.tv_nsec);
    Stamp {
        size: stat.stx_size,
        written: time(stat.stx_mtime),
        touched: time(stat.stx_ctime),
    }
}

const WANTED: StatxFlags = StatxFlags::BASIC_STATS
    .union(StatxFlags::BTIME)
    .union(StatxFlags::MNT_ID);

/// Of the thing itself, even if that is a symlink.
fn stat(path: &Path) -> Result<Statx, Errno> {
    stat_at(CWD, path)
}

fn stat_at(dir: BorrowedFd, name: &Path) -> Result<Statx, Errno> {
    let flags = AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT;
    statx(dir, name, flags, WANTED)
}

fn stat_open(file: &File) -> Result<Statx, Errno> {
    statx(file.as_fd(), c"", AtFlags::EMPTY_PATH, WANTED)
}

fn is(stat: &Statx, kind: u32) -> bool {
    u32::from(stat.stx_mode) & 0o170_000 == kind
}

const REGULAR: u32 = 0o100_000;
const SYMLINK: u32 = 0o120_000;
const DIRECTORY: u32 = 0o040_000;

/// A file that was picked, so that it can be told from another later.
#[derive(Debug, Clone)]
pub struct Original {
    pub path: PathBuf,
    identity: Identity,
}

impl Original {
    pub fn look(path: &Path) -> io::Result<Original> {
        let stat = stat(path)?;
        if is(&stat, DIRECTORY) {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        Ok(Original {
            path: path.to_owned(),
            identity: identity(&stat),
        })
    }

    /// Whether it is still there, and still itself.
    pub fn check(&self) -> Outcome<()> {
        self.stat().map(|_| ())
    }

    fn stat(&self) -> Outcome<Statx> {
        match stat(&self.path) {
            Ok(stat) if identity(&stat) == self.identity => Ok(stat),
            Ok(_) => Err(Trouble::Replaced),
            Err(Errno::NOENT | Errno::NOTDIR) => Err(Trouble::Gone),
            Err(error) => Err(error.into()),
        }
    }

    fn name(&self) -> &OsStr {
        self.path.file_name().unwrap_or_default()
    }

    fn dir(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("/"))
    }
}

/// Something that was copied, or a directory: only to be told from another later. Nothing
/// can be done to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub path: PathBuf,
    /// None if it was not there to begin with.
    identity: Option<Identity>,
}

impl Seen {
    pub fn look(path: &Path) -> Seen {
        Seen {
            path: path.to_owned(),
            identity: stat(path).ok().map(|stat| identity(&stat)),
        }
    }

    /// Whether it is still there, and still itself.
    pub fn is_there(&self) -> bool {
        let now = stat(&self.path).ok().map(|stat| identity(&stat));
        now.is_some() && now == self.identity
    }
}

impl From<&Original> for Seen {
    fn from(original: &Original) -> Seen {
        Seen {
            path: original.path.clone(),
            identity: Some(original.identity),
        }
    }
}

/// What to do with a file. The directories are those it goes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    Move(PathBuf),
    Copy(PathBuf),
    Trash,
}

/// How far a job is, and a way to stop it.
#[derive(Debug, Default)]
pub struct Control {
    stop: AtomicBool,
    done: AtomicU64,
    all: AtomicU64,
}

impl Control {
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    pub fn stopping(&self) -> bool {
        self.stop.load(Relaxed)
    }

    /// From 0 to 1.
    pub fn share(&self) -> f32 {
        let (done, all) = (self.done.load(Relaxed), self.all.load(Relaxed));
        (done as f32 / all.max(1) as f32).min(1.0)
    }

    /// How many are still to be done, if it goes by number.
    pub fn left(&self) -> u64 {
        let all = self.all.load(Relaxed);
        all.saturating_sub(self.done.load(Relaxed))
    }

    fn go_on(&self) -> Outcome<()> {
        if self.stopping() {
            Err(Trouble::Stopped)
        } else {
            Ok(())
        }
    }
}

/// Do it. Says where the file or its copy is now.
fn carry_out(file: &Original, job: &Job, control: &Control) -> Outcome<PathBuf> {
    control.go_on()?;
    file.check()?;
    match job {
        Job::Move(dir) => move_into(file, dir, control),
        Job::Copy(dir) => copy_into(file, dir, control),
        Job::Trash => trash(file, home_trash().as_deref()),
    }
}

/// Give a file another name on the same disk, if that name is free.
fn rename_new(from: &Path, to: &Path) -> Outcome<()> {
    rename_new_at((CWD, from), (CWD, to))
}

/// The same, with each name in an open directory.
fn rename_new_at(from: (BorrowedFd, &Path), to: (BorrowedFd, &Path)) -> Outcome<()> {
    let which = |(dir, name)| stat_at(dir, name).map(|stat| identity(&stat));
    let remove = |(dir, name): (BorrowedFd, &Path)| unlinkat(dir, name, AtFlags::empty());
    match renameat_with(from.0, from.1, to.0, to.1, RenameFlags::NOREPLACE) {
        // Some network and FUSE disks do not know that flag. A second name for
        // the file cannot replace anything either.
        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
            let before = which(from)?;
            match linkat(from.0, from.1, to.0, to.1, AtFlags::empty()) {
                Err(Errno::PERM | Errno::OPNOTSUPP | Errno::NOSYS | Errno::INVAL) => {
                    return Err(Trouble::Unsafe);
                }
                result => result?,
            }
            let (old, new) = (which(from), which(to));
            let both = old.is_ok() && old == new;
            if new != Ok(before) {
                if both {
                    let _ = remove(to);
                }
                return Err(Trouble::Replaced);
            }
            // Else someone took the old name away for us.
            if both && let Err(error) = remove(from) {
                // Both names are the same file, so this loses nothing.
                let _ = remove(to);
                return Err(error.into());
            }
            Ok(())
        }
        result => Ok(result?),
    }
}

/// The same for a picked file. If another took its place at the last moment, that
/// goes back to where it was.
fn shift(file: &Original, to: &Path) -> Outcome<()> {
    rename_new(&file.path, to)?;
    if stat(to).is_ok_and(|stat| identity(&stat) == file.identity) {
        return Ok(());
    }
    if let Err(error) = rename_new(to, &file.path) {
        tracing::error!(
            "{} should be {}, and could not be put back: {error:?}",
            to.display(),
            file.path.display()
        );
    }
    Err(Trouble::Replaced)
}

fn crosses(trouble: &Trouble) -> bool {
    matches!(trouble, Trouble::Io(e) if e.kind() == io::ErrorKind::CrossesDevices)
}

fn move_into(file: &Original, dir: &Path, control: &Control) -> Outcome<PathBuf> {
    let to = dir.join(file.name());
    match shift(file, &to) {
        Err(trouble) if crosses(&trouble) => move_across(file, dir, &to, control)?,
        result => result?,
    }
    Ok(to)
}

/// To another disk: a complete copy first, and only then does the original go.
fn move_across(file: &Original, dir: &Path, to: &Path, control: &Control) -> Outcome<()> {
    // Better known before copying it all.
    if stat(to).is_ok() {
        return Err(Trouble::Taken);
    }
    access(file.dir(), Access::WRITE_OK | Access::EXEC_OK)?;
    let before = file.stat()?;
    if is(&before, SYMLINK) {
        symlink(fs::read_link(&file.path)?, to)?;
    } else {
        let source = open_source(&file.path, OFlags::NOFOLLOW)?;
        let opened = stat_open(&source)?;
        if identity(&opened) != file.identity {
            return Err(Trouble::Replaced);
        }
        let draft = Draft::new(dir, 0o600)?;
        pour(&source, draft.file(), control)?;
        dress(&source, draft.file(), &opened)?;
        draft.file().sync_all()?;
        if stamp(&stat_open(&source)?) != stamp(&opened) {
            return Err(Trouble::Changed);
        }
        control.go_on()?;
        draft.publish(to)?;
    }
    // From here on it is on both disks, and the worst that can happen is that it
    // stays so.
    let written = match File::open(dir).and_then(|dir| dir.sync_all()) {
        // Not every disk can say that about a directory.
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => Ok(()),
        result => result,
    };
    let same = file.stat().is_ok_and(|now| stamp(&now) == stamp(&before));
    if written.is_err() || !same || fs::remove_file(&file.path).is_err() {
        return Err(Trouble::Kept);
    }
    Ok(())
}

fn copy_into(file: &Original, dir: &Path, control: &Control) -> Outcome<PathBuf> {
    let link = is(&file.stat()?, SYMLINK);
    let source = match open_source(&file.path, OFlags::empty()) {
        Err(Trouble::Io(e)) if link && e.kind() == io::ErrorKind::NotFound => {
            return Err(Trouble::NotCopyable);
        }
        result => result?,
    };
    let before = stat_open(&source)?;
    if !link && identity(&before) != file.identity {
        return Err(Trouble::Replaced);
    }
    // The disk leaves out what the umask says, as for any new file.
    let draft = Draft::new(dir, u32::from(before.stx_mode) & 0o777)?;
    pour(&source, draft.file(), control)?;
    draft.file().sync_all()?;
    if stamp(&stat_open(&source)?) != stamp(&before) {
        return Err(Trouble::Changed);
    }
    control.go_on()?;
    publish_new(&draft, dir, file.name())
}

/// Give it this name, or that of the first copy there is none of.
fn publish_new(draft: &Draft, dir: &Path, name: &OsStr) -> Outcome<PathBuf> {
    for n in 0..NAMES {
        let to = dir.join(copy_name(name, n));
        match draft.publish(&to) {
            Err(Trouble::Taken) => {}
            result => return result.map(|()| to),
        }
    }
    Err(Trouble::Taken)
}

/// A regular file, open for reading. Waits for nobody at the other end of a pipe.
fn open_source(path: &Path, flags: OFlags) -> Outcome<File> {
    let flags = flags | OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOCTTY;
    let file: File = match open(path, flags, Mode::empty()) {
        // A socket.
        Err(Errno::NXIO) => return Err(Trouble::NotCopyable),
        result => result?.into(),
    };
    if !is(&stat_open(&file)?, REGULAR) {
        return Err(Trouble::NotCopyable);
    }
    Ok(file)
}

/// The name of a file's copy, if `n` others have been tried.
pub fn copy_name(name: &OsStr, n: usize) -> OsString {
    let mark = match n {
        0 => return name.to_owned(),
        1 => " (copy)".into(),
        n => format!(" (copy {n})"),
    };
    let path = Path::new(name);
    let mut new = path.file_stem().unwrap_or(name).to_owned();
    new.push(mark);
    if let Some(extension) = path.extension() {
        new.push(".");
        new.push(extension);
    }
    new
}

/// All that is in one file into another, which is empty.
fn pour(mut from: &File, mut to: &File, control: &Control) -> Outcome<()> {
    control.all.store(from.metadata()?.len(), Relaxed);
    // The kernel does it best, on some disks without copying anything at all.
    loop {
        control.go_on()?;
        match copy_file_range(from, None, to, None, CHUNK) {
            // Or it cannot tell how much there is, so look below.
            Ok(0) => break,
            Ok(some) => {
                control.done.fetch_add(some as u64, Relaxed);
            }
            // Both files are where they were before this piece.
            Err(
                Errno::XDEV
                | Errno::INVAL
                | Errno::OPNOTSUPP
                | Errno::NOSYS
                | Errno::PERM
                | Errno::BADF,
            ) => break,
            Err(Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
    let mut buffer = vec![0; 1 << 20];
    loop {
        control.go_on()?;
        match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(some) => {
                to.write_all(&buffer[..some])?;
                control.done.fetch_add(some as u64, Relaxed);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
}

/// Give a file that moved the attributes, permissions and times it had.
fn dress(from: &File, to: &File, stat: &Statx) -> Outcome<()> {
    let mut names = vec![0u8; 1 << 16];
    let size = flistxattr(from, &mut names[..]).unwrap_or(0);
    for name in names[..size].split(|b| *b == 0).filter(|n| !n.is_empty()) {
        let name = OsStr::from_bytes(name);
        let mut value = vec![0u8; 1 << 16];
        let kept = fgetxattr(from, name, &mut value[..])
            .and_then(|size| fsetxattr(to, name, &value[..size], XattrFlags::empty()));
        if let Err(error) = kept {
            // Some are for the system alone, and some disks have none.
            tracing::debug!("{} was not kept: {error}", name.display());
        }
    }
    let own = to.metadata()?;
    // If it is yours now and was not before, it must not run as you.
    let same = own.uid() == stat.stx_uid && own.gid() == stat.stx_gid;
    let mode = u32::from(stat.stx_mode) & if same { 0o7777 } else { 0o777 };
    fchmod(to, Mode::from_raw_mode(mode))?;
    let time = |t: rustix::fs::StatxTimestamp| Timespec {
        tv_sec: t.tv_sec,
        tv_nsec: t.tv_nsec.into(),
    };
    let times = Timestamps {
        last_access: time(stat.stx_atime),
        last_modification: time(stat.stx_mtime),
    };
    Ok(futimens(to, &times)?)
}

/// A file being written, that is not in its directory yet.
enum Draft {
    /// It has no name at all. If we stop, however suddenly, so does it.
    Nameless(File),
    /// For disks that cannot do that: a hidden one, which goes when this does.
    Hidden { file: File, path: PathBuf },
}

impl Draft {
    fn new(dir: &Path, mode: u32) -> Outcome<Draft> {
        let flags = OFlags::TMPFILE | OFlags::WRONLY | OFlags::CLOEXEC;
        match open(dir, flags, Mode::from_raw_mode(mode)) {
            Err(Errno::OPNOTSUPP | Errno::ISDIR | Errno::INVAL | Errno::NOSYS) => {
                Draft::hidden(dir, mode)
            }
            result => Ok(Draft::Nameless(result?.into())),
        }
    }

    fn hidden(dir: &Path, mode: u32) -> Outcome<Draft> {
        for n in 0..NAMES {
            let path = dir.join(format!(".defenestrate-{}-{n}.part", std::process::id()));
            let mut options = OpenOptions::new();
            match options.write(true).create_new(true).mode(mode).open(&path) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                result => {
                    let file = result?;
                    return Ok(Draft::Hidden { file, path });
                }
            }
        }
        Err(Trouble::Unsafe)
    }

    fn file(&self) -> &File {
        match self {
            Draft::Nameless(file) | Draft::Hidden { file, .. } => file,
        }
    }

    /// Put it in its directory, if the name is free. It can be tried again with
    /// another.
    fn publish(&self, to: &Path) -> Outcome<()> {
        match self {
            Draft::Nameless(file) => {
                let from = format!("/proc/self/fd/{}", file.as_raw_fd());
                Ok(linkat(CWD, from, CWD, to, AtFlags::SYMLINK_FOLLOW)?)
            }
            Draft::Hidden { path, .. } => rename_new(path, to),
        }
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        if let Draft::Hidden { file, path } = self {
            // Under its new name it is the same file, so mind the name.
            let own = stat_open(file).map(|stat| identity(&stat));
            let there = stat(path).map(|stat| identity(&stat));
            if own.is_ok() && own == there {
                let _ = fs::remove_file(path);
            }
        }
    }
}

/// What is to be a new file.
pub enum Source {
    /// Something that makes it, which may take a while.
    Bytes(Box<dyn FnOnce() -> io::Result<Vec<u8>> + Send>),
    /// All that is in an open file.
    File(Arc<File>),
}

/// A new file in this directory, by this name or one like a copy's.
fn save(source: Source, dir: &Path, name: &OsStr, control: &Control) -> Outcome<PathBuf> {
    control.go_on()?;
    let draft = Draft::new(dir, 0o666)?;
    match source {
        Source::Bytes(make) => {
            let bytes = make()?;
            control.go_on()?;
            draft.file().write_all(&bytes)?;
        }
        // Opened again, as whoever wrote it left off at its end.
        Source::File(file) => {
            let again = File::open(format!("/proc/self/fd/{}", file.as_raw_fd()))?;
            pour(&again, draft.file(), control)?;
        }
    }
    draft.file().sync_all()?;
    control.go_on()?;
    publish_new(&draft, dir, name)
}

/// Where a tape is as long as nobody saved it.
fn cache() -> Option<PathBuf> {
    let set = env::var_os("XDG_CACHE_HOME").map(PathBuf::from);
    let cache = set.filter(|dir| dir.is_absolute());
    let cache = cache.or_else(|| Some(env::home_dir()?.join(".cache")))?;
    Some(cache.join("defenestrate"))
}

/// A file that no directory knows, for you to read and write. It goes when
/// nobody has it open any more, however suddenly we stop.
pub fn nameless() -> io::Result<File> {
    let dir = cache().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(&dir)?;
    nameless_in(&dir, OFlags::TMPFILE)
}

fn nameless_in(dir: &Path, how: OFlags) -> io::Result<File> {
    let flags = how | OFlags::RDWR | OFlags::CLOEXEC;
    match open(dir, flags, Mode::from_raw_mode(0o600)) {
        Err(Errno::OPNOTSUPP | Errno::ISDIR | Errno::INVAL | Errno::NOSYS) => {}
        result => return Ok(result?.into()),
    }
    // It has a name after all, but only for a moment.
    for n in 0..NAMES {
        let path = dir.join(format!("tape-{}-{n}", std::process::id()));
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true).mode(0o600);
        match options.open(&path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            result => {
                let file = result?;
                fs::remove_file(&path)?;
                return Ok(file);
            }
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// A way for other programs to open a file that has no name, as long as this is
/// there and the file is open.
pub struct Link {
    pub path: PathBuf,
}

impl Link {
    pub fn new(file: &File, extension: &str) -> io::Result<Link> {
        let dir = env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?;
        let (us, number) = (std::process::id(), file.as_raw_fd());
        let path = Path::new(&dir).join(format!("defenestrate-{us}-{number}.{extension}"));
        symlink(format!("/proc/{us}/fd/{number}"), &path)?;
        Ok(Link { path })
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// What the directories for the names below are called, each followed by who made it.
const NAMED: &str = "clipboard-";

/// A directory of this run in the cache directory, for files that need a name. While it is
/// there it is locked, so that the next run can tell it from one that was left behind.
pub struct Names {
    dir: PathBuf,
    next: AtomicU64,
    /// Held only for its lock.
    _lock: File,
}

impl Names {
    pub fn new() -> io::Result<Names> {
        Names::new_in(&cache().ok_or(io::ErrorKind::NotFound)?)
    }

    fn new_in(cache: &Path) -> io::Result<Names> {
        fs::create_dir_all(cache)?;
        for n in 0..NAMES {
            let dir = cache.join(format!("{NAMED}{}-{n}", std::process::id()));
            match DirBuilder::new().mode(0o700).create(&dir) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                result => result?,
            }
            // Another run may just have taken it for one that was left behind.
            if let Ok(lock) = File::open(&dir)
                && flock(&lock, FlockOperation::NonBlockingLockExclusive).is_ok()
                && stat(&dir).is_ok()
            {
                return Ok(Names {
                    dir,
                    next: AtomicU64::new(0),
                    _lock: lock,
                });
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    /// Give a tape a name, in a directory of its own. That is no copy, if the disk can do
    /// without one.
    pub fn name(self: &Arc<Names>, file: &File, name: &str) -> io::Result<Named> {
        let number = self.next.fetch_add(1, Relaxed);
        let dir = self.dir.join(number.to_string());
        DirBuilder::new().mode(0o700).create(&dir)?;
        let named = Named {
            path: dir.join(name),
            _names: self.clone(),
        };
        let from = format!("/proc/self/fd/{}", file.as_raw_fd());
        if linkat(CWD, &from, CWD, &named.path, AtFlags::SYMLINK_FOLLOW).is_err() {
            let mut options = OpenOptions::new();
            let to = options.write(true).create_new(true).mode(0o600);
            let to = to.open(&named.path)?;
            let copied = pour(&File::open(from)?, &to, &Control::default());
            copied.map_err(|trouble| match trouble {
                Trouble::Io(error) => error,
                other => io::Error::other(format!("{other:?}")),
            })?;
        }
        Ok(named)
    }
}

impl Drop for Names {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.dir);
    }
}

/// A name for a tape, which goes along with this.
pub struct Named {
    pub path: PathBuf,
    _names: Arc<Names>,
}

impl Drop for Named {
    fn drop(&mut self) {
        // Whoever pasted it may have moved it away.
        let _ = fs::remove_file(&self.path);
        if let Some(dir) = self.path.parent() {
            let _ = fs::remove_dir(dir);
        }
    }
}

/// Remove the names that a run left behind which was stopped too suddenly to do that.
pub fn clear_names() {
    if let Some(cache) = cache() {
        clear_names_in(&cache);
    }
}

fn clear_names_in(cache: &Path) {
    let Ok(all) = fs::read_dir(cache) else {
        return;
    };
    for entry in all.flatten() {
        let ours = entry.file_name().as_bytes().starts_with(NAMED.as_bytes());
        // Not through a symlink, whoever made it.
        if !ours || !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let Ok(dir) = File::open(entry.path()) else {
            continue;
        };
        if flock(&dir, FlockOperation::NonBlockingLockExclusive).is_ok()
            && let Err(error) = fs::remove_dir_all(entry.path())
        {
            tracing::warn!("{} stays: {error}", entry.path().display());
        }
    }
}

/// Move a file to the trash that file managers show, as
/// <https://specifications.freedesktop.org/trash-spec/> says.
fn trash(file: &Original, home: Option<&Path>) -> Outcome<PathBuf> {
    let there = file.stat()?;
    let disk = |stat: &Statx| (stat.stx_dev_major, stat.stx_dev_minor);
    if let Some(home) = home {
        // It need not exist yet.
        let mut above = home
            .ancestors()
            .filter_map(|dir| fs::canonicalize(dir).ok());
        let near = above.next().and_then(|dir| stat(&dir).ok());
        if near.is_some_and(|near| disk(&near) == disk(&there)) {
            match trash_in(file, home, None) {
                // The same disk, mounted twice.
                Err(trouble) if crosses(&trouble) => {}
                result => return result,
            }
        }
    }
    let top = top_of(file.dir())?;
    let dir = disk_trash(&top).ok_or(Trouble::NoTrash)?;
    match trash_in(file, &dir, Some(&top)) {
        Err(trouble) if crosses(&trouble) => Err(Trouble::NoTrash),
        result => result,
    }
}

fn home_trash() -> Option<PathBuf> {
    let set = env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let data = set.filter(|dir| dir.is_absolute());
    let data = data.or_else(|| Some(env::home_dir()?.join(".local/share")))?;
    Some(data.join("Trash"))
}

/// The topmost directory on the same disk.
fn top_of(dir: &Path) -> Outcome<PathBuf> {
    let place = |stat: Statx| (stat.stx_dev_major, stat.stx_dev_minor, stat.stx_mnt_id);
    let dir = fs::canonicalize(dir)?;
    let here = place(stat(&dir)?);
    let same = |dir: &&Path| stat(dir).is_ok_and(|stat| place(stat) == here);
    let top = dir.ancestors().take_while(same).last();
    Ok(top.unwrap_or(&dir).to_owned())
}

/// A directory only you can look into, made if need be.
fn private(dir: &Path) -> bool {
    let _ = DirBuilder::new().mode(0o700).create(dir);
    // Not one that somebody put there for you.
    stat(dir).is_ok_and(|stat| is(&stat, DIRECTORY) && stat.stx_uid == getuid().as_raw())
}

/// The trash on a disk other than your home's.
fn disk_trash(top: &Path) -> Option<PathBuf> {
    let user = getuid().as_raw();
    // One for everybody, if whoever runs the machine made it, and safely.
    let shared = top.join(".Trash");
    let safe = stat(&shared).is_ok_and(|stat| is(&stat, DIRECTORY) && stat.stx_mode & 0o1000 != 0);
    let shared = shared.join(user.to_string());
    if safe && private(&shared) {
        return Some(shared);
    }
    let own = top.join(format!(".Trash-{user}"));
    private(&own).then_some(own)
}

/// Move it to this trash. Paths there are relative to `top`, if there is one.
fn trash_in(file: &Original, trash: &Path, top: Option<&Path>) -> Outcome<PathBuf> {
    if let Some(above) = trash.parent().filter(|_| top.is_none()) {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(above)?;
    }
    let (files, info) = (trash.join("files"), trash.join("info"));
    if ![trash, &files, &info].into_iter().all(private) {
        return Err(Trouble::NoTrash);
    }
    let path = fs::canonicalize(file.dir())?.join(file.name());
    let path = top
        .and_then(|top| path.strip_prefix(top).ok())
        .unwrap_or(&path);
    let note = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        escaped(path),
        jiff::ZonedDateTime::now().strftime("%Y-%m-%dT%H:%M:%S")
    );
    for n in 0..NAMES {
        let name = trash_name(file.name(), n);
        let mut noted = name.clone();
        noted.push(".trashinfo");
        let noted = info.join(noted);
        // Whoever makes this first has the name.
        let made = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&noted);
        let mut made = match made {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            result => result?,
        };
        let to = files.join(name);
        let moved = (made.write_all(note.as_bytes()).map_err(Trouble::from))
            .and_then(|()| shift(file, &to));
        match moved {
            Ok(()) => return Ok(to),
            Err(trouble) => {
                // Our own note, about a file that is not there.
                let _ = fs::remove_file(&noted);
                if !matches!(trouble, Trouble::Taken) {
                    return Err(trouble);
                }
            }
        }
    }
    Err(Trouble::NoTrash)
}

/// A name in the trash, short enough to put `.trashinfo` after it.
fn trash_name(name: &OsStr, n: usize) -> OsString {
    const LONGEST: usize = 225;
    let path = Path::new(name);
    let extension = path.extension().map(OsStr::as_bytes).unwrap_or_default();
    let mut end = Vec::new();
    if n > 0 {
        end.extend(format!(".{}", n + 1).bytes());
    }
    let mut start = name.as_bytes();
    if !extension.is_empty() && extension.len() < 32 {
        start = path.file_stem().unwrap_or(name).as_bytes();
        end.push(b'.');
        end.extend(extension);
    }
    let mut new = start[..start.len().min(LONGEST)].to_vec();
    new.extend(end);
    OsString::from_vec(new)
}

/// As in a URL.
fn escaped(path: &Path) -> String {
    let bytes = path.as_os_str().as_bytes().iter();
    bytes
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                char::from(*b).to_string()
            }
            b => format!("%{b:02X}"),
        })
        .collect()
}

/// What the worker did, for each kind of thing there is to do.
#[derive(Debug)]
pub enum Report {
    /// The job with this number. Says where the file or its copy is now.
    File(u32, Outcome<PathBuf>),
    /// Which of them would not go, out of how many.
    Erased {
        all: usize,
        kept: Vec<(trash::Key, Trouble)>,
    },
    Restored(trash::Key, Outcome<PathBuf>),
    /// The keepsake with this number is a file now, or not.
    Saved(u32, Outcome<PathBuf>),
}

enum Work {
    File(u32, Original, Job),
    Erase(Vec<trash::Thing>),
    Restore(Box<trash::Thing>),
    Save {
        id: u32,
        source: Source,
        dir: PathBuf,
        name: OsString,
    },
}

struct Task {
    work: Work,
    control: Arc<Control>,
}

fn work_on(task: Task, may_erase: bool) -> Report {
    match task.work {
        Work::File(id, file, job) => {
            let result = carry_out(&file, &job, &task.control);
            let from = file.path.display();
            match &result {
                Ok(to) => tracing::info!("{job:?} of {from}: now {}", to.display()),
                Err(why) => tracing::info!("{job:?} of {from}: {why:?}"),
            }
            Report::File(id, result)
        }
        Work::Erase(things) => {
            let all = things.len();
            let kept = if may_erase {
                trash::erase(&things, &task.control)
            } else {
                let kept = things.iter();
                kept.map(|t| (t.key.clone(), Trouble::Forbidden)).collect()
            };
            tracing::info!("deleted {} of {all} from the trash", all - kept.len());
            Report::Erased { all, kept }
        }
        Work::Save {
            id,
            source,
            dir,
            name,
        } => {
            let result = save(source, &dir, &name, &task.control);
            tracing::info!("saving {} in {}: {result:?}", name.display(), dir.display());
            Report::Saved(id, result)
        }
        Work::Restore(thing) => {
            let result = if may_erase {
                trash::restore(&thing, &task.control)
            } else {
                Err(Trouble::Forbidden)
            };
            tracing::info!("restoring {}: {result:?}", thing.name.display());
            Report::Restored(thing.key.clone(), result)
        }
    }
}

/// Does one job after another, so that none holds up the picture.
pub struct Worker {
    tasks: Option<mpsc::Sender<Task>>,
    thread: Option<JoinHandle<()>>,
    controls: Vec<Weak<Control>>,
}

impl Worker {
    /// `tell` hears how each job went, on another thread. Without `may_erase` it
    /// leaves alone what is in the trash.
    pub fn new(may_erase: bool, tell: impl Fn(Report) + Send + 'static) -> io::Result<Worker> {
        let (tasks, todo) = mpsc::channel::<Task>();
        let thread = thread::Builder::new().name("files".into()).spawn(move || {
            for task in todo {
                tell(work_on(task, may_erase));
            }
        })?;
        Ok(Worker {
            tasks: Some(tasks),
            thread: Some(thread),
            controls: Vec::new(),
        })
    }

    pub fn start(&mut self, id: u32, file: Original, job: Job) -> Arc<Control> {
        self.add(Work::File(id, file, job))
    }

    /// Delete these from the trash for good.
    pub fn erase(&mut self, things: Vec<trash::Thing>) -> Arc<Control> {
        self.add(Work::Erase(things))
    }

    /// Put this back where it was before it went in the trash.
    pub fn restore(&mut self, thing: trash::Thing) {
        self.add(Work::Restore(Box::new(thing)));
    }

    /// Make a new file of this in that directory.
    pub fn save(&mut self, id: u32, source: Source, dir: PathBuf, name: OsString) -> Arc<Control> {
        self.add(Work::Save {
            id,
            source,
            dir,
            name,
        })
    }

    fn add(&mut self, work: Work) -> Arc<Control> {
        let control = Arc::new(Control::default());
        self.controls.retain(|control| control.strong_count() > 0);
        self.controls.push(Arc::downgrade(&control));
        let task = Task {
            work,
            control: control.clone(),
        };
        if let Some(tasks) = &self.tasks {
            let _ = tasks.send(task);
        }
        control
    }
}

/// Stops what is going on, and waits until it has cleared up after itself.
impl Drop for Worker {
    fn drop(&mut self) {
        for control in self.controls.iter().filter_map(Weak::upgrade) {
            control.stop();
        }
        self.tasks = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::net::UnixListener, process::Command, sync::mpsc::channel};

    fn bytes(text: &'static [u8]) -> Source {
        Source::Bytes(Box::new(|| Ok(text.to_vec())))
    }

    fn save_as(source: Source, dir: &Path, name: &str) -> Outcome<PathBuf> {
        save(source, dir, OsStr::new(name), &Control::default())
    }

    #[test]
    fn saving_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("Photo 1.png");
        fs::write(&old, "old").unwrap();
        let new = save_as(bytes(b"new"), dir.path(), "Photo 1.png").unwrap();
        assert_eq!(new, dir.path().join("Photo 1 (copy).png"));
        let third = save_as(bytes(b"third"), dir.path(), "Photo 1.png").unwrap();
        assert_eq!(third, dir.path().join("Photo 1 (copy 2).png"));
        assert_eq!(fs::read(old).unwrap(), b"old");
        assert_eq!(fs::read(new).unwrap(), b"new");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
    }

    #[test]
    fn a_tape_has_no_name_until_it_is_saved_whole() {
        let cache = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        // The second way is for disks that cannot do the first.
        for how in [OFlags::TMPFILE, OFlags::DIRECTORY] {
            let mut file = nameless_in(cache.path(), how).unwrap();
            assert_eq!(fs::read_dir(cache.path()).unwrap().count(), 0);
            file.write_all(b"all of it").unwrap();
            let saved = save_as(Source::File(Arc::new(file)), dir.path(), "Tape.mp4");
            assert_eq!(fs::read(saved.unwrap()).unwrap(), b"all of it");
        }
    }

    #[test]
    fn a_tape_on_the_clipboard_has_a_name_as_long_as_its_page() {
        let cache = tempfile::tempdir().unwrap();
        for how in [OFlags::TMPFILE, OFlags::DIRECTORY] {
            let mut file = nameless_in(cache.path(), how).unwrap();
            file.write_all(b"all of it").unwrap();
            let names = Arc::new(Names::new_in(cache.path()).unwrap());
            let named = names.name(&file, "Tape.mp4").unwrap();
            let again = names.name(&file, "Tape.mp4").unwrap();
            assert_eq!(fs::read(&named.path).unwrap(), b"all of it");
            assert_ne!(named.path, again.path);
            // Another run leaves it alone.
            clear_names_in(cache.path());
            assert!(named.path.exists());
            let path = named.path.clone();
            drop(named);
            assert!(!path.exists() && again.path.exists());
            drop((again, names));
            assert_eq!(fs::read_dir(cache.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn names_that_were_left_behind_go_and_nothing_else() {
        let cache = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        fs::write(elsewhere.path().join("mine"), "").unwrap();
        let left = cache.path().join("clipboard-1-0/3");
        fs::create_dir_all(&left).unwrap();
        fs::write(left.join("Tape.mp4"), "").unwrap();
        fs::write(cache.path().join("else"), "").unwrap();
        symlink(elsewhere.path(), cache.path().join("clipboard-2-0")).unwrap();
        clear_names_in(cache.path());
        assert!(!cache.path().join("clipboard-1-0").exists());
        assert!(cache.path().join("else").exists());
        assert!(elsewhere.path().join("mine").exists());
    }

    #[test]
    fn another_file_by_that_name_is_not_what_was_copied() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        assert!(!Seen::look(&path).is_there());
        fs::write(&path, "one").unwrap();
        let (seen, folder) = (Seen::look(&path), Seen::look(dir.path()));
        assert!(seen.is_there() && folder.is_there());
        fs::write(&path, "changed").unwrap();
        assert!(seen.is_there());
        let other = dir.path().join("b");
        fs::write(&other, "two").unwrap();
        fs::rename(other, &path).unwrap();
        assert!(!seen.is_there());
        fs::remove_file(path).unwrap();
        assert!(!seen.is_there());
    }

    #[test]
    fn what_cannot_be_saved_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let broken = Source::Bytes(Box::new(|| Err(io::ErrorKind::InvalidData.into())));
        assert!(save_as(broken, dir.path(), "a").is_err());
        let control = Control::default();
        control.stop();
        let stopped = save(bytes(b"x"), dir.path(), OsStr::new("a"), &control);
        assert!(matches!(stopped, Err(Trouble::Stopped)));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        let gone = save_as(bytes(b"x"), &dir.path().join("gone"), "a");
        assert!(matches!(gone, Err(Trouble::Io(_))));
    }

    /// Two directories, and in the first a file.
    struct Desk {
        dir: tempfile::TempDir,
        a: PathBuf,
        b: PathBuf,
        file: PathBuf,
    }

    fn desk(name: &str) -> Desk {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        let file = a.join(name);
        fs::write(&file, "mine").unwrap();
        Desk { dir, a, b, file }
    }

    /// Never the trash, which would be your own.
    fn act(file: &Original, job: Job) -> Outcome<PathBuf> {
        assert_ne!(job, Job::Trash);
        carry_out(file, &job, &Control::default())
    }

    fn look(path: &Path) -> Original {
        Original::look(path).unwrap()
    }

    /// Everything in there, also what is hidden.
    fn names(dir: &Path) -> Vec<String> {
        let entries = fs::read_dir(dir).unwrap();
        let mut names: Vec<_> = entries
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Whoever runs as root may write anywhere.
    fn root() -> bool {
        getuid().is_root()
    }

    #[test]
    fn moves_a_file_and_copies_it() {
        let d = desk("r.pdf");
        let to = act(&look(&d.file), Job::Move(d.b.clone())).unwrap();
        assert_eq!(to, d.b.join("r.pdf"));
        assert_eq!((names(&d.a), names(&d.b)), (vec![], vec!["r.pdf".into()]));

        let copy = act(&look(&to), Job::Copy(d.a.clone())).unwrap();
        assert_eq!(fs::read_to_string(copy).unwrap(), "mine");
        assert_eq!(names(&d.b), ["r.pdf"]);
    }

    #[test]
    fn never_overwrites() {
        let d = desk("r.pdf");
        let theirs = d.b.join("r.pdf");
        fs::write(&theirs, "theirs").unwrap();
        let file = look(&d.file);
        assert!(matches!(
            act(&file, Job::Move(d.b.clone())),
            Err(Trouble::Taken)
        ));
        for name in ["r (copy).pdf", "r (copy 2).pdf"] {
            let copy = act(&file, Job::Copy(d.b.clone())).unwrap();
            assert_eq!(copy, d.b.join(name));
        }
        // Not even a symlink that leads nowhere.
        fs::remove_file(&theirs).unwrap();
        symlink("nowhere", &theirs).unwrap();
        assert!(matches!(
            act(&file, Job::Move(d.b.clone())),
            Err(Trouble::Taken)
        ));
        assert!(
            act(&file, Job::Copy(d.b.clone()))
                .unwrap()
                .ends_with("r (copy 3).pdf")
        );
        assert_eq!(fs::read_link(&theirs).unwrap(), Path::new("nowhere"));
        assert_eq!(fs::read_to_string(&d.file).unwrap(), "mine");
        assert_eq!(names(&d.b).len(), 4);
    }

    #[test]
    fn a_name_taken_at_the_last_moment_is_safe_too() {
        let d = desk("r");
        for start in [Draft::new, Draft::hidden] {
            let draft = start(&d.b, 0o600).unwrap();
            draft.file().write_all(b"mine").unwrap();
            let to = d.b.join("r");
            fs::write(&to, "theirs").unwrap();
            assert!(matches!(draft.publish(&to), Err(Trouble::Taken)));
            assert_eq!(fs::read_to_string(&to).unwrap(), "theirs");
            fs::remove_file(&to).unwrap();
            // The name is free again.
            draft.publish(&to).unwrap();
            drop(draft);
            assert_eq!(fs::read_to_string(&to).unwrap(), "mine");
            assert_eq!(names(&d.b), ["r"]);
            fs::remove_file(&to).unwrap();
        }
    }

    #[test]
    fn a_draft_leaves_nothing_behind() {
        let d = desk("r");
        for start in [Draft::new, Draft::hidden] {
            let draft = start(&d.b, 0o600).unwrap();
            draft.file().write_all(b"half").unwrap();
            drop(draft);
            assert!(names(&d.b).is_empty());
        }
    }

    #[test]
    fn names_copies() {
        for (name, once, twice) in [
            ("r.pdf", "r (copy).pdf", "r (copy 2).pdf"),
            ("notes", "notes (copy)", "notes (copy 2)"),
            ("a.tar.gz", "a.tar (copy).gz", "a.tar (copy 2).gz"),
        ] {
            assert_eq!(copy_name(name.as_ref(), 0), name);
            assert_eq!(copy_name(name.as_ref(), 1), once);
            assert_eq!(copy_name(name.as_ref(), 2), twice);
        }
        let odd = OsStr::from_bytes(b"\xff\xfe.txt");
        assert_eq!(copy_name(odd, 1).as_bytes(), b"\xff\xfe (copy).txt");
    }

    #[test]
    fn keeps_its_hands_off_another_file() {
        let d = desk("r");
        let file = look(&d.file);
        // Editors save like this.
        fs::write(d.a.join("new"), "other").unwrap();
        fs::rename(d.a.join("new"), &d.file).unwrap();
        for job in [Job::Move(d.b.clone()), Job::Copy(d.b.clone())] {
            assert!(matches!(act(&file, job), Err(Trouble::Replaced)));
        }
        // It happened only after we looked.
        assert!(matches!(
            shift(&file, &d.b.join("r")),
            Err(Trouble::Replaced)
        ));
        assert_eq!(fs::read_to_string(&d.file).unwrap(), "other");
        fs::remove_file(&d.file).unwrap();
        for job in [Job::Move(d.b.clone()), Job::Copy(d.b.clone())] {
            assert!(matches!(act(&file, job), Err(Trouble::Gone)));
        }
        fs::remove_dir(&d.a).unwrap();
        assert!(matches!(file.check(), Err(Trouble::Gone)));
        assert!(names(&d.b).is_empty());
    }

    #[test]
    fn an_edited_file_is_still_that_file() {
        let d = desk("r");
        let file = look(&d.file);
        fs::write(&d.file, "mine, and more").unwrap();
        let to = act(&file, Job::Move(d.b.clone())).unwrap();
        assert_eq!(fs::read_to_string(to).unwrap(), "mine, and more");
    }

    #[test]
    fn moves_symlinks_and_copies_what_they_lead_to() {
        let d = desk("r");
        let link = d.a.join("link");
        symlink("r", &link).unwrap();
        let copy = act(&look(&link), Job::Copy(d.b.clone())).unwrap();
        assert!(copy.ends_with("link") && !copy.is_symlink());
        assert_eq!(fs::read_to_string(&copy).unwrap(), "mine");
        fs::remove_file(&copy).unwrap();

        let to = act(&look(&link), Job::Move(d.b.clone())).unwrap();
        assert_eq!(fs::read_link(&to).unwrap(), Path::new("r"));
        assert_eq!(names(&d.a), ["r"]);
        // From there it leads nowhere. It can go back, but not be copied.
        let broken = look(&to);
        assert!(matches!(
            act(&broken, Job::Copy(d.a.clone())),
            Err(Trouble::NotCopyable)
        ));
        act(&broken, Job::Move(d.a.clone())).unwrap();
        assert_eq!(fs::read_to_string(&link).unwrap(), "mine");
    }

    #[test]
    fn waits_for_no_pipe_and_copies_no_socket() {
        let d = desk("r");
        let (pipe, socket) = (d.a.join("pipe"), d.a.join("socket"));
        assert!(
            Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .unwrap()
                .success()
        );
        let _listener = UnixListener::bind(&socket).unwrap();
        for path in [&pipe, &socket] {
            let copied = act(&look(path), Job::Copy(d.b.clone()));
            assert!(matches!(copied, Err(Trouble::NotCopyable)), "{copied:?}");
        }
        act(&look(&pipe), Job::Move(d.b.clone())).unwrap();
        assert_eq!(names(&d.b), ["pipe"]);
    }

    #[test]
    fn says_so_where_it_may_not_write() {
        if root() {
            return;
        }
        let d = desk("r");
        let lock = |dir: &Path, mode| {
            fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
        };
        let denied = |result: Outcome<PathBuf>| matches!(result, Err(Trouble::Io(e)) if e.kind() == io::ErrorKind::PermissionDenied);
        let file = look(&d.file);
        lock(&d.b, 0o500);
        assert!(denied(act(&file, Job::Move(d.b.clone()))));
        assert!(denied(act(&file, Job::Copy(d.b.clone()))));
        lock(&d.b, 0o700);
        lock(&d.a, 0o500);
        assert!(denied(act(&file, Job::Move(d.b.clone()))));
        act(&file, Job::Copy(d.b.clone())).unwrap();
        assert!(denied(trash(&file, Some(&d.dir.path().join("Trash")))));
        lock(&d.a, 0o700);
        assert!(names(&d.dir.path().join("Trash/info")).is_empty());
        assert_eq!(fs::read_to_string(&d.file).unwrap(), "mine");
    }

    #[test]
    fn stops_without_a_trace() {
        let d = desk("r");
        let control = Control::default();
        control.stop();
        let file = look(&d.file);
        for job in [Job::Move(d.b.clone()), Job::Copy(d.b.clone())] {
            let result = carry_out(&file, &job, &control);
            assert!(matches!(result, Err(Trouble::Stopped)));
        }
        // Or in the middle.
        let source = File::open(&d.file).unwrap();
        let draft = Draft::new(&d.b, 0o600).unwrap();
        assert!(matches!(
            pour(&source, draft.file(), &control),
            Err(Trouble::Stopped)
        ));
        drop(draft);
        assert!(names(&d.b).is_empty());
        assert_eq!(fs::read_to_string(&d.file).unwrap(), "mine");
    }

    #[test]
    fn a_copy_may_do_no_more_than_the_original() {
        let d = desk("r");
        let mode = |path: &Path| fs::metadata(path).unwrap().mode() & 0o7777;
        fs::set_permissions(&d.file, std::os::unix::fs::PermissionsExt::from_mode(0o500)).unwrap();
        let copy = act(&look(&d.file), Job::Copy(d.b.clone())).unwrap();
        assert_eq!(mode(&copy), 0o500);
    }

    /// As between two disks, but on one, so that it can be tested anywhere.
    #[test]
    fn moves_across_disks_with_all_that_belongs_to_it() {
        let d = desk("r");
        let old = Timespec {
            tv_sec: 1_000_000,
            tv_nsec: 5,
        };
        let file = File::options().write(true).open(&d.file).unwrap();
        let times = Timestamps {
            last_access: old,
            last_modification: old,
        };
        futimens(&file, &times).unwrap();
        fchmod(&file, Mode::from_raw_mode(0o640)).unwrap();
        let to = d.b.join("r");
        let across = |file: &Original, to: &Path| move_across(file, &d.b, to, &Control::default());
        across(&look(&d.file), &to).unwrap();
        let there = fs::metadata(&to).unwrap();
        assert_eq!((there.mode() & 0o7777, there.mtime()), (0o640, 1_000_000));
        assert_eq!((names(&d.a), names(&d.b)), (vec![], vec!["r".into()]));

        // Taken.
        fs::write(&d.file, "second").unwrap();
        assert!(matches!(across(&look(&d.file), &to), Err(Trouble::Taken)));
        assert_eq!(fs::read_to_string(&to).unwrap(), "mine");
        assert_eq!(fs::read_to_string(&d.file).unwrap(), "second");

        // A symlink, even a broken one.
        let link = d.a.join("link");
        symlink("nowhere", &link).unwrap();
        across(&look(&link), &d.b.join("link")).unwrap();
        assert_eq!(
            fs::read_link(d.b.join("link")).unwrap(),
            Path::new("nowhere")
        );
        assert_eq!(names(&d.a), ["r"]);
    }

    #[test]
    fn moves_to_a_disk_that_really_is_another() {
        let d = desk("r");
        let Ok(there) = tempfile::tempdir_in("/dev/shm") else {
            return;
        };
        let disk = |path: &Path| fs::metadata(path).unwrap().dev();
        if disk(there.path()) == disk(&d.a) {
            return;
        }
        fs::write(&d.file, vec![7; 3 << 20]).unwrap();
        let to = act(&look(&d.file), Job::Move(there.path().into())).unwrap();
        assert_eq!(fs::read(to).unwrap(), vec![7; 3 << 20]);
        assert!(names(&d.a).is_empty());
        assert_eq!(names(there.path()), ["r"]);
    }

    #[test]
    fn puts_it_in_the_trash_so_that_it_can_be_restored() {
        let d = desk("50% off, naïve.pdf");
        let home = d.dir.path().join("data/Trash");
        let to = trash(&look(&d.file), Some(&home)).unwrap();
        assert_eq!(fs::read_to_string(&to).unwrap(), "mine");
        assert!(names(&d.a).is_empty());
        let note = home.join("info/50% off, naïve.pdf.trashinfo");
        let note = fs::read_to_string(note).unwrap();
        let lines: Vec<_> = note.lines().collect();
        assert_eq!(lines[0], "[Trash Info]");
        let end = "/a/50%25%20off%2C%20na%C3%AFve.pdf";
        assert!(
            lines[1].starts_with("Path=/") && lines[1].ends_with(end),
            "{note}"
        );
        assert_eq!(lines[2].len(), "DeletionDate=2026-12-31T23:59:59".len());
        assert_eq!(fs::metadata(&home).unwrap().mode() & 0o777, 0o700);

        // Another by that name.
        fs::write(&d.file, "second").unwrap();
        let second = trash(&look(&d.file), Some(&home)).unwrap();
        assert!(second.ends_with("50% off, naïve.2.pdf"));
        assert_eq!(fs::read_to_string(&to).unwrap(), "mine");
        assert_eq!(names(&home.join("info")).len(), 2);
    }

    #[test]
    fn a_disk_has_a_trash_of_its_own() {
        let d = desk("r");
        let user = getuid().as_raw();
        let top = d.dir.path();
        let own = disk_trash(top).unwrap();
        assert_eq!(own, top.join(format!(".Trash-{user}")));
        trash_in(&look(&d.file), &own, Some(top)).unwrap();
        let note = fs::read_to_string(own.join("info/r.trashinfo")).unwrap();
        assert!(note.contains("\nPath=a/r\n"), "{note}");

        // One for everybody counts only with the sticky bit.
        let shared = top.join(".Trash");
        fs::create_dir(&shared).unwrap();
        assert_eq!(disk_trash(top), Some(own.clone()));
        let sticky = std::os::unix::fs::PermissionsExt::from_mode(0o1777);
        fs::set_permissions(&shared, sticky).unwrap();
        assert_eq!(disk_trash(top), Some(shared.join(user.to_string())));
        // And no symlink that leads who knows where.
        fs::remove_dir_all(&own).unwrap();
        fs::remove_dir_all(&shared).unwrap();
        symlink(&d.b, &own).unwrap();
        assert_eq!(disk_trash(top), None);
    }

    #[test]
    fn long_names_fit_in_the_trash() {
        let long = format!("{}.pdf", "x".repeat(251));
        let d = desk(&long);
        let to = trash(&look(&d.file), Some(&d.dir.path().join("Trash"))).unwrap();
        assert!(to.to_str().unwrap().ends_with("xx.pdf"));
        assert_eq!(trash_name("r.pdf".as_ref(), 0), "r.pdf");
        assert_eq!(trash_name(".pdf".as_ref(), 1), ".pdf.2");
    }

    #[test]
    fn works_through_its_jobs_and_stops_when_dropped() {
        let d = desk("r");
        let (tell, told) = channel();
        let tell = move |report| match report {
            Report::File(id, result) => tell.send((id, result.is_ok())).unwrap(),
            other => panic!("{other:?}"),
        };
        let mut worker = Worker::new(false, tell).unwrap();
        let file = look(&d.file);
        for id in 0..3 {
            worker.start(id, file.clone(), Job::Copy(d.b.clone()));
        }
        for id in 0..3 {
            assert_eq!(told.recv().unwrap(), (id, true));
        }
        drop(worker);
        assert!(told.recv().is_err());
        assert_eq!(names(&d.b), ["r", "r (copy 2)", "r (copy)"]);
    }
}
