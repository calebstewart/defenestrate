//! Your password, in a world with the real PAM behind its lock. That has a directory of
//! its own, and not that of the computer.

use super::*;
use crate::{
    backend::{
        headless::key_for,
        tty::pam::pretend::{SCRAMBLE, Service},
    },
    clerk::{News, Office, Request, Turn},
    guard::Secret,
    lock,
    render::clerk::Stamp,
};
use smithay::reexports::calloop::channel::Sender;
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
};

const SHIFT: u32 = 42;
const ENTER: u32 = 28;
/// How much of a password is too much to find.
const PART: usize = 6;
const LONG_ENOUGH: usize = 14;

/// One that nobody knew before, and that is nowhere in our memory as it is: each byte is
/// mixed with `SCRAMBLE`.
fn invent() -> Vec<u8> {
    let mut random = [0; LONG_ENOUGH];
    File::open("/dev/urandom")
        .unwrap()
        .read_exact(&mut random)
        .unwrap();
    let letters = (b'a'..=b'z').chain(b'A'..=b'Z').chain(b'0'..=b'9');
    let letters: Vec<u8> = letters.map(|letter| letter ^ SCRAMBLE).collect();
    random
        .map(|byte| letters[usize::from(byte) % letters.len()])
        .to_vec()
}

/// How often there is a part of it in these bytes.
fn count(bytes: &[u8], scrambled: &[u8]) -> usize {
    // Every part has one of these, so that only they have to be looked for.
    let marks = (PART - 1..scrambled.len()).step_by(PART);
    let is_part = |from: usize, at: usize| {
        let Some(part) = bytes.get(at..at + PART) else {
            return false;
        };
        let wanted = &scrambled[from..from + PART];
        part.iter().zip(wanted).all(|(a, b)| a ^ SCRAMBLE == *b)
    };
    let mut count = 0;
    for mark in marks {
        let mut from = 0;
        while let Some(at) = find(&bytes[from..], scrambled[mark] ^ SCRAMBLE) {
            let at = from + at;
            let first = (mark + 1).saturating_sub(PART);
            let last = mark.min(scrambled.len() - PART);
            for start in first..=last {
                count += usize::from(
                    (at + start)
                        .checked_sub(mark)
                        .is_some_and(|at| is_part(start, at)),
                );
            }
            from = at + 1;
        }
    }
    count
}

fn find(bytes: &[u8], byte: u8) -> Option<usize> {
    // SAFETY: it looks at no more than there is. This is a lot faster than we are without
    // optimizations.
    let at = unsafe { libc::memchr(bytes.as_ptr().cast(), byte.into(), bytes.len()) };
    (!at.is_null()).then(|| at as usize - bytes.as_ptr() as usize)
}

/// The same for all that this process has in its memory.
fn in_memory(scrambled: &[u8]) -> usize {
    let maps = BufReader::new(File::open("/proc/self/maps").unwrap());
    let mut memory = File::open("/proc/self/mem").unwrap();
    let mut count_all = 0;
    let mut part = Vec::new();
    for line in maps.lines() {
        let line = line.unwrap();
        let mut words = line.split(' ');
        let (range, kind) = (words.next().unwrap(), words.next().unwrap());
        if !kind.starts_with("rw") {
            continue;
        }
        let (from, to) = range.split_once('-').unwrap();
        let [from, to] = [from, to].map(|at| u64::from_str_radix(at, 16).unwrap());
        part.clear();
        // Some of it is a device's, and cannot be read.
        if memory.seek(SeekFrom::Start(from)).is_ok()
            && (&mut memory).take(to - from).read_to_end(&mut part).is_ok()
        {
            count_all += count(&part, scrambled);
        }
    }
    count_all
}

/// As fingers would.
fn type_it(world: &mut World, scrambled: &[u8]) {
    press_all(world, scrambled);
    key(world, ENTER, true);
    key(world, ENTER, false);
}

fn press_all(world: &mut World, scrambled: &[u8]) {
    for byte in scrambled {
        let (code, shift) = key_for(char::from(byte ^ SCRAMBLE)).unwrap();
        if shift {
            key(world, SHIFT, true);
        }
        key(world, code, true);
        key(world, code, false);
        if shift {
            key(world, SHIFT, false);
        }
        world.frame();
    }
}

fn key(world: &mut World, code: u32, pressed: bool) {
    world.stage.app.input(Event::Key { code, pressed });
}

fn checking(world: &World) -> bool {
    match &world.stage.app.porch.stage {
        Some(lock::Stage::Asleep(slumber)) => slumber.waiting(),
        _ => false,
    }
}

/// Wait for a real answer, for which the clock has to stand still.
fn hear(world: &mut World) {
    assert!(checking(world), "nobody was asked");
    wait_for("PAM", || {
        world.frame();
        !checking(world)
    });
}

fn with_pam(service: &Service) -> World {
    let mut world = World::at_home().open();
    let events = world.stage.events.handle();
    let app = &mut world.stage.app;
    app.arm(&events, false, |answers| Ok(Box::new(service.pam(answers))))
        .unwrap();
    world.steps("wait 300; lock now; wait 300");
    world
}

/// Like one that is right, but for its last letter.
fn nearly(word: &[u8]) -> Vec<u8> {
    let mut wrong = word.to_vec();
    let last = wrong.last_mut().unwrap();
    *last = if *last == b'x' ^ SCRAMBLE { b'y' } else { b'x' } ^ SCRAMBLE;
    wrong
}

/// Have the log say everything there is to say, and write that down here.
fn write_everything_down() -> PathBuf {
    let log = place().join("log");
    let terminal = File::from(rustix::io::dup(rustix::stdio::stderr()).unwrap());
    rustix::stdio::dup2_stderr(File::create(&log).unwrap()).unwrap();
    // Or nobody would see why it failed.
    std::panic::set_hook(Box::new(move |panic| {
        let _ = writeln!(&terminal, "{panic}");
    }));
    crate::trace("trace", false);
    log
}

fn assert_nothing_left(word: &[u8], log: &Path) {
    assert_eq!(in_memory(word), 0, "it is still in our memory");
    let log = fs::read(log).unwrap();
    let said = String::from_utf8_lossy(&log);
    assert!(
        said.contains("TRACE") && said.contains("DEBUG"),
        "it says little"
    );
    assert_eq!(count(&log, word), 0, "it is in the log");
    assert!(!said.contains("Calling input filter"));
}

/// Neither of the right one nor of one that is nearly right, once you are in: not in our
/// memory, nor in the log if that has everything there is to say.
#[test]
fn nothing_is_left_of_a_password() {
    alone(|| {
        let log = write_everything_down();

        // To know that it would be found, wherever it starts.
        let decoy = invent();
        let mut plain: Vec<u8> = decoy.iter().map(|byte| byte ^ SCRAMBLE).collect();
        for from in 0..=LONG_ENOUGH - PART {
            assert_eq!(count(&plain[from..from + PART], &decoy), 1, "{from}");
        }
        assert!(in_memory(&decoy) > 0);
        plain.fill(0);

        let word = invent();
        let service = Service::new("plain", &word);
        let mut world = with_pam(&service);
        assert!(world.stage.app.locked());
        type_it(&mut world, &nearly(&word));
        hear(&mut world);
        world.pass(ms(1500));
        assert!(world.stage.app.locked(), "that was wrong");
        type_it(&mut world, &word);
        hear(&mut world);
        world.pass(ms(5000));
        assert!(!world.stage.app.outside(), "that was right");
        assert_nothing_left(&word, &log);
    });
}

/// It takes a signature, and knows only a scrambled one.
struct Strict {
    word: Vec<u8>,
    news: Sender<News>,
}

impl Strict {
    fn say(&self, try_: u64, turn: Turn) {
        self.news.send(News::Tried(try_, turn)).unwrap();
    }
}

impl Office for Strict {
    fn begin(&self, _: u64, try_: u64, _: &str) {
        let says = "Password: ".into();
        self.say(try_, Turn::Asks { says, hidden: true });
    }

    fn answer(&self, try_: u64, secret: Secret) {
        let bytes = secret.bytes().unwrap().iter();
        let right = bytes
            .map(|byte| byte ^ SCRAMBLE)
            .eq(self.word.iter().copied());
        self.say(try_, if right { Turn::Right } else { Turn::Wrong });
    }

    fn give_up(&self, _: u64) {}

    fn refuse(&self, _: u64) {}
}

/// The same of a signature, also of one that you began and put away.
#[test]
fn nothing_is_left_of_a_signature() {
    alone(|| {
        let log = write_everything_down();
        let word = invent();
        let mut world = World::at_home().open();
        let events = world.stage.events.handle();
        let strict = |news: Sender<News>| {
            news.send(News::Asks(Request {
                id: 1,
                form: crate::clerk::Form::Permission {
                    message: "Do it".into(),
                    action: "org.example.do".into(),
                    signers: vec!["you".into()],
                },
                subject: None,
                caller: None,
            }))?;
            Ok(Box::new(Strict {
                word: word.clone(),
                news,
            }) as Box<dyn Office>)
        };
        world.stage.app.open_office(&events, strict).unwrap();
        world.steps("wait 800; key p; wait 700");
        assert!(world.stage.app.slip_up());
        type_it(&mut world, &nearly(&word));
        world.pass(ms(500));
        let stamp = |world: &World| world.seen().1.slip.unwrap().page.stamp;
        assert_eq!(stamp(&world), Some(Stamp::Void));

        press_all(&mut world, &word);
        world.steps("key esc; key esc; wait 700");
        assert!(!world.stage.app.slip_up());
        world.steps("key p; wait 700");
        type_it(&mut world, &word);
        world.pass(ms(100));
        assert_eq!(stamp(&world), Some(Stamp::Approved));
        world.pass(ms(3000));
        assert!(!world.stage.app.slip_up());
        assert_nothing_left(&word, &log);
    });
}

/// It takes a password for the keyring, and knows only a scrambled one. A wrong one it
/// asks for again, as the keyring does.
struct Keyring {
    word: Vec<u8>,
    news: Sender<News>,
}

fn for_the_keyring(id: u64) -> News {
    use crate::clerk::{Access, Asker, Form, Kind};
    News::Asks(Request {
        id,
        form: Form::Access(Access {
            asker: Asker::Keyring,
            kind: Kind::Password,
            words: "An application wants access to the keyring".into(),
            warning: String::new(),
            choice: None,
            follows: (id > 1).then_some(id - 1),
        }),
        subject: Some(crate::clerk::Who::Called("gnome-keyring-daemon".into())),
        caller: None,
    })
}

impl Office for Keyring {
    fn begin(&self, _: u64, try_: u64, _: &str) {
        let says = "Password".into();
        let turn = Turn::Asks { says, hidden: true };
        self.news.send(News::Tried(try_, turn)).unwrap();
    }

    fn answer(&self, try_: u64, secret: Secret) {
        let bytes = secret.bytes().unwrap().iter();
        let right = bytes
            .map(|byte| byte ^ SCRAMBLE)
            .eq(self.word.iter().copied());
        self.news.send(News::Tried(try_, Turn::HandedOver)).unwrap();
        self.news.send(News::Withdrawn(try_)).unwrap();
        if !right {
            self.news.send(for_the_keyring(try_ + 1)).unwrap();
        }
    }

    fn give_up(&self, _: u64) {}

    fn refuse(&self, _: u64) {}
}

/// The same of what the keyring wants, right and wrong.
#[test]
fn nothing_is_left_of_a_keyring_password() {
    alone(|| {
        let log = write_everything_down();
        let word = invent();
        let mut world = World::at_home().open();
        let events = world.stage.events.handle();
        let keyring = |news: Sender<News>| {
            news.send(for_the_keyring(1))?;
            Ok(Box::new(Keyring {
                word: word.clone(),
                news,
            }) as Box<dyn Office>)
        };
        world.stage.app.open_office(&events, keyring).unwrap();
        world.steps("wait 800; key p; wait 700");
        assert!(world.stage.app.slip_up());
        type_it(&mut world, &nearly(&word));
        world.pass(ms(3000));
        assert!(world.stage.app.slip_up(), "it asks again");
        type_it(&mut world, &word);
        world.pass(ms(100));
        let stamp = |world: &World| world.seen().1.slip.unwrap().page.stamp;
        assert_eq!(stamp(&world), Some(Stamp::HandedOver));
        world.pass(ms(3000));
        assert!(!world.stage.app.slip_up());
        assert!(world.seen().1.slip.is_none());
        assert_nothing_left(&word, &log);
    });
}

/// Nobody is locked out of a computer that was never told of us.
#[test]
fn without_a_pam_service_the_lock_pretends() {
    alone(|| {
        let mut world = with_pam(&Service::none());
        assert!(world.stage.app.outside() && !world.stage.app.locked());
        world.steps("type x; key enter; wait 5000");
        assert!(!world.stage.app.outside());
    });
}
