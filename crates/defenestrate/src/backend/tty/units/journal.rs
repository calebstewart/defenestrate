//! What a unit has written to the journal, as `journalctl` reads it.
//!
//! It runs while a drawer is out: one that follows, and now and then one that looks for older
//! lines. They read and change nothing. Each reading has threads of its own, so a large journal
//! on a slow disk holds up nobody.

use crate::servers::{Barred, News, Page, written};
use defenestrate_world::{
    console::{Level, Line},
    units::{Side, UnitId},
};
use jiff::{Timestamp, tz::TimeZone};
use smithay::reexports::calloop::channel;
use std::{
    cell::RefCell,
    ffi::OsString,
    io::{self, BufRead, BufReader, Read},
    process::{Child, ChildStderr, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{self, RecvTimeoutError, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

const PROGRAM: &str = "journalctl";
/// So many lines are read at once: the newest, and each time that you want older ones.
const NEWEST: usize = 500;
const OLDER: usize = 1000;
/// What comes in within this time is shown together.
const GATHER: Duration = Duration::from_millis(100);
/// After so long without a line there is probably none.
const QUIET: Duration = Duration::from_secs(2);
/// As much of one field as we read. `Line` cuts it off well before that.
const LONGEST: usize = 64 * 1024;

pub(super) struct Journal {
    news: channel::Sender<News>,
    program: OsString,
    /// Where it is, for tests. Otherwise it is the computer's.
    place: Vec<OsString>,
    reading: RefCell<Option<Reading>>,
}

/// One log that is being read. It ends with this.
struct Reading {
    round: u32,
    unit: UnitId,
    programs: Programs,
}

/// Those that read it. There is no list any more once it is over.
#[derive(Clone)]
struct Programs(Arc<Mutex<Option<Vec<Child>>>>);

impl Programs {
    /// Start one, unless it is over.
    fn start(&self, command: &mut Command) -> io::Result<Option<(ChildStdout, ChildStderr)>> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(all) = all.as_mut() else {
            return Ok(None);
        };
        // Those that have ended since.
        all.retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_))));
        let mut child = command.spawn()?;
        let pipes = (child.stdout.take(), child.stderr.take());
        all.push(child);
        match pipes {
            (Some(out), Some(errors)) => Ok(Some((out, errors))),
            _ => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }

    fn is_over(&self) -> bool {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.is_none()
    }

    fn end(&self) {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        let mut all = all.unwrap_or_default();
        for child in &mut all {
            let _ = child.kill();
        }
        // That may take a moment if it waits for a disk.
        let wait = move || {
            for mut child in all {
                let _ = child.wait();
            }
        };
        let _ = thread::Builder::new()
            .name("journal-ends".into())
            .spawn(wait);
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.programs.end();
    }
}

impl Journal {
    pub(super) fn new(news: channel::Sender<News>) -> Journal {
        Journal {
            news,
            program: PROGRAM.into(),
            place: Vec::new(),
            reading: RefCell::new(None),
        }
    }

    /// What all of them are told.
    fn run(&self, lines: usize) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(&self.place)
            .arg("--no-pager")
            .arg(format!("--lines={lines}"))
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// Those that read what a unit has written.
    fn command(&self, unit: &UnitId, lines: usize) -> Command {
        let mut command = self.run(lines);
        let which = match unit.side {
            Side::System => "--unit",
            Side::Yours => "--user-unit",
        };
        command
            .arg("--output=export")
            .arg("--output-fields=MESSAGE,PRIORITY,SYSLOG_IDENTIFIER,_COMM,_PID")
            .arg(format!("{which}={}", unit.name));
        command
    }

    /// Its newest lines, and then what comes in.
    pub(super) fn read(&self, unit: &UnitId, round: u32) {
        let reading = Reading {
            round,
            unit: unit.clone(),
            programs: Programs(Arc::new(Mutex::new(Some(Vec::new())))),
        };
        let mut command = self.command(unit, NEWEST);
        // By itself the first would leave out what is from before the computer last started.
        command.args(["--follow", "--boot=all"]);
        // With such an output it does not say that you may not read it all. So one that shows
        // nothing is asked about that. Your own are always yours to read.
        let ask = (unit.side == Side::System).then(|| self.run(0));
        let (programs, side) = (reading.programs.clone(), unit.side);
        // The one before ends here.
        self.reading.replace(Some(reading));
        let (news, failed) = (self.news.clone(), self.news.clone());
        let started = thread::Builder::new()
            .name("journal".into())
            .spawn(move || {
                let tell = |page| news.send(News::Log(round, page)).is_ok();
                if let Err(barred) = follow(&mut command, ask, &programs, side, &tell)
                    && !programs.is_over()
                {
                    tell(Page::Barred(barred));
                }
            });
        if started.is_err() {
            let _ = failed.send(News::Log(round, Page::Barred(Barred::Broken)));
        }
    }

    pub(super) fn read_older(&self, before: &str) {
        let reading = self.reading.borrow();
        let Some(reading) = reading.as_ref() else {
            return;
        };
        let (round, programs) = (reading.round, reading.programs.clone());
        let mut command = self.command(&reading.unit, OLDER);
        command
            .arg("--reverse")
            .arg(format!("--after-cursor={before}"));
        let (news, before) = (self.news.clone(), before.to_owned());
        let failed = Page::Older {
            before: before.clone(),
            lines: Vec::new(),
            whole: true,
        };
        let sent = self.news.clone();
        let started = thread::Builder::new()
            .name("journal-older".into())
            .spawn(move || {
                let mut lines = older(&mut command, &programs).unwrap_or_else(|error| {
                    tracing::warn!("no older lines: {error}");
                    Vec::new()
                });
                let whole = lines.len() < OLDER;
                lines.reverse();
                let page = Page::Older {
                    before,
                    lines,
                    whole,
                };
                let _ = news.send(News::Log(round, page));
            });
        if started.is_err() {
            let _ = sent.send(News::Log(round, failed));
        }
    }

    pub(super) fn read_no_more(&self) {
        self.reading.replace(None);
    }
}

/// Why it could not be started.
fn why(error: &io::Error) -> Barred {
    tracing::warn!("could not run {PROGRAM}: {error}");
    match error.kind() {
        io::ErrorKind::NotFound => Barred::NoProgram,
        _ => Barred::Broken,
    }
}

/// Tell of what it says until it ends, which it only does if something is wrong or if we have
/// it end.
fn follow(
    command: &mut Command,
    ask: Option<Command>,
    programs: &Programs,
    side: Side,
    tell: &dyn Fn(Page) -> bool,
) -> Result<(), Barred> {
    let started = programs.start(command).map_err(|error| why(&error))?;
    let Some((out, errors)) = started else {
        return Ok(());
    };
    let (lines, inbox) = mpsc::sync_channel(2 * NEWEST);
    let broken = |_| Barred::Broken;
    let complaints = thread::Builder::new()
        .name("journal-errors".into())
        .spawn({
            let lines = lines.clone();
            move || may_not(errors, side, &lines)
        })
        .map_err(broken)?;
    if let Some(mut ask) = ask {
        let (lines, programs) = (lines.clone(), programs.clone());
        thread::Builder::new()
            .name("journal-may".into())
            .spawn(move || match programs.start(&mut ask) {
                // It says no more than that there are no entries, which fits in the pipe.
                Ok(Some((_out, errors))) => may_not(errors, side, &lines),
                Ok(None) => {}
                Err(error) => tracing::warn!("could not ask {PROGRAM}: {error}"),
            })
            .map_err(broken)?;
    }
    thread::Builder::new()
        .name("journal-lines".into())
        .spawn(move || {
            let zone = TimeZone::system();
            let mut out = BufReader::new(out);
            loop {
                let line = match entry(&mut out, &zone) {
                    Ok(Some(line)) => line,
                    Ok(None) => return,
                    Err(error) => return tracing::warn!("{PROGRAM} speaks oddly: {error}"),
                };
                if lines.send(Said::Line(line)).is_err() {
                    return;
                }
            }
        })
        .map_err(broken)?;

    let mut patience = QUIET;
    let (mut barred, mut heard) = (false, false);
    loop {
        let first = match inbox.recv_timeout(patience) {
            Ok(Said::Line(line)) => line,
            // Some of it you can see, such as what your own programs wrote.
            Ok(Said::MayNot) if heard => continue,
            Ok(Said::MayNot) => {
                barred = true;
                tell(Page::Barred(Barred::NotAllowed));
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {
                patience = Duration::MAX;
                if !barred && !tell(Page::New(Vec::new())) {
                    return Ok(());
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        patience = Duration::MAX;
        heard = true;
        let mut page = vec![first];
        let end = Instant::now() + GATHER;
        loop {
            match inbox.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(Said::Line(line)) => page.push(line),
                Ok(Said::MayNot) => {}
                Err(_) => break,
            }
        }
        if !tell(Page::New(page)) {
            return Ok(());
        }
    }
    let _ = complaints.join();
    Err(if barred {
        Barred::NotAllowed
    } else {
        Barred::Broken
    })
}

/// What comes of reading.
enum Said {
    Line(Line),
    /// That account does not see the logs of the system.
    MayNot,
}

/// Listen to what it complains about.
fn may_not(errors: impl Read, side: Side, tell: &SyncSender<Said>) {
    for line in BufReader::new(errors).lines().map_while(Result::ok) {
        tracing::info!("{PROGRAM}: {line}");
        // Your own are always yours to read.
        // Once it was refused a file it looks for who may read them, and that may fail as well:
        // without the group or the directory of the journal.
        let hints = [
            "not seeing messages from",
            "Failed to check if we are in the",
            "Failed to search journal ACL",
        ];
        let system = side == Side::System && hints.iter().any(|hint| line.contains(hint));
        if system || line.contains("insufficient permissions") {
            let _ = tell.send(Said::MayNot);
        }
    }
}

/// The newest first.
fn older(command: &mut Command, programs: &Programs) -> io::Result<Vec<Line>> {
    let Some((out, errors)) = programs.start(command.stderr(Stdio::piped()))? else {
        return Ok(Vec::new());
    };
    // It has little to say there, which fits in the pipe.
    let _errors = errors;
    let (mut out, zone) = (BufReader::new(out), TimeZone::system());
    let mut lines = Vec::new();
    while let Some(line) = entry(&mut out, &zone)? {
        lines.push(line);
    }
    Ok(lines)
}

/// What we want to know of an entry.
#[derive(Default)]
struct Entry {
    cursor: String,
    time: i64,
    boot: String,
    message: String,
    priority: Option<u8>,
    who: Option<String>,
    program: Option<String>,
    process: Option<String>,
}

impl Entry {
    fn line(self, zone: &TimeZone) -> Line {
        let at = Timestamp::from_microsecond(self.time).unwrap_or_default();
        let when = written(at.to_zoned_datetime(zone.clone()).datetime(), &self.boot);
        let level = match self.priority {
            Some(0..=3) => Level::Error,
            Some(4) => Level::Warning,
            _ if matches!(self.process.as_deref(), Some("1"))
                || self.who.as_deref() == Some("systemd") =>
            {
                Level::Systemd
            }
            _ => Level::Plain,
        };
        let who = self.who.or(self.program).unwrap_or_default();
        let who = match self.process {
            Some(process) if !who.is_empty() => format!("{who}[{process}]"),
            _ => who,
        };
        Line::new(when, level, &who, &self.message, self.cursor)
    }
}

/// The next one in systemd's export format, and none at the end. Each field is a line such as
/// `PRIORITY=6`, or its name alone, its length in eight bytes and then anything at all. An
/// empty line ends the entry.
fn entry(from: &mut impl BufRead, zone: &TimeZone) -> io::Result<Option<Line>> {
    let (mut entry, mut any) = (Entry::default(), false);
    let mut field = Vec::new();
    loop {
        field.clear();
        from.read_until(b'\n', &mut field)?;
        if field.pop() != Some(b'\n') {
            // Cut off in the middle, so that is not all of it.
            return Ok(None);
        }
        if field.is_empty() {
            if any {
                return Ok(Some(entry.line(zone)));
            }
            continue;
        }
        any = true;
        let (name, value) = match field.iter().position(|byte| *byte == b'=') {
            Some(at) => (&field[..at], field[at + 1..].to_vec()),
            None => (&field[..], counted(from)?),
        };
        let value = || String::from_utf8_lossy(&value[..value.len().min(LONGEST)]).into_owned();
        match name {
            b"__CURSOR" => entry.cursor = value(),
            b"__REALTIME_TIMESTAMP" => entry.time = value().parse().unwrap_or_default(),
            b"_BOOT_ID" => entry.boot = value(),
            b"MESSAGE" => entry.message = value(),
            b"PRIORITY" => entry.priority = value().parse().ok(),
            b"SYSLOG_IDENTIFIER" => entry.who = Some(value()),
            b"_COMM" => entry.program = Some(value()),
            b"_PID" => entry.process = Some(value()),
            _ => {}
        }
    }
}

/// A value with its length in front of it, and the end of the line after it.
fn counted(from: &mut impl BufRead) -> io::Result<Vec<u8>> {
    let mut length = [0; 8];
    from.read_exact(&mut length)?;
    let length = u64::from_le_bytes(length);
    let mut value = Vec::new();
    from.by_ref()
        .take(length.min(LONGEST as u64))
        .read_to_end(&mut value)?;
    let rest = length.saturating_sub(LONGEST as u64) + 1;
    io::copy(&mut from.by_ref().take(rest), &mut io::sink())?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::reexports::calloop::{EventLoop, channel::Event};
    use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

    const LONG: Duration = Duration::from_secs(20);

    fn utc(text: &[u8]) -> Vec<Line> {
        let mut from = text;
        let next = || entry(&mut from, &TimeZone::UTC).ok().flatten();
        std::iter::from_fn(next).collect()
    }

    fn line(time: &str, boot: &str, level: Level, who: &str, says: &str, place: &str) -> Line {
        let at: jiff::civil::DateTime = time.parse().unwrap();
        Line::new(written(at, boot), level, who, says, place.into())
    }

    #[test]
    fn it_reads_what_systemd_exports() {
        let mut text = b"__CURSOR=a\n__REALTIME_TIMESTAMP=1767225600000000\n_BOOT_ID=b\n\
            PRIORITY=6\nSYSLOG_IDENTIFIER=tea\n_PID=41\nMESSAGE=x=y\n\n\
            __CURSOR=c\n__REALTIME_TIMESTAMP=1767225601000000\n_BOOT_ID=b\nPRIORITY=3\n\
            _COMM=kettle\nMESSAGE\n"
            .to_vec();
        text.extend(9u64.to_le_bytes());
        text.extend(b"two\n\nli\xff=\n\n__CURSOR=cut off\nMESSA");
        let first = "2026-01-01T00:00:00";
        let expected = [
            line(first, "b", Level::Plain, "tea[41]", "x=y", "a"),
            line(
                "2026-01-01T00:00:01",
                "b",
                Level::Error,
                "kettle",
                "two\n\nli\u{fffd}=",
                "c",
            ),
        ];
        assert_eq!(utc(&text), expected);
        assert!(utc(b"").is_empty() && utc(b"\n\n").is_empty());
    }

    #[test]
    fn endless_messages_are_cut_off() {
        let mut text = b"__CURSOR=a\nMESSAGE\n".to_vec();
        let long = 3 * LONGEST;
        text.extend((long as u64).to_le_bytes());
        text.extend(vec![b'x'; long]);
        text.extend(b"\n\n__CURSOR=b\nMESSAGE=after\n\n");
        let lines = utc(&text);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].place, "b");
        // It said that it is longer than it is.
        text.truncate(1000);
        assert!(utc(&text).is_empty());
    }

    #[test]
    fn it_hears_that_you_may_not() {
        let hint = "Hint: You are currently not seeing messages from other users and the system.\n\
            \x20     Users in groups 'adm', 'systemd-journal', 'wheel' can see all messages.\n";
        let alone = "Failed to check if we are in the 'systemd-journal' group: No such process\n";
        let lost = "Failed to search journal ACL: No such file or directory\n";
        let none = "No journal files were opened due to insufficient permissions.\n";
        for (text, side, expected) in [
            (hint, Side::System, true),
            (hint, Side::Yours, false),
            (alone, Side::System, true),
            (lost, Side::System, true),
            (lost, Side::Yours, false),
            (none, Side::System, true),
            (none, Side::Yours, true),
            ("Something else\n", Side::System, false),
        ] {
            let (tell, told) = mpsc::sync_channel(9);
            may_not(text.as_bytes(), side, &tell);
            assert_eq!(told.try_recv().is_ok(), expected, "{text} {side:?}");
        }
    }

    /// The program that makes a journal from what was exported, which is part of systemd.
    fn maker() -> Option<PathBuf> {
        let path = std::env::var_os("PATH")?;
        let mut all = std::env::split_paths(&path).map(|dir| dir.join(PROGRAM));
        let real = fs::canonicalize(all.find(|file| file.exists())?).ok()?;
        let maker = real
            .parent()?
            .parent()?
            .join("lib/systemd/systemd-journal-remote");
        maker.exists().then_some(maker)
    }

    /// A journal of our own, a file in a directory for the test.
    struct Fake {
        dir: tempfile::TempDir,
        maker: PathBuf,
        written: usize,
        boot: u32,
    }

    impl Fake {
        fn new() -> Option<Fake> {
            let maker = maker();
            let must = std::env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_some();
            assert!(maker.is_some() || !must, "no systemd-journal-remote");
            Some(Fake {
                dir: tempfile::tempdir().unwrap(),
                maker: maker?,
                written: 0,
                boot: 1,
            })
        }

        fn file(&self) -> PathBuf {
            self.dir.path().join("a.journal")
        }

        fn write(&mut self, field: &str, unit: &str, says: impl IntoIterator<Item = String>) {
            let mut text = String::new();
            for says in says {
                let time = 1_767_225_600_000_000 + self.written as u64 * 1_000_000;
                text += &format!(
                    "__REALTIME_TIMESTAMP={time}\n__MONOTONIC_TIMESTAMP={time}\n\
                     _BOOT_ID={:032x}\n{field}={unit}\n_UID={}\nPRIORITY=6\n\
                     SYSLOG_IDENTIFIER=tea\nMESSAGE={says}\n\n",
                    self.boot,
                    rustix::process::getuid().as_raw(),
                );
                self.written += 1;
            }
            let export = self.dir.path().join("export");
            fs::write(&export, text).unwrap();
            let done = Command::new(&self.maker)
                .arg(format!("--output={}", self.file().display()))
                .arg(&export)
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
        }
    }

    /// Somebody to hear of it.
    struct Listener {
        events: EventLoop<'static, Vec<News>>,
        heard: Vec<News>,
    }

    impl Listener {
        fn new() -> (Listener, channel::Sender<News>) {
            let (news, inbox) = channel::channel();
            let events: EventLoop<'static, Vec<News>> = EventLoop::try_new().unwrap();
            let hear = |event, _: &mut (), heard: &mut Vec<News>| {
                if let Event::Msg(news) = event {
                    heard.push(news);
                }
            };
            events.handle().insert_source(inbox, hear).unwrap();
            let heard = Vec::new();
            (Listener { events, heard }, news)
        }

        fn next(&mut self) -> (u32, Page) {
            let end = Instant::now() + LONG;
            while self.heard.is_empty() {
                assert!(Instant::now() < end, "nothing was read");
                let soon = Some(Duration::from_millis(50));
                self.events.dispatch(soon, &mut self.heard).unwrap();
            }
            match self.heard.remove(0) {
                News::Log(round, page) => (round, page),
                other => panic!("{other:?}"),
            }
        }

        /// So many lines that have come in.
        fn lines(&mut self, count: usize) -> Vec<Line> {
            let mut all = Vec::new();
            while all.len() < count {
                match self.next() {
                    (_, Page::New(lines)) => all.extend(lines),
                    other => panic!("{other:?}"),
                }
            }
            assert_eq!(all.len(), count);
            all
        }
    }

    fn says(lines: &[Line], what: &str) -> bool {
        lines.iter().any(|line| format!("{line:?}").contains(what))
    }

    /// What it wrote before the computer last started is there, even if there is nothing since.
    #[test]
    fn it_finds_what_is_from_before_the_computer_started() {
        let Some(mut fake) = Fake::new() else {
            return;
        };
        fake.write("_SYSTEMD_UNIT", "tea.service", ["an old one".into()]);
        fake.boot += 1;
        fake.write("_SYSTEMD_UNIT", "cup.service", ["a cup".into()]);
        let (mut listener, news) = Listener::new();
        let mut journal = Journal::new(news);
        journal.place = vec![format!("--file={}", fake.file().display()).into()];
        let id = UnitId {
            side: Side::System,
            name: "tea.service".into(),
        };
        journal.read(&id, 1);
        assert!(says(&listener.lines(1), "an old one"));
    }

    /// As somebody who is in no group, and with a part of the journal that they cannot open.
    #[test]
    fn it_says_if_you_may_not_read_all_of_it() {
        let nobody = Command::new("unshare").args(["-U", "true"]).output();
        if !nobody.is_ok_and(|done| done.status.success()) {
            return;
        }
        let Some(mut fake) = Fake::new() else {
            return;
        };
        fake.write("_SYSTEMD_UNIT", "cup.service", ["a cup".into()]);
        let shut = fake.dir.path().join("shut.journal");
        fs::copy(fake.file(), &shut).unwrap();
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();

        let (mut listener, news) = Listener::new();
        let mut journal = Journal::new(news);
        journal.program = "unshare".into();
        let place = format!("--directory={}", fake.dir.path().display());
        journal.place = ["-U", PROGRAM, &place].map(OsString::from).into();
        let mut first = |side, name: &str| {
            let name = name.into();
            journal.read(&UnitId { side, name }, 1);
            listener.next().1
        };
        let barred = Page::Barred(Barred::NotAllowed);
        assert_eq!(first(Side::System, "tea.service"), barred);
        // Yours are in a file of your own.
        assert_eq!(first(Side::Yours, "tea.service"), Page::New(Vec::new()));
    }

    /// The real program, with a journal of our own.
    #[test]
    fn it_follows_a_unit_and_finds_its_older_lines() {
        let Some(mut fake) = Fake::new() else {
            return;
        };
        let cups = || (0..3).map(|i| format!("a cup {i}."));
        fake.write("_SYSTEMD_UNIT", "cup.service", cups());
        let all = NEWEST + OLDER + 20;
        let lines = (0..all).map(|i| format!("line {i}."));
        fake.write("_SYSTEMD_UNIT", "tea.service", lines);
        fake.write("_SYSTEMD_USER_UNIT", "tea.service", ["mine".into()]);

        let (mut listener, news) = Listener::new();
        let mut journal = Journal::new(news);
        journal.place = vec![format!("--file={}", fake.file().display()).into()];
        let id = |side| UnitId {
            side,
            name: "tea.service".into(),
        };
        journal.read(&id(Side::System), 7);
        let newest = listener.lines(NEWEST);
        assert!(says(&newest, &format!("tea: line {}.", OLDER + 20)));
        assert!(says(&newest, &format!("line {}.", all - 1)));
        assert!(!says(&newest, "cup") && !says(&newest, "mine"));

        // Once there is something new it says so by itself.
        let later = ["something new".to_owned()];
        fake.write("_SYSTEMD_UNIT", "tea.service", later);
        assert!(says(&listener.lines(1), "something new"));

        let mut first = newest[0].place.clone();
        for (count, whole, oldest) in [(OLDER, false, 20), (20, true, 0)] {
            journal.read_older(&first);
            let (round, page) = listener.next();
            let Page::Older {
                before,
                lines,
                whole: all,
            } = page
            else {
                panic!("{page:?}");
            };
            assert_eq!((round, lines.len(), all), (7, count, whole));
            assert_eq!(before, first);
            assert!(says(&lines[..1], &format!("line {oldest}.")));
            first = lines[0].place.clone();
        }

        // Yours has the same name, and is another.
        journal.read(&id(Side::Yours), 8);
        let (round, page) = listener.next();
        assert_eq!(round, 8);
        assert!(matches!(&page, Page::New(lines) if lines.len() == 1 && says(lines, "mine")));
        let programs = journal.reading.borrow().as_ref().unwrap().programs.clone();
        journal.read_no_more();
        assert!(programs.is_over());
    }

    #[test]
    fn it_says_if_it_cannot_read_it() {
        if maker().is_none() {
            return;
        }
        let (mut listener, news) = Listener::new();
        let mut journal = Journal::new(news);
        let id = UnitId {
            side: Side::System,
            name: "tea.service".into(),
        };
        journal.place = vec!["--file=/nowhere/at/all.journal".into()];
        journal.read(&id, 1);
        let (_, page) = listener.next();
        assert_eq!(page, Page::Barred(Barred::Broken));
        // With nothing of this one in it, it says so after a while.
        let Some(mut fake) = Fake::new() else {
            return;
        };
        fake.write("_SYSTEMD_UNIT", "cup.service", ["a cup".into()]);
        journal.place = vec![format!("--file={}", fake.file().display()).into()];
        journal.read(&id, 2);
        assert_eq!(listener.next(), (2, Page::New(Vec::new())));
    }
}
