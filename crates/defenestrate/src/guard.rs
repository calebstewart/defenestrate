//! What is typed at the front door or to the alarm clock, and who says whether it
//! is the password.
//!
//! Nothing here can tell. The world has a [`Guard`], and until somebody gives that a
//! [`Checker`] the lock pretends: it counts what is typed, never keeps it, and opens
//! for anything. The only one that means it is `backend/tty/pam.rs`, which cannot be
//! made without a session of our own.

use crate::{app::App, lock::Stage, ticks};
use anyhow::{Result, anyhow};
use rustix::mm::{Advice, MapFlags, ProtFlags, madvise, mlock, mmap_anonymous, munmap};
use smithay::{
    input::keyboard::{Keysym, xkb},
    reexports::calloop::{
        LoopHandle,
        channel::{self, Event},
    },
};
use std::{
    env,
    ffi::{OsStr, OsString},
    io,
    os::fd::AsFd,
    ptr::{NonNull, null_mut, write_volatile},
    slice,
    sync::atomic::{Ordering, compiler_fence},
    time::{Duration, Instant},
};
use xkb::compose;

/// How many bytes PAM takes, but for the zero at the end.
const LONGEST: usize = 511;
/// Room for that. The system rounds it up to whole pages.
const PAGE: usize = 4096;
/// How much of what PAM says there is room for.
const WORDS: usize = 100;

/// A password, or the beginnings of one. It has memory of its own, which is not
/// swapped out nor in a core dump, and is wiped before it is given back.
///
/// It is neither `Debug` nor `Clone`, and should stay so.
pub struct Secret {
    page: NonNull<u8>,
    len: usize,
    chars: usize,
    /// How many more characters there were than there is room for.
    spilled: usize,
}

// SAFETY: nothing else has the page.
unsafe impl Send for Secret {}
// SAFETY: whoever only has it to look at cannot change it.
unsafe impl Sync for Secret {}

impl Secret {
    pub fn new() -> io::Result<Secret> {
        // SAFETY: it is new memory, wherever the system likes.
        let page = unsafe {
            mmap_anonymous(
                null_mut(),
                PAGE,
                ProtFlags::READ | ProtFlags::WRITE,
                MapFlags::PRIVATE,
            )?
        };
        // SAFETY: it is the page from above. Neither changes what is in it.
        let hidden =
            unsafe { madvise(page, PAGE, Advice::LinuxDontDump).and_then(|()| mlock(page, PAGE)) };
        if let Err(error) = hidden {
            // Better than no lock at all.
            tracing::warn!("a password may be swapped out: {error}");
        }
        Ok(Secret {
            page: NonNull::new(page.cast()).ok_or(io::ErrorKind::OutOfMemory)?,
            len: 0,
            chars: 0,
            spilled: 0,
        })
    }

    /// What there is to read, until the end. An error if it is too long.
    pub fn read(from: impl AsFd) -> io::Result<Secret> {
        let mut secret = Secret::new()?;
        loop {
            // SAFETY: the page is that long, and nobody else has it.
            let rest = unsafe {
                let start = secret.page.as_ptr().add(secret.len);
                slice::from_raw_parts_mut(start, LONGEST + 1 - secret.len)
            };
            match rustix::io::read(&from, rest) {
                Ok(0) => return Ok(secret),
                Ok(count) => secret.len += count,
                Err(rustix::io::Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
            if secret.len > LONGEST {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
        }
    }

    /// One of so many bytes, which `fill` writes and then says how many of them count.
    /// For keys and what else must not be seen, rather than for what is typed: it has no
    /// characters. Nothing if it does not fit, or `fill` says no.
    pub fn filled(
        len: usize,
        fill: impl FnOnce(&mut [u8]) -> Option<usize>,
    ) -> io::Result<Option<Secret>> {
        if len > PAGE {
            return Ok(None);
        }
        let mut secret = Secret::new()?;
        // SAFETY: the page is longer than that, and nobody else has it.
        let room = unsafe { slice::from_raw_parts_mut(secret.page.as_ptr(), len) };
        Ok(match fill(room) {
            Some(used) if used <= len => {
                secret.len = used;
                Some(secret)
            }
            _ => None,
        })
    }

    /// Whether both are the same, in a time that tells nothing of where they differ.
    pub fn same(&self, other: &Secret) -> bool {
        match (self.bytes(), other.bytes()) {
            (Some(one), Some(other)) if one.len() == other.len() => {
                let differ = one.iter().zip(other).fold(0u8, |all, (a, b)| all | (a ^ b));
                std::hint::black_box(differ) == 0
            }
            _ => false,
        }
    }

    fn push(&mut self, c: char) {
        let long = c.len_utf8();
        if self.spilled > 0 || self.len + long > LONGEST {
            self.spilled += 1;
            return;
        }
        // SAFETY: that fits, as was just checked.
        let room = unsafe { slice::from_raw_parts_mut(self.page.as_ptr().add(self.len), long) };
        c.encode_utf8(room);
        self.len += long;
        self.chars += 1;
    }

    /// Take back the last character.
    fn pop(&mut self) {
        if self.spilled > 0 {
            self.spilled -= 1;
            return;
        }
        // Up to the byte that does not continue another.
        while self.len > 0 {
            self.len -= 1;
            // SAFETY: that is one of the bytes there are.
            let byte = unsafe {
                let last = self.page.as_ptr().add(self.len);
                let byte = last.read();
                write_volatile(last, 0);
                byte
            };
            if byte & 0b1100_0000 != 0b1000_0000 {
                self.chars -= 1;
                break;
            }
        }
    }

    fn count(&self) -> usize {
        self.chars + self.spilled
    }

    /// Nothing if it was too long: part of it is not what was typed.
    pub fn bytes(&self) -> Option<&[u8]> {
        // SAFETY: that much has been written.
        let bytes = unsafe { slice::from_raw_parts(self.page.as_ptr(), self.len) };
        (self.spilled == 0).then_some(bytes)
    }

    fn wipe(&mut self) {
        for i in 0..PAGE {
            // SAFETY: the page is that long. Volatile, or it could be left out.
            unsafe { write_volatile(self.page.as_ptr().add(i), 0) };
        }
        compiler_fence(Ordering::SeqCst);
        (self.len, self.chars, self.spilled) = (0, 0, 0);
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.wipe();
        // SAFETY: nobody has it any more.
        let _ = unsafe { munmap(self.page.as_ptr().cast(), PAGE) };
    }
}

/// What became of a password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Right,
    /// It is not it, and what PAM has to say besides, if anything.
    Wrong(String),
    /// Nobody could tell.
    Broken,
}

/// The answer to the try with this number.
pub type Answer = (u64, Verdict);

/// Somebody who knows the password.
pub trait Checker {
    /// Whether it could tell at all.
    fn ready(&self) -> bool;
    /// This does not wait: what comes of it arrives as an [`Answer`]. False if none
    /// will.
    fn check(&self, number: u64, secret: Secret) -> bool;
}

/// Whether there is a password to lock with.
#[derive(Default)]
pub struct Guard {
    checker: Option<Box<dyn Checker>>,
    /// A shell is left behind if the session ends by mistake.
    pub shell: bool,
    /// How keys make up one character.
    table: Option<compose::Table>,
    tries: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Kind {
    #[default]
    Pretend,
    /// It would be real, if PAM had been told of us.
    NotSetUp,
    Real {
        shell: bool,
    },
}

#[derive(Default)]
enum Typed {
    #[default]
    Nothing,
    /// All that is kept of it if the lock pretends.
    Counted(usize),
    Kept(Secret),
}

/// What you type where a password belongs, one key after another.
#[derive(Default)]
pub struct Entry {
    /// Keep it, rather than only count.
    keeps: bool,
    typed: Typed,
    compose: Option<compose::State>,
    /// When something was last typed.
    touched: Option<Instant>,
}

/// The lock on the door, and on the alarm clock. What kind it is stays the same from
/// when it was locked until you are back in.
#[derive(Default)]
pub struct Lock {
    kind: Kind,
    entry: Entry,
    /// The number of the try that is under way.
    trying: Option<u64>,
    verdict: Option<Verdict>,
    /// What there is to say of the last try, until you type.
    said: Option<String>,
    /// What the keyboard types, if you have a choice.
    pub layout: Option<String>,
}

pub fn locale() -> OsString {
    let set = |name| env::var_os(name).filter(|value| !value.is_empty());
    let named = ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().find_map(set);
    named.unwrap_or_else(|| "C".into())
}

fn compose_table(locale: &OsStr) -> Option<compose::Table> {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let table = compose::Table::new_from_locale(&context, locale, compose::COMPILE_NO_FLAGS);
    if table.is_err() {
        tracing::warn!("dead keys type nothing: no compose table for {locale:?}");
    }
    table.ok()
}

impl Guard {
    /// A lock as it is from now on.
    pub fn lock(&self) -> Lock {
        let kind = match &self.checker {
            None => Kind::Pretend,
            Some(checker) if checker.ready() => Kind::Real { shell: self.shell },
            Some(_) => Kind::NotSetUp,
        };
        Lock {
            kind,
            entry: self.entry(matches!(kind, Kind::Real { .. })),
            ..Lock::default()
        }
    }

    /// Somewhere to type a password, that `keeps` it or only counts.
    pub fn entry(&self, keeps: bool) -> Entry {
        let table = self.table.as_ref();
        Entry {
            keeps,
            compose: table.map(|table| compose::State::new(table, compose::STATE_NO_FLAGS)),
            ..Entry::default()
        }
    }

    /// Have it tried what was typed, and wipe that.
    pub fn check(&mut self, lock: &mut Lock) {
        self.tries += 1;
        lock.said = None;
        lock.verdict = None;
        lock.trying = Some(self.tries);
        let Some(secret) = lock.entry.take() else {
            lock.verdict = Some(Verdict::Broken);
            return;
        };
        if secret.bytes().is_none() {
            lock.verdict = Some(Verdict::Wrong(String::new()));
            return;
        }
        let checker = self.checker.as_ref();
        if !checker.is_some_and(|checker| checker.check(self.tries, secret)) {
            lock.verdict = Some(Verdict::Broken);
        }
    }
}

impl Entry {
    /// How many characters there are.
    pub fn count(&self) -> usize {
        match &self.typed {
            Typed::Nothing => 0,
            Typed::Counted(count) => *count,
            Typed::Kept(secret) => secret.count(),
        }
    }

    /// All of it, if it was kept. Nothing is left in here.
    pub fn take(&mut self) -> Option<Secret> {
        self.reset();
        match std::mem::take(&mut self.typed) {
            Typed::Kept(secret) => Some(secret),
            Typed::Nothing | Typed::Counted(_) => None,
        }
    }

    /// The same, and it stays in here too, in case it was wrong and is to be put right.
    /// Nothing if it was too long.
    pub fn copy(&self) -> Option<Secret> {
        let Typed::Kept(secret) = &self.typed else {
            return None;
        };
        let bytes = secret.bytes()?;
        let fill = |room: &mut [u8]| {
            room.copy_from_slice(bytes);
            Some(bytes.len())
        };
        let copy = Secret::filled(bytes.len(), fill);
        copy.inspect_err(|error| tracing::error!("no memory for a password: {error}"))
            .ok()?
    }

    /// One character after another, for somebody who wants to read what they typed. It is
    /// not to be put together again.
    pub fn letters(&self) -> Option<impl Iterator<Item = char> + '_> {
        let Typed::Kept(secret) = &self.typed else {
            return None;
        };
        Some(str::from_utf8(secret.bytes()?).ok()?.chars())
    }

    /// What was typed, where that may be seen.
    pub fn legible(&self) -> String {
        match &self.typed {
            Typed::Kept(secret) => {
                String::from_utf8_lossy(secret.bytes().unwrap_or_default()).into_owned()
            }
            Typed::Nothing | Typed::Counted(_) => String::new(),
        }
    }

    /// Whether keys so far are only part of a character.
    fn composing(&self) -> bool {
        let state = self.compose.as_ref();
        state.is_some_and(|state| state.status() == compose::Status::Composing)
    }

    /// Add what this key types. True if it typed anything.
    pub fn types(&mut self, key: Option<Keysym>) -> bool {
        let Some(key) = key else { return false };
        self.touched = Some(ticks::now());
        if let Some(state) = &mut self.compose {
            if state.feed(key) == compose::FeedResult::Ignored {
                // Shift, on its way to the next.
                return false;
            }
            match state.status() {
                compose::Status::Composing | compose::Status::Cancelled => return false,
                compose::Status::Composed => {
                    let text = state.utf8().unwrap_or_default();
                    let before = self.count();
                    for c in text.chars() {
                        self.push(c);
                    }
                    return self.count() > before;
                }
                compose::Status::Nothing => {}
            }
        }
        key.key_char().is_some_and(|c| self.push(c))
    }

    fn push(&mut self, c: char) -> bool {
        if c.is_control() {
            return false;
        }
        if !self.keeps {
            self.typed = Typed::Counted(self.count() + 1);
            return true;
        }
        if !matches!(self.typed, Typed::Kept(_)) {
            match Secret::new() {
                Ok(secret) => self.typed = Typed::Kept(secret),
                Err(error) => {
                    tracing::error!("no memory for a password: {error}");
                    return false;
                }
            }
        }
        if let Typed::Kept(secret) = &mut self.typed {
            secret.push(c);
        }
        true
    }

    /// Take back the last character, or the part of one there is.
    pub fn pop(&mut self) {
        if self.composing() {
            return self.reset();
        }
        match &mut self.typed {
            Typed::Nothing => {}
            Typed::Counted(count) => *count = count.saturating_sub(1),
            Typed::Kept(secret) => secret.pop(),
        }
    }

    /// Whether there is anything to wipe.
    pub fn begun(&self) -> bool {
        self.count() > 0 || self.composing()
    }

    /// Whether something was typed, and then nothing for this long.
    pub fn abandoned(&self, after: Duration) -> bool {
        self.begun()
            && self
                .touched
                .is_some_and(|touched| ticks::since(touched) >= after)
    }

    /// Wipe what was typed.
    pub fn forget(&mut self) {
        self.typed = Typed::Nothing;
        self.reset();
    }

    fn reset(&mut self) {
        if let Some(state) = &mut self.compose {
            state.reset();
        }
    }
}

impl Lock {
    pub fn real(&self) -> bool {
        matches!(self.kind, Kind::Real { .. })
    }

    /// How many characters there are.
    pub fn count(&self) -> usize {
        self.entry.count()
    }

    /// Add what this key types. True if it typed anything.
    pub fn types(&mut self, key: Option<Keysym>) -> bool {
        let typed = self.entry.types(key);
        if typed {
            self.said = None;
        }
        typed
    }

    /// Take back the last character, or the part of one there is.
    pub fn pop(&mut self) {
        self.entry.pop();
    }

    /// Whether something was typed, and then nothing for this long.
    pub fn abandoned(&self, after: Duration) -> bool {
        self.entry.abandoned(after)
    }

    /// Wipe what was typed.
    pub fn forget(&mut self) {
        self.entry.forget();
    }

    /// The same, and whatever is still to be said of an earlier try counts no more.
    pub fn shut(&mut self) {
        self.forget();
        (self.trying, self.verdict, self.said) = (None, None, None);
    }

    /// What became of the last try, once. What there is to say of it stays.
    pub fn verdict(&mut self) -> Option<Verdict> {
        let verdict = self.verdict.take()?;
        self.trying = None;
        self.said = match &verdict {
            Verdict::Right => None,
            Verdict::Wrong(said) => Some(said.clone()).filter(|said| !said.is_empty()),
            Verdict::Broken => {
                Some("It could not be checked. Ctrl+Alt+F3 is another terminal".into())
            }
        };
        Some(verdict)
    }

    fn answer(&mut self, (number, verdict): Answer) {
        if self.trying == Some(number) {
            self.verdict = Some(verdict);
        }
    }

    /// What to say of a try that did not open it.
    pub fn refusal(&self) -> String {
        self.said.clone().unwrap_or("That is not it".into())
    }
}

/// What PAM says, in one line that fits.
pub fn plain(said: &str) -> String {
    let words: Vec<_> = said
        .split(|c: char| c.is_whitespace() || c.is_control())
        .collect();
    let words = words.into_iter().filter(|word| !word.is_empty());
    let line = words.collect::<Vec<_>>().join(" ");
    line.chars().take(WORDS).collect()
}

impl App {
    /// From now on the lock means it.
    pub fn arm(
        &mut self,
        events: &LoopHandle<'static, App>,
        shell: bool,
        checker: impl FnOnce(channel::Sender<Answer>) -> Result<Box<dyn Checker>>,
    ) -> Result<()> {
        let (answers, inbox) = channel::channel();
        events
            .insert_source(inbox, |event, _, app| {
                if let Event::Msg(answer) = event {
                    app.porch.lock.answer(answer);
                    app.stale = true;
                }
            })
            .map_err(|e| anyhow!("event loop: {}", e.error))?;
        self.guard = Guard {
            checker: Some(checker(answers)?),
            shell,
            table: compose_table(&locale()),
            tries: 0,
        };
        Ok(())
    }

    /// Whether only the password gets anybody in, or whatever the lock takes for one.
    pub fn shut_out(&self) -> bool {
        match &self.porch.stage {
            Some(Stage::Locked { .. } | Stage::Rattling { .. } | Stage::Checking { .. }) => true,
            Some(Stage::Asleep(slumber)) => !slumber.rung(),
            _ => false,
        }
    }

    /// The same, if the lock is real. Then nobody may get at your computer.
    pub fn locked(&self) -> bool {
        self.shut_out() && self.porch.lock.real()
    }

    /// What the keyboard types, if there is more than one layout.
    pub fn layout(&mut self) -> Option<String> {
        let keyboard = self.keyboard.clone();
        keyboard.with_xkb_state(self, |state| {
            let xkb = state.xkb().lock().ok()?;
            let several = xkb.layouts().count() > 1;
            several.then(|| xkb.layout_name(xkb.active_layout()).to_owned())
        })
    }

    /// What to say while it waits for a password. The key opens it, and the clock
    /// rings.
    pub fn password_prompt(&self, opens: &str) -> String {
        let lock = &self.porch.lock;
        if let Some(said) = &lock.said {
            return said.clone();
        }
        let mut words = match lock.kind {
            Kind::Pretend => {
                return format!("Type a password. Only pretending: anything {opens} it");
            }
            Kind::NotSetUp => {
                return format!("Only pretending, as PAM is not set up: anything {opens} it");
            }
            Kind::Real { shell: false } => "Type your password".to_owned(),
            Kind::Real { shell: true } => {
                "Type your password. If this crashes, your terminal is open".to_owned()
            }
        };
        if self.keyboard.modifier_state().caps_lock {
            words += ". Caps Lock is on";
        }
        if let Some(layout) = &lock.layout {
            words = format!("{words}. Keyboard: {layout}");
        }
        words
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Secret {
        let mut secret = Secret::new().unwrap();
        text.chars().for_each(|c| secret.push(c));
        secret
    }

    #[test]
    fn a_secret_goes_by_characters() {
        let mut secret = typed("aé€𝄞");
        assert_eq!(secret.count(), 4);
        for left in ["aé€", "aé", "a", "", ""] {
            secret.pop();
            assert_eq!(secret.bytes(), Some(left.as_bytes()));
            assert_eq!(secret.count(), left.chars().count());
        }
    }

    #[test]
    fn one_that_is_too_long_is_not_cut_short() {
        let mut secret = typed(&"x".repeat(LONGEST));
        assert_eq!(secret.bytes().map(<[u8]>::len), Some(LONGEST));
        secret.push('é');
        secret.push('x');
        assert_eq!(secret.bytes(), None);
        secret.pop();
        assert_eq!(secret.bytes(), None);
        secret.pop();
        assert_eq!(secret.bytes().map(<[u8]>::len), Some(LONGEST));
    }

    #[test]
    fn nothing_is_left_of_it() {
        let mut secret = typed("hunter2é");
        let all =
            |secret: &Secret| unsafe { slice::from_raw_parts(secret.page.as_ptr(), PAGE).to_vec() };
        secret.pop();
        assert_eq!(&all(&secret)[..9], b"hunter2\0\0");
        secret.wipe();
        assert!(all(&secret).iter().all(|byte| *byte == 0));
    }

    /// The kernel lists that per mapping, as `dd` and `lo`.
    #[test]
    fn it_is_not_in_a_core_dump() {
        let secret = Secret::new().unwrap();
        let maps = std::fs::read_to_string("/proc/self/smaps").unwrap();
        let at = secret.page.as_ptr() as usize;
        let mut inside = false;
        let flags = maps.lines().find(|line| {
            let range = line
                .split(' ')
                .next()
                .and_then(|range| range.split_once('-'));
            let ends = range.and_then(|(from, to)| {
                let end = |text| usize::from_str_radix(text, 16).ok();
                Some(end(from)?..end(to)?)
            });
            if let Some(range) = ends {
                inside = range.contains(&at);
            }
            inside && line.starts_with("VmFlags:")
        });
        assert!(flags.unwrap().split(' ').any(|flag| flag == "dd"));
    }

    #[test]
    fn it_comes_through_a_pipe() {
        let send = |text: &str| {
            let (theirs, ours) = rustix::pipe::pipe().unwrap();
            rustix::io::write(&ours, text.as_bytes()).unwrap();
            drop(ours);
            Secret::read(theirs)
        };
        assert_eq!(send("né").unwrap().bytes(), Some("né".as_bytes()));
        assert_eq!(send("").unwrap().bytes(), Some(&b""[..]));
        assert!(send(&"x".repeat(LONGEST)).is_ok());
        assert!(send(&"x".repeat(LONGEST + 1)).is_err());
    }

    fn real(table: &str) -> Lock {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let table = compose::Table::new_from_buffer(
            &context,
            table,
            "C",
            compose::FORMAT_TEXT_V1,
            compose::COMPILE_NO_FLAGS,
        );
        Lock {
            kind: Kind::Real { shell: false },
            entry: Entry {
                keeps: true,
                compose: Some(compose::State::new(
                    &table.unwrap(),
                    compose::STATE_NO_FLAGS,
                )),
                ..Entry::default()
            },
            ..Lock::default()
        }
    }

    fn bytes(lock: &Lock) -> &[u8] {
        match &lock.entry.typed {
            Typed::Kept(secret) => secret.bytes().unwrap(),
            _ => b"",
        }
    }

    #[test]
    fn a_password_half_typed_is_not_kept_for_long() {
        let mut lock = real("<dead_acute> <e> : \"é\" eacute\n");
        let soon = Duration::from_secs(60);
        assert!(!lock.abandoned(Duration::ZERO), "there is nothing yet");
        for key in [Keysym::dead_acute, Keysym::e] {
            lock.types(Some(key));
            assert!(lock.abandoned(Duration::ZERO));
            assert!(!lock.abandoned(soon));
        }
        lock.forget();
        assert!(!lock.abandoned(Duration::ZERO));
    }

    #[test]
    fn dead_keys_make_one_character() {
        let mut lock = real("<dead_acute> <e> : \"é\" eacute\n");
        let mut type_all = |keys: &[Keysym]| {
            keys.iter()
                .map(|key| lock.types(Some(*key)))
                .collect::<Vec<_>>()
        };
        let wanted = [true, false, false, true, true];
        let keys = [
            Keysym::n,
            Keysym::dead_acute,
            // Only a shift, which changes nothing.
            Keysym::Shift_L,
            Keysym::e,
            Keysym::e,
        ];
        assert_eq!(type_all(&keys), wanted);
        assert_eq!(bytes(&lock), "née".as_bytes());
        assert_eq!(lock.count(), 3);
        // One that leads nowhere types nothing.
        assert!(!lock.types(Some(Keysym::dead_acute)));
        assert!(lock.entry.composing());
        assert!(!lock.types(Some(Keysym::x)));
        assert!(!lock.entry.composing());
        lock.types(Some(Keysym::dead_acute));
        lock.pop();
        assert_eq!(lock.count(), 3);
        assert!(!lock.types(Some(Keysym::Return)));
        assert!(!lock.types(None));
        assert_eq!(lock.count(), 3);
        lock.forget();
        assert_eq!(lock.count(), 0);
    }

    #[test]
    fn a_lock_that_pretends_keeps_nothing() {
        let mut lock = Lock::default();
        assert!(lock.types(Some(Keysym::a)));
        assert!(matches!(lock.entry.typed, Typed::Counted(1)));
    }

    #[test]
    fn late_answers_do_not_count() {
        let mut lock = real("");
        lock.trying = Some(2);
        lock.answer((1, Verdict::Right));
        assert_eq!(lock.verdict(), None);
        lock.shut();
        lock.answer((2, Verdict::Right));
        assert_eq!(lock.verdict(), None);
        lock.trying = Some(3);
        lock.answer((3, Verdict::Right));
        assert_eq!(lock.verdict(), Some(Verdict::Right));
    }

    #[test]
    fn what_pam_says_is_one_line() {
        assert_eq!(
            plain(" Locked.\n(10\tminutes left)\0\n"),
            "Locked. (10 minutes left)"
        );
        assert_eq!(plain(&"é".repeat(300)).chars().count(), WORDS);
    }
}
