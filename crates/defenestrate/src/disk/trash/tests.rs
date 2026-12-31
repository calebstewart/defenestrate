use super::*;
use rustix::fs::{Timestamps, utimensat};
use std::{
    os::unix::fs::{MetadataExt, symlink},
    process::Command,
};

/// A trash in a temporary directory, and one beside it to restore to.
struct Bin {
    dir: tempfile::TempDir,
    trash: PathBuf,
    desk: PathBuf,
}

fn bin() -> Bin {
    let dir = tempfile::tempdir().unwrap();
    let (trash, desk) = (dir.path().join("data/Trash"), dir.path().join("desk"));
    make(&trash);
    fs::create_dir(&desk).unwrap();
    Bin { dir, trash, desk }
}

fn make(trash: &Path) {
    fs::create_dir_all(trash.join("files")).unwrap();
    fs::create_dir_all(trash.join("info")).unwrap();
}

impl Bin {
    fn put(&self, entry: &str, text: &str) {
        fs::write(self.trash.join("files").join(entry), text).unwrap();
    }

    fn put_folder(&self, entry: &str) -> PathBuf {
        let folder = self.trash.join("files").join(entry);
        fs::create_dir_all(folder.join("deep/deeper")).unwrap();
        fs::write(folder.join("deep/deeper/one"), "one").unwrap();
        fs::write(folder.join("two"), "two!").unwrap();
        folder
    }

    fn note(&self, entry: &str, note: impl AsRef<[u8]>) {
        fs::write(self.info(entry), note).unwrap();
    }

    /// As if it had been in `desk`.
    fn was_on_desk(&self, entry: &str) {
        let path = self.desk.join(entry);
        let path = path.display();
        self.note(
            entry,
            format!("[Trash Info]\nPath={path}\nDeletionDate=2026-12-31T23:59:59\n"),
        );
    }

    fn info(&self, entry: &str) -> PathBuf {
        self.trash.join(format!("info/{entry}.trashinfo"))
    }

    fn list(&self) -> Vec<Thing> {
        let can = Can::home(&self.trash).unwrap();
        let mut things = can.list();
        sort(&mut things);
        things
    }

    fn one(&self) -> Thing {
        let mut things = self.list();
        assert_eq!(things.len(), 1);
        things.remove(0)
    }

    fn left(&self) -> Vec<String> {
        inside(&self.trash.join("files"))
    }
}

fn inside(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).unwrap();
    let mut names: Vec<_> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn empty(things: &[Thing]) -> Vec<Trouble> {
    let kept = erase(things, &Control::default());
    kept.into_iter().map(|(_, trouble)| trouble).collect()
}

fn back(thing: &Thing) -> Outcome<PathBuf> {
    restore(thing, &Control::default())
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn lists_what_is_there() {
    let b = bin();
    b.put("report.2.pdf", "12345");
    b.note(
        "report.2.pdf",
        "[Trash Info]\nPath=/home/a/na%C3%AFve%20report.pdf\nDeletionDate=2026-12-30T10:00:00\nPath=/no\n",
    );
    b.put_folder("folder");
    b.note(
        "folder",
        "[Trash Info]\nDeletionDate=2026-12-31T10:00:00\nPath=/home/a/folder\n",
    );
    b.put("nobody", "knows");
    b.note("without a file", "[Trash Info]\nPath=/home/a/b\n");
    symlink("/etc/passwd", b.trash.join("files/link")).unwrap();
    let things = b.list();
    let names: Vec<_> = things.iter().map(|t| t.name.to_str().unwrap()).collect();
    assert_eq!(names, ["folder", "naïve report.pdf", "link", "nobody"]);
    assert_eq!((&things[0].kind, things[0].size), (&Kind::Folder, None));
    assert_eq!(
        things[1].origin.as_deref(),
        Some("/home/a/naïve report.pdf".as_ref())
    );
    assert_eq!(things[1].size, Some(5));
    assert_eq!(things[1].when.unwrap().to_string(), "2026-12-30T10:00:00");
    assert_eq!(things[2].kind, Kind::Link("/etc/passwd".into()));
    assert!(things[3].origin.is_none() && things[3].when.is_none());
    assert!(things.iter().all(|t| t.disk().is_none()));
    assert_eq!(weigh(&things[0]), Weight { bytes: 7, files: 2 });
}

#[test]
fn believes_no_strange_note() {
    let b = bin();
    b.put("x", "mine");
    for note in [
        "",
        "Path=/home/a/x\n",
        "[Other]\nPath=/home/a/x\n",
        "[Trash Info]\n",
        "[Trash Info]\nPath=\n",
        "[Trash Info]\nPath=/\n",
        "[Trash Info]\nPath=../x\n",
        "[Trash Info]\nPath=/home/a/../../etc/x\n",
        "[Trash Info]\nPath=/home/%2e%2e/x\n",
        "[Trash Info]\nPath=/home/a%00/x\n",
        "[Trash Info]\nPath=/home/%zz\n",
        "[Trash Info]\nPath=/home/%4\n",
        "[Trash Info]\nPath=/home/%+4\n",
        // Only the first counts, even if it is bad.
        "[Trash Info]\nPath=/a/../b\nPath=/home/a/x\n",
    ] {
        b.note("x", note);
        let thing = b.one();
        assert_eq!(
            (&thing.origin, thing.name.to_str()),
            (&None, Some("x")),
            "{note:?}"
        );
        assert!(matches!(back(&thing), Err(Trouble::NoNote)));
    }
    b.note(
        "x",
        "[Trash Info]\r\nPath=sub/x\r\nDeletionDate=yesterday\r\n",
    );
    let thing = b.one();
    assert_eq!(thing.origin, Some(b.dir.path().join("data/sub/x")));
    assert_eq!(thing.when, None);
    // Names need not be text.
    b.note("x", "[Trash Info]\nPath=/home/%ff%FE\n");
    assert_eq!(b.one().name.as_bytes(), b"\xff\xfe");

    // Neither a long one, nor one that is no file: a pipe would hold us up.
    b.note(
        "x",
        format!("[Trash Info]\nPath=/a/x\n{}", "#".repeat(1 << 17)),
    );
    assert!(b.one().origin.is_none());
    fs::remove_file(b.info("x")).unwrap();
    let elsewhere = b.dir.path().join("elsewhere");
    fs::write(&elsewhere, "[Trash Info]\nPath=/a/x\n").unwrap();
    symlink(&elsewhere, b.info("x")).unwrap();
    assert!(b.one().origin.is_none());
    fs::remove_file(b.info("x")).unwrap();
    let made = Command::new("mkfifo").arg(b.info("x")).status().unwrap();
    assert!(made.success());
    assert!(b.one().origin.is_none());
    assert!(empty(&b.list()).is_empty());
}

#[test]
fn follows_no_symlink_to_a_trash() {
    let b = bin();
    b.put("x", "mine");
    let link = b.dir.path().join("link");
    symlink(&b.trash, &link).unwrap();
    assert!(Can::home(&link).is_none());
    for part in ["files", "info"] {
        let (from, to) = (b.trash.join(part), b.dir.path().join("moved"));
        fs::rename(&from, &to).unwrap();
        symlink(&to, &from).unwrap();
        assert!(Can::home(&b.trash).is_none(), "{part}");
        fs::remove_file(&from).unwrap();
        fs::rename(&to, &from).unwrap();
    }
    assert!(Can::home(&b.trash).is_some());
}

#[test]
fn finds_both_kinds_on_a_disk() {
    let disk = tempfile::tempdir().unwrap();
    let top = disk.path();
    let user = getuid().as_raw();
    assert!(Can::on(top).is_empty());
    make(&top.join(format!(".Trash-{user}")));
    let shared = top.join(format!(".Trash/{user}"));
    make(&shared);
    // Without the sticky bit it does not count.
    mode(&top.join(".Trash"), 0o777);
    assert_eq!(Can::on(top).len(), 1);
    mode(&top.join(".Trash"), 0o1777);
    assert_eq!(Can::on(top).len(), 2);
    // Nor does a symlink.
    fs::rename(top.join(".Trash"), top.join("real")).unwrap();
    symlink("real", top.join(".Trash")).unwrap();
    assert_eq!(Can::on(top).len(), 1);

    // Its notes may only speak of that disk.
    let can = Can::on(top).remove(0);
    for (n, (path, fine)) in [
        ("a/x", true),
        ("/etc/x", false),
        ("../x", false),
        (".", false),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(can.place.path.join(format!("files/{n}")), "x").unwrap();
        let note = format!("[Trash Info]\nPath={path}\n");
        fs::write(can.place.path.join(format!("info/{n}.trashinfo")), note).unwrap();
        let things = can.list();
        let thing = things
            .iter()
            .find(|t| t.key.entry == *n.to_string())
            .unwrap();
        assert_eq!(thing.origin.is_some(), fine, "{path}");
        assert_eq!(thing.disk(), Some(top));
    }
}

#[test]
fn restores_within_a_disk_only() {
    let disk = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let trash = disk.path().join(format!(".Trash-{}", getuid().as_raw()));
    make(&trash);
    let look = |path: &str| {
        fs::write(trash.join("files/x"), "mine").unwrap();
        let note = format!("[Trash Info]\nPath={path}\n");
        fs::write(trash.join("info/x.trashinfo"), note).unwrap();
        Can::on(disk.path()).remove(0).list().remove(0)
    };
    symlink(elsewhere.path(), disk.path().join("out")).unwrap();
    assert!(matches!(back(&look("out/x")), Err(Trouble::NoNote)));
    assert!(inside(elsewhere.path()).is_empty());
    assert!(matches!(back(&look("gone/x")), Err(Trouble::NoFolder)));
    fs::create_dir(disk.path().join("a")).unwrap();
    assert_eq!(back(&look("a/x")).unwrap(), disk.path().join("a/x"));
    assert_eq!(back(&look("x")).unwrap(), disk.path().join("x"));
    assert!(inside(&trash.join("files")).is_empty());
    assert!(inside(&trash.join("info")).is_empty());
}

#[test]
fn restores_and_never_overwrites() {
    let b = bin();
    b.put("x", "mine");
    b.was_on_desk("x");
    let thing = b.one();
    fs::write(b.desk.join("x"), "theirs").unwrap();
    assert!(matches!(back(&thing), Err(Trouble::Taken)));
    fs::remove_file(b.desk.join("x")).unwrap();
    symlink("nowhere", b.desk.join("x")).unwrap();
    assert!(matches!(back(&thing), Err(Trouble::Taken)));
    fs::remove_file(b.desk.join("x")).unwrap();
    assert!(b.info("x").exists());

    fs::rename(&b.desk, b.dir.path().join("away")).unwrap();
    assert!(matches!(back(&thing), Err(Trouble::NoFolder)));
    // It is not made for it either.
    assert!(!b.desk.exists());
    fs::write(&b.desk, "a file").unwrap();
    assert!(matches!(back(&thing), Err(Trouble::NoFolder)));
    fs::remove_file(&b.desk).unwrap();
    fs::rename(b.dir.path().join("away"), &b.desk).unwrap();
    assert_eq!(b.left(), ["x"]);

    assert_eq!(back(&thing).unwrap(), b.desk.join("x"));
    assert_eq!(fs::read_to_string(b.desk.join("x")).unwrap(), "mine");
    assert!(b.left().is_empty() && !b.info("x").exists());
    assert!(matches!(back(&thing), Err(Trouble::Gone)));

    // A directory goes whole, even one you may not write to.
    let folder = b.put_folder("f");
    mode(&folder, 0o555);
    b.was_on_desk("f");
    back(&b.one()).unwrap();
    let there = b.desk.join("f");
    assert_eq!(fs::metadata(&there).unwrap().mode() & 0o777, 0o555);
    assert_eq!(fs::read(there.join("deep/deeper/one")).unwrap(), b"one");
    mode(&there, 0o755);
}

#[test]
fn restores_to_another_disk() {
    let b = bin();
    let Ok(there) = tempfile::tempdir_in("/dev/shm") else {
        return;
    };
    let disk = |path: &Path| fs::metadata(path).unwrap().dev();
    if disk(there.path()) == disk(&b.desk) {
        return;
    }
    let note = |name| format!("[Trash Info]\nPath={}/{name}\n", there.path().display());
    b.put("x", "mine");
    b.note("x", note("x"));
    back(&b.one()).unwrap();
    assert_eq!(fs::read(there.path().join("x")).unwrap(), b"mine");
    assert!(b.left().is_empty() && !b.info("x").exists());
    b.put_folder("f");
    b.note("f", note("f"));
    assert!(matches!(back(&b.one()), Err(Trouble::Across)));
    assert_eq!(inside(there.path()), ["x"]);
    assert!(b.trash.join("files/f/deep/deeper/one").exists());
}

#[test]
fn deletes_all_of_it_and_nothing_else() {
    let b = bin();
    let safe = b.desk.join("safe");
    fs::create_dir(&safe).unwrap();
    fs::write(safe.join("precious"), "precious").unwrap();
    let folder = b.put_folder("folder");
    symlink(&safe, folder.join("link to a folder")).unwrap();
    symlink(safe.join("precious"), folder.join("deep/link")).unwrap();
    fs::hard_link(safe.join("precious"), folder.join("same")).unwrap();
    symlink(&safe, b.trash.join("files/link")).unwrap();
    b.put("x", "x");
    for entry in ["folder", "link", "x"] {
        b.was_on_desk(entry);
    }
    b.note("not yet here", "[Trash Info]\nPath=/a/b\n");
    let things = b.list();
    // It came after we looked.
    b.put("late", "late");
    let control = Control::default();
    assert!(erase(&things, &control).is_empty());
    assert_eq!((control.left(), control.share()), (0, 1.0));
    assert_eq!(b.left(), ["late"]);
    assert_eq!(inside(&b.trash.join("info")), ["not yet here.trashinfo"]);
    assert_eq!(inside(&b.trash), ["files", "info"]);
    assert_eq!(fs::read(safe.join("precious")).unwrap(), b"precious");
}

#[test]
fn deletes_only_what_was_shown() {
    let b = bin();
    b.put("x", "mine");
    b.was_on_desk("x");
    let thing = b.one();
    fs::write(b.trash.join("new"), "another").unwrap();
    fs::rename(b.trash.join("new"), b.trash.join("files/x")).unwrap();
    assert!(matches!(
        empty(std::slice::from_ref(&thing))[..],
        [Trouble::Replaced]
    ));
    assert!(matches!(back(&thing), Err(Trouble::Replaced)));
    // Or at the last moment, after the check.
    let can = thing.place.open().unwrap();
    let aside = can.aside().unwrap();
    let taken = can.take_out(&thing, aside.as_fd(), "y".as_ref());
    assert!(matches!(taken, Err(Trouble::Replaced)));
    assert_eq!(fs::read(b.trash.join("files/x")).unwrap(), b"another");
    assert!(b.info("x").exists());

    // Its note, on the other hand, is replaced: that stays.
    let thing = b.one();
    fs::write(b.trash.join("new"), "[Trash Info]\nPath=/other\n").unwrap();
    fs::rename(b.trash.join("new"), b.info("x")).unwrap();
    assert!(empty(std::slice::from_ref(&thing)).is_empty());
    assert!(b.left().is_empty() && b.info("x").exists());
    assert!(matches!(empty(&[thing])[..], [Trouble::Gone]));
}

#[test]
fn deletes_what_is_locked_and_what_is_deep() {
    let b = bin();
    let folder = b.put_folder("folder");
    mode(&folder.join("deep/deeper"), 0o000);
    mode(&folder.join("deep"), 0o500);
    mode(&folder, 0o500);
    // Deeper than any path may be long, and than we may have files open.
    let deep = b.trash.join("files/deep");
    fs::create_dir(&deep).unwrap();
    let mut at = File::open(&deep).unwrap().into();
    for _ in 0..3000 {
        let name = "a long name for a directory";
        mkdirat(&at, name, Mode::RWXU).unwrap();
        at = openat(&at, name, LOOK | OFlags::DIRECTORY, Mode::empty()).unwrap();
    }
    assert!(empty(&b.list()).is_empty());
    assert_eq!(inside(&b.trash), ["files", "info"]);
    assert!(b.left().is_empty());
}

#[test]
fn stops_between_two() {
    let b = bin();
    b.put_folder("folder");
    b.put("x", "mine");
    let control = Control::default();
    control.stop();
    let kept = erase(&b.list(), &control);
    assert!(kept.iter().all(|(_, why)| matches!(why, Trouble::Stopped)));
    assert_eq!(b.left(), ["folder", "x"]);
}

#[test]
fn clears_up_after_a_crash() {
    let b = bin();
    let aside = b.trash.join(ASIDE);
    // No process has a number like that. The others are not ours to clear.
    let own = format!("{OURS}{}-9", std::process::id());
    for name in [&format!("{OURS}999999999-3"), &own, "123456"] {
        fs::create_dir_all(aside.join(name).join("rest")).unwrap();
    }
    b.put("x", "mine");
    assert!(empty(&b.list()).is_empty());
    assert_eq!(inside(&aside), ["123456".to_owned(), own]);
}

#[test]
fn keeps_the_list_of_sizes() {
    let b = bin();
    b.put_folder("a b");
    b.was_on_desk("a b");
    b.put_folder("other");
    b.was_on_desk("other");
    let time = rustix::fs::Timespec {
        tv_sec: 1000,
        tv_nsec: 0,
    };
    let times = Timestamps {
        last_access: time,
        last_modification: time,
    };
    for entry in ["a b", "other"] {
        utimensat(CWD, b.info(entry), &times, AtFlags::empty()).unwrap();
    }
    let list = b.trash.join(SIZES);
    // The last is out of date, or nonsense.
    fs::write(&list, "77 1000 a%20b\n5 999 other\nrubbish\n1 1 %2e%2e\n").unwrap();
    let things = b.list();
    assert_eq!((things[0].size, things[1].size), (Some(77), None));
    assert!(empty(&things[..1]).is_empty());
    assert_eq!(fs::read_to_string(&list).unwrap(), "5 999 other\n");
    // And no other file is written to instead.
    let safe = b.desk.join("safe");
    fs::write(&safe, "5 999 other\n").unwrap();
    fs::remove_file(&list).unwrap();
    symlink(&safe, &list).unwrap();
    assert!(empty(&b.list()).is_empty());
    assert_eq!(fs::read_to_string(&safe).unwrap(), "5 999 other\n");
}

#[test]
fn looks_on_every_disk_once() {
    let b = bin();
    b.put("x", "mine");
    b.was_on_desk("x");
    let disk = tempfile::tempdir().unwrap();
    let trash = disk.path().join(format!(".Trash-{}", getuid().as_raw()));
    make(&trash);
    fs::write(trash.join("files/y"), "on the disk").unwrap();
    let top = disk.path().to_owned();
    // As if it were mounted twice.
    let again = b.dir.path().join("again");
    symlink(&top, &again).unwrap();
    let mounts = Mounts::Only(vec![top.clone(), again, "/nowhere".into()]);
    let watch = inotify::init(inotify::CreateFlags::NONBLOCK).unwrap();
    let home = Some(b.trash.clone());
    let busy = Busy::default();
    let listing = look(home.clone(), &mounts, &busy, &watch);
    let names: Vec<_> = listing.things.iter().map(|t| &t.name).collect();
    assert_eq!(names, ["x", "y"]);
    assert_eq!(listing.silent, 0);
    assert_eq!(listing.things[1].disk(), Some(top.as_path()));

    // It hears of changes.
    let mut buffer = [std::mem::MaybeUninit::uninit(); 4096];
    assert!(inotify::Reader::new(&watch, &mut buffer).next().is_err());
    b.put("z", "new");
    assert!(inotify::Reader::new(&watch, &mut buffer).next().is_ok());

    // One that hangs is not asked again.
    busy.lock().unwrap().insert(top);
    assert_eq!(look(home, &mounts, &busy, &watch).silent, 1);
}

#[test]
fn reads_the_table_of_mounts() {
    let table = b"22 1 0:20 / /proc rw - proc proc rw\n\
        36 35 98:0 /mnt1 /media/my\\040disk rw,noatime master:1 shared:2 - ext4 /dev/sda rw\n\
        37 35 0:9 / /home rw - autofs auto rw\nrubbish\n";
    let all: Vec<_> = mounted(table).collect();
    assert_eq!(all.len(), 3);
    assert_eq!(all[1], ("/media/my disk".into(), &b"ext4"[..]));
    assert_eq!(unoctal(b"a\\0"), b"a\\0");
}

/// With a disk really mounted in it, where the system lets us do that.
#[test]
fn never_goes_into_another_disk() {
    let inner = "disk::trash::tests::with_a_disk_in_it";
    // The mount is gone when it ends, and then all of this can go.
    let room = tempfile::tempdir().unwrap();
    let ran = Command::new("unshare")
        .env("TMPDIR", room.path())
        .args(["--user", "--map-root-user", "--mount"])
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", inner, "--ignored", "--nocapture"])
        .output();
    let Ok(ran) = ran else { return };
    let said = String::from_utf8_lossy(&ran.stderr);
    if said.contains("unshare: ") {
        eprintln!("cannot mount here: {said}");
        return;
    }
    assert!(ran.status.success(), "{said}");
}

#[test]
#[ignore = "runs in a namespace of its own, by the test above"]
fn with_a_disk_in_it() {
    let b = bin();
    let folder = b.put_folder("folder");
    let disk = folder.join("deep/disk");
    fs::create_dir(&disk).unwrap();
    let mounted = Command::new("mount")
        .args(["-t", "tmpfs", "none"])
        .arg(&disk)
        .status();
    if !mounted.is_ok_and(|status| status.success()) {
        return;
    }
    fs::write(disk.join("precious"), "precious").unwrap();
    let things = b.list();
    assert!(matches!(empty(&things)[..], [Trouble::Mounted]));
    // Nothing is lost at all.
    assert!(folder.join("two").exists() && disk.join("precious").exists());
    // Even if it turns up only once we are at it.
    let result = unmake(
        things[0].place.open().unwrap().files.as_fd(),
        "folder".into(),
        &Control::default(),
    );
    assert!(result.is_err());
    let found = Command::new("find")
        .arg(&b.trash)
        .args(["-name", "precious"])
        .output();
    assert!(!found.unwrap().stdout.is_empty());
}

/// Or a disk with a trash could not be unmounted for as long as we run.
#[test]
fn keeps_nothing_open_in_between() {
    let b = bin();
    b.put("x", "words");
    b.was_on_desk("x");
    let thing = b.one();
    let within = b.dir.path().canonicalize().unwrap();
    let open = fs::read_dir("/proc/self/fd").unwrap();
    let open = open.filter_map(|fd| fs::read_link(fd.ok()?.path()).ok());
    assert_eq!(open.filter(|path| path.starts_with(&within)).count(), 0);

    // So the whole trash may be another by now, even with the same file in it.
    let data = b.trash.with_file_name("elsewhere");
    fs::rename(&b.trash, &data).unwrap();
    make(&b.trash);
    fs::hard_link(data.join("files/x"), b.trash.join("files/x")).unwrap();
    assert!(matches!(
        empty(std::slice::from_ref(&thing))[..],
        [Trouble::Gone]
    ));
    assert!(matches!(back(&thing), Err(Trouble::Gone)));
    assert_eq!(b.left(), ["x"]);
}
