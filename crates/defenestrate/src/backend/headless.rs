//! Running with no display, driven by a list of steps. For tests, and for
//! seeing what a change looks like.

#![expect(
    clippy::disallowed_methods,
    reason = "this may have to keep to real time"
)]

use super::Event;
use crate::{
    app::App,
    clerk::{self, Request, Turn, Who},
    clipboard::history::Copied,
    disk::Seen,
    display,
    displays::DisplayId,
    files::called,
    guard::{Answer, Checker, Secret, Verdict},
    microphone,
    power::{Deed, Leave, Machine, News},
    render::{clipboard::Scan, png},
    servers, ticks,
    timedate::{self, Keeper as _, Why, Wish},
    tuner::{self, Link, Radio, Tuner},
    volume::Output,
};
use anyhow::{Context, Result, bail};
use defenestrate_world::{
    battery::Charge,
    beeper::{Message, Urgency},
    console::Level as Matters,
    front::{Ends, Guard},
    monitor::Monitor,
    sky::{Heard, Kind as NetKind, Net},
    units::State,
    walkman::Level,
    workspace::{RoomId, Workspace},
};
use jiff::civil::Time;
use smithay::{
    backend::{
        egl::{EGLContext, EGLDisplay, native::EGLSurfacelessDisplay},
        renderer::glow::GlowRenderer,
    },
    reexports::calloop::{EventLoop, channel::Sender},
};
use std::{
    cell::{Cell, RefCell},
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
    str::FromStr,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

const FRAME: Duration = Duration::from_micros(16_667);
/// How long a stopped clock waits for our own threads.
const PATIENCE: Duration = Duration::from_secs(20);

pub fn open() -> Result<GlowRenderer> {
    unsafe {
        let display = EGLDisplay::new(EGLSurfacelessDisplay).context("EGL without a display")?;
        let context = EGLContext::new(&display)?;
        Ok(GlowRenderer::new(context)?)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Wait(Duration),
    /// Wait until exactly this many windows have something to show.
    Windows(usize),
    /// The same for menus, in all of them.
    Menus(usize),
    /// Wait until the beeper has exactly this many messages.
    Messages(usize),
    /// Wait until you are in this directory.
    Room(PathBuf),
    /// Wait until you are in the workspace with this number.
    Workspace(u32),
    /// Wait until you are on the roof.
    Roof,
    /// What `--sky` has stand in for the computer's Wi-Fi is like from now on, or what
    /// happens to it.
    Sky(Weather),
    /// Hold a key down for this long.
    Key(u32, Duration),
    /// Hold the first key and tap the second.
    Chord(u32, u32),
    Type(String),
    Look(f64, f64),
    /// Wheel notches, down.
    Scroll(f64),
    Click {
        shift: bool,
    },
    /// Uses what you hold: fires the portal gun, to begin with.
    RightClick,
    /// The left button goes down, or comes up again.
    Button(bool),
    /// Begin to nod off, as if that was so long ago. After 12 seconds you sleep.
    Nod(Duration),
    /// Have a cup of coffee that was poured so many minutes ago.
    Coffee(Duration),
    /// It becomes this time of the day, and stays it.
    Time(Time),
    /// Wait until you have logged out.
    LoggedOut,
    /// A message for the beeper, as if from an app.
    Notify(Box<Message>),
    /// Another program makes it this loud, or mutes it or not.
    Volume(Option<u32>, Option<bool>),
    /// The sound comes out somewhere else, which is this loud. Or there is nothing
    /// left for it to come out of.
    Output(Option<(String, u32)>),
    /// Wait until it is this loud, and muted or not.
    VolumeIs(Level),
    /// These listen to the microphone that `--mic` gives.
    Listen(Vec<String>),
    /// Another program mutes it, or not.
    Hush(bool),
    /// What it is like from now on.
    Mic(microphone::Mood),
    /// Wait until it is muted, or not.
    MicIs(bool),
    /// The battery is this full, or there is none.
    Battery(Option<Charge>),
    /// The unit with this name is doing this from now on, which may be a new one. Or it is
    /// gone.
    Unit(String, Option<State>),
    /// What there is between you and the buttons of its server.
    Guard(String, Guard),
    /// What becomes of switching a unit.
    Systemd(servers::Mood),
    /// The unit with this name writes this to its log.
    Writes(String, Matters, String),
    /// Whether you may read the logs of the system's.
    LogBarred(bool),
    Screenshot(PathBuf),
    /// What the display with this number shows. The main one is 1.
    Shot(usize, PathBuf),
    /// Another display, of this size and scale.
    Plug((i32, i32), f32),
    Unplug(usize),
    /// The picture becomes this large, as when somebody resizes our window.
    Size((i32, i32)),
    /// This display becomes another size or scale. The main one is 1, whose picture
    /// stays as it is.
    Display(usize, (i32, i32), f32),
    /// What the lock that `--password-is` makes real is like from now on.
    Lock(Mood),
    /// What the computer that `--power-log` stands in for is like from now on.
    Power(Whim),
    /// What `--time-log` has stand in for what sets the time is like from now on.
    Timedate(Pace),
    /// Have the program that calls itself this do something, with `--cues`.
    Cue(String, String),
    /// Somebody needs your signature: who, for what, and the action.
    Asks(Who, String, String),
    /// This app, or something in your hands, has copied something: a page for your clipboard.
    Copies(String, Copy),
    /// What the office that `--signature` opens is like from now on.
    Office(Habit),
    /// Something of yours wants a password of the keyring that `--keyring` makes up.
    Prompt(Prompt),
}

/// What an app copied.
#[derive(Debug, Clone, PartialEq)]
pub enum Copy {
    Text(String),
    Picture(PathBuf),
    Files(Vec<PathBuf>),
    /// It says that nobody is to keep it.
    Secret,
}

/// What asks the keyring that `--keyring` makes up for something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    /// The keyring is locked.
    Keyring,
    /// A key of the SSH agent is.
    Ssh,
    /// A key of GnuPG is.
    Gpg,
    /// A new keyring wants a password.
    New,
    /// The keyring asks whether it may keep passwords unencrypted.
    Question,
    /// A program that Pam does not know asks, and is refused.
    Stranger,
    /// Whatever asked first no longer wants it.
    GivesUp,
    /// What was given last is asked for again, as after a wrong one.
    Again,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Habit {
    /// It asks for the word and answers at once, as to begin with.
    Fine,
    /// It thinks for this long.
    Slow(Duration),
    /// It never asks for anything.
    Mute,
    /// It cannot tell.
    Broken,
    /// It says this besides if it is wrong.
    Says(String),
    /// It wants a finger, and no word.
    Finger,
    /// After the word it asks for this code, which anybody may see.
    Code(String),
    /// So many may sign, and you first.
    Signers(usize),
    /// Now whoever asked first does not need it any more.
    Withdraws,
    /// Now it closes for good.
    Closes,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Whim {
    /// It may do anything, on mains, as to begin with.
    Fine,
    Battery,
    /// Somebody else is logged in, in a sentence.
    Others(String),
    /// It may do nothing, and why.
    Refuses(String),
    /// It says that it may, but does nothing and then says why.
    Fails(String),
    /// It never answers at all.
    Mute,
    /// It wakes up at once, without having slept.
    Restless,
    /// Now somebody shuts the lid.
    Lid,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Mood {
    /// It answers at once, as to begin with.
    Fine,
    /// It thinks for this long.
    Slow(Duration),
    /// It never answers.
    Mute,
    /// It cannot tell.
    Broken,
    /// It says this besides if it is wrong.
    Says(String),
    /// It cannot be asked, so that locks from now on pretend.
    Gone,
    /// It is a terminal that this was started from.
    Shell,
    /// Now logind says to lock.
    Now,
    /// Now the computer has slept, and logind did not say so before.
    Slept,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pace {
    /// It does what it is asked at once, as to begin with.
    Fine,
    /// Somebody has to type a password for this long.
    Slow(Duration),
    /// They typed the wrong one.
    Refuses,
    /// Nothing could ask them for it.
    NoAgent,
    /// What it does to network time lasts until the next start.
    Half,
    /// Something else plugs the clock in or out, or there is nothing to plug in.
    Synced(Option<bool>),
}

/// Somebody who knows a word, and that it is the password.
pub struct Keeper {
    word: String,
    mood: RefCell<Mood>,
    answers: Sender<Answer>,
}

impl Checker for Rc<Keeper> {
    fn ready(&self) -> bool {
        *self.mood.borrow() != Mood::Gone
    }

    fn check(&self, number: u64, secret: Secret) -> bool {
        let right = secret.bytes() == Some(self.word.as_bytes());
        let wrong = |said: &str| Verdict::Wrong(said.into());
        let verdict = match &*self.mood.borrow() {
            Mood::Mute => return true,
            Mood::Broken => Verdict::Broken,
            _ if right => Verdict::Right,
            Mood::Says(said) => wrong(said),
            _ => wrong(""),
        };
        let answers = self.answers.clone();
        if let Mood::Slow(time) = *self.mood.borrow() {
            ticks::pretend_to_take(time, move || {
                let _ = answers.send((number, verdict));
            });
            return true;
        }
        answers.send((number, verdict)).is_ok()
    }
}

/// Have the world lock with this word.
pub fn lock_with(
    events: &EventLoop<'static, App>,
    app: &mut App,
    word: String,
) -> Result<Rc<Keeper>> {
    let mut given = None;
    app.arm(&events.handle(), false, |answers| {
        let keeper = Rc::new(Keeper {
            word,
            mood: RefCell::new(Mood::Fine),
            answers,
        });
        given = Some(keeper.clone());
        Ok(Box::new(keeper))
    })?;
    given.context("no lock")
}

/// A computer that does nothing but write down what it is told.
pub struct Computer {
    whim: RefCell<Whim>,
    log: File,
    news: Sender<News>,
}

impl Computer {
    fn write(&self, what: &str) {
        if let Err(error) = writeln!(&self.log, "{what}") {
            tracing::warn!("could not write down what the computer was told: {error}");
        }
    }

    fn say(&self, news: News) {
        let _ = self.news.send(news);
    }
}

impl Machine for Rc<Computer> {
    fn ask(&self, deed: Deed) {
        let others = match &*self.whim.borrow() {
            Whim::Mute => return,
            Whim::Refuses(why) => return self.say(News::May(deed, Leave::No(why.clone()))),
            Whim::Others(others) => Some(others.clone()),
            _ => None,
        };
        let unasked = *self.whim.borrow() == Whim::Battery;
        self.say(News::May(deed, Leave::Yes { others, unasked }));
    }

    fn tell(&self, deed: Deed) {
        self.write(match deed {
            Deed::Off => "off",
            Deed::Sleep => "sleep",
        });
        match &*self.whim.borrow() {
            Whim::Fails(why) => self.say(News::Refused(deed, why.clone())),
            _ if deed == Deed::Sleep => self.say(News::Sleeping),
            _ => {}
        }
    }

    fn ready(&self) {
        self.write("ready");
        let slept = *self.whim.borrow() != Whim::Restless;
        self.say(News::Woken { slept });
    }
}

/// Give the world a computer that is none.
pub fn stand_in(
    events: &EventLoop<'static, App>,
    app: &mut App,
    log: &Path,
) -> Result<Rc<Computer>> {
    let log = File::create(log).with_context(|| format!("writing {}", log.display()))?;
    let mut given = None;
    app.empower(&events.handle(), |news| {
        let computer = Rc::new(Computer {
            whim: RefCell::new(Whim::Fine),
            log,
            news,
        });
        given = Some(computer.clone());
        Ok(Box::new(computer))
    })?;
    given.context("no computer")
}

/// What sets no computer's time, but writes down that it should.
pub struct Timekeeper {
    pace: RefCell<Pace>,
    synced: Cell<Option<bool>>,
    log: File,
    news: Sender<timedate::News>,
}

impl timedate::Keeper for Rc<Timekeeper> {
    fn look(&self) {
        let _ = self.news.send(timedate::News::Synced(self.synced.get()));
    }

    fn ask(&self, wish: Wish) {
        let told = match wish {
            Wish::Move(by) => writeln!(&self.log, "move {}", by.as_mins()),
            Wish::Sync(on) => writeln!(&self.log, "sync {}", if on { "on" } else { "off" }),
        };
        if let Err(error) = told {
            tracing::warn!("could not write down what became of the time: {error}");
        }
        let pace = self.pace.borrow().clone();
        let why = match pace {
            Pace::Refuses => Some(Why::NotAllowed),
            Pace::NoAgent => Some(Why::NobodyAsks),
            _ => None,
        };
        let mut all = Vec::new();
        match (why, wish) {
            (Some(why), _) => all.push(timedate::News::Failed(wish, why)),
            (None, wish) => {
                if let Wish::Sync(on) = wish {
                    self.synced.set(Some(on));
                    all.push(timedate::News::Synced(Some(on)));
                }
                let lasts = pace != Pace::Half;
                all.push(timedate::News::Done { wish, lasts });
            }
        }
        let news = self.news.clone();
        let tell = move || {
            for one in all {
                let _ = news.send(one);
            }
        };
        if let Pace::Slow(time) = pace {
            ticks::pretend_to_take(time, tell);
        } else {
            tell();
        }
    }
}

/// Give the clock on the wall something to set.
pub fn time_with(
    events: &EventLoop<'static, App>,
    app: &mut App,
    log: &Path,
) -> Result<Rc<Timekeeper>> {
    let log = File::create(log).with_context(|| format!("writing {}", log.display()))?;
    let mut given = None;
    app.keep_time(&events.handle(), |news| {
        let keeper = Rc::new(Timekeeper {
            pace: RefCell::new(Pace::Fine),
            synced: Cell::new(Some(true)),
            log,
            news,
        });
        given = Some(keeper.clone());
        Ok(Box::new(keeper))
    })?;
    given.context("no timekeeper")
}

/// What the pretended Wi-Fi is like, or what somebody else does to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Weather {
    Fine,
    /// Everything takes this long.
    Slow(Duration),
    /// Nothing gets through.
    Fails(tuner::Why),
    /// Whatever you ask for is not allowed.
    Refuses,
    /// Nothing answers any more.
    Mute,
    Radio(Radio),
    /// Another program is on this network from now on, or on none.
    On(Option<String>),
    /// The one you are on wants you to sign in, or no longer.
    Page(Option<String>),
    /// There is this one now, too.
    Comes(Station),
    /// This one is not there any more.
    Goes(String),
    /// Its password is another now.
    Changes(String),
}

/// A line of `--sky`, such as `72 known password: Office`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Station {
    heard: Heard,
    /// Its password is not the one you have been on it with.
    changed: bool,
}

fn station(line: &str) -> Result<Station> {
    let (what, name) = line
        .split_once(": ")
        .context("there is no name after a : ")?;
    let mut words = what.split(' ');
    let strength = words.next().unwrap_or_default();
    let strength: u8 = strength.parse().context("it starts with its strength")?;
    let mut station = Station {
        heard: Heard {
            net: Net {
                ssid: name.into(),
                kind: NetKind::Open,
            },
            strength: strength.min(100),
            known: false,
        },
        changed: false,
    };
    for word in words {
        match word {
            "known" => station.heard.known = true,
            "password" => station.heard.net.kind = NetKind::Password,
            "account" => station.heard.net.kind = NetKind::Account,
            _ => bail!("a network cannot be {word:?}"),
        }
    }
    Ok(station)
}

fn weather(what: &str) -> Result<Weather> {
    let (word, rest) = what.split_once(' ').unwrap_or((what, ""));
    Ok(match (word, rest) {
        ("fine", "") => Weather::Fine,
        ("slow", time) => Weather::Slow(Duration::from_millis(time.parse()?)),
        ("far", "") => Weather::Fails(tuner::Why::OutOfReach),
        ("no", "answer") => Weather::Fails(tuner::Why::Unmoved),
        ("no", "address") => Weather::Fails(tuner::Why::NoAddress),
        ("broken", "") => Weather::Fails(tuner::Why::Other),
        ("refuses", "") => Weather::Refuses,
        ("mute", "") => Weather::Mute,
        ("radio", "on") => Weather::Radio(Radio::On),
        ("radio", "off") => Weather::Radio(Radio::Off),
        ("blocked", "") => Weather::Radio(Radio::Blocked),
        ("missing", "") => Weather::Radio(Radio::Missing),
        ("silent", "") => Weather::Radio(Radio::Silent),
        ("off", "") => Weather::On(None),
        ("on", name) if !name.is_empty() => Weather::On(Some(name.into())),
        ("page", "") => Weather::Page(None),
        ("page", page) => Weather::Page(Some(page.into())),
        ("comes", line) => Weather::Comes(station(line)?),
        ("goes", name) if !name.is_empty() => Weather::Goes(name.into()),
        ("changes", name) if !name.is_empty() => Weather::Changes(name.into()),
        _ => bail!("the sky cannot be {what:?}"),
    })
}

fn heard(stations: &[Station]) -> tuner::News {
    let heard: Vec<Heard> = stations.iter().map(|one| one.heard.clone()).collect();
    let saved = heard.iter().filter(|one| one.known);
    let saved = saved.map(|one| one.net.clone()).collect();
    tuner::News::Heard(heard, saved)
}

/// Shared with what comes of a wish later on.
#[derive(Default)]
struct Linked {
    now: Link,
    /// Counts what was asked, as only the last of it is to come true.
    asked: u32,
}

/// A radio that only pretends. Every network's password is the same word.
pub struct Airwaves {
    stations: RefCell<Vec<Station>>,
    weather: RefCell<Weather>,
    radio: Cell<Radio>,
    link: Arc<Mutex<Linked>>,
    /// Everything it was told but for passwords.
    told: RefCell<Vec<String>>,
    news: Sender<tuner::News>,
}

impl Airwaves {
    pub const PASSWORD: &str = "balloons";

    fn say(&self, news: tuner::News) {
        let _ = self.news.send(news);
    }

    fn write(&self, what: impl Into<String>) {
        self.told.borrow_mut().push(what.into());
    }

    #[cfg(test)]
    pub fn told(&self) -> Vec<String> {
        self.told.borrow().clone()
    }

    fn hears(&self) {
        let stations = self.stations.borrow();
        self.say(heard(&stations));
    }

    fn linked(&self) -> MutexGuard<'_, Linked> {
        self.link.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn link(&self, link: Link) {
        self.linked().now = link.clone();
        self.say(tuner::News::Link(link));
    }

    /// The network with this name.
    fn named(&self, name: &str) -> Option<Net> {
        let stations = self.stations.borrow();
        let mut nets = stations.iter().map(|one| &one.heard.net);
        nets.find(|net| net.ssid == name.as_bytes()).cloned()
    }

    fn turn(&self, weather: Weather) {
        match weather {
            Weather::Radio(radio) => {
                self.radio.set(radio);
                self.linked().asked += 1;
                self.say(tuner::News::Radio(radio));
                if radio == Radio::On {
                    self.hears();
                } else {
                    self.link(Link::None);
                }
            }
            Weather::On(name) => {
                let net = name.and_then(|name| self.named(&name));
                self.link(match net {
                    Some(net) => Link::On { net, page: None },
                    None => Link::None,
                });
            }
            Weather::Page(page) => {
                let link = self.linked().now.clone();
                if let Link::On { net, .. } = link {
                    self.link(Link::On { net, page });
                }
            }
            Weather::Comes(station) => {
                let net = &station.heard.net;
                let mut stations = self.stations.borrow_mut();
                stations.retain(|other| other.heard.net != *net);
                stations.push(station);
                drop(stations);
                self.hears();
            }
            Weather::Goes(name) => {
                let gone = |one: &Station| one.heard.net.ssid == name.as_bytes();
                self.stations.borrow_mut().retain(|one| !gone(one));
                self.hears();
            }
            Weather::Changes(name) => {
                for one in self.stations.borrow_mut().iter_mut() {
                    one.changed |= one.heard.net.ssid == name.as_bytes();
                }
            }
            lasting => *self.weather.borrow_mut() = lasting,
        }
    }

    /// Say this, and later that, unless something else is asked before.
    fn later(&self, first: tuner::News, then: Vec<tuner::News>) {
        let number = {
            let mut linked = self.linked();
            linked.asked += 1;
            linked.asked
        };
        self.say(first);
        let (news, link) = (self.news.clone(), self.link.clone());
        let tell = move || {
            let mut linked = link.lock().unwrap_or_else(PoisonError::into_inner);
            if linked.asked != number {
                return;
            }
            for one in then {
                if let tuner::News::Link(now) = &one {
                    linked.now = now.clone();
                }
                let _ = news.send(one);
            }
        };
        if let Weather::Slow(time) = *self.weather.borrow() {
            ticks::pretend_to_take(time, tell);
        } else {
            tell();
        }
    }

    fn join(&self, net: Net, secret: Option<Secret>) {
        use tuner::{Stage as Part, Why};
        let given = secret.as_ref().and_then(Secret::bytes);
        if given.is_some_and(|given| given.len() < 8) {
            return self.say(tuner::News::Failed(net, Why::TooShort(8)));
        }
        let right = given.map(|given| given == Airwaves::PASSWORD.as_bytes());
        let how = match right {
            None => "",
            Some(true) => " with the right password",
            Some(false) => " with a wrong password",
        };
        self.write(format!("join {}{how}", net.name()));
        let mut stations = self.stations.borrow_mut();
        let station = stations.iter_mut().find(|one| one.heard.net == net);
        let fails = match (&*self.weather.borrow(), &station) {
            (Weather::Refuses, _) => Some(Why::NotAllowed),
            (Weather::Fails(why), _) => Some(*why),
            (_, None) => Some(Why::OutOfReach),
            (_, Some(one)) if net.kind == NetKind::Password => {
                let had = one.heard.known && !one.changed;
                (!right.unwrap_or(had)).then_some(Why::WrongPassword)
            }
            _ => None,
        };
        let news = tuner::News::Link;
        let knocks = news(Link::Joining(net.clone(), Part::Knocking));
        let waits = news(Link::Joining(net.clone(), Part::Waiting));
        let then = match fails {
            Some(why) => {
                let mut all = vec![news(Link::None), tuner::News::Failed(net, why)];
                if why == Why::NoAddress {
                    all.insert(0, waits);
                }
                all
            }
            None => {
                if let Some(one) = station {
                    (one.heard.known, one.changed) = (true, false);
                }
                // It is among those that you know from now on.
                vec![waits, news(Link::On { net, page: None }), heard(&stations)]
            }
        };
        drop(stations);
        self.later(knocks, then);
    }
}

impl Tuner for Rc<Airwaves> {
    fn look(&self) {
        self.say(tuner::News::Radio(self.radio.get()));
        self.hears();
        self.say(tuner::News::Link(self.linked().now.clone()));
    }

    fn scan(&self) {
        self.write("scan");
        if self.radio.get() == Radio::On {
            self.hears();
        }
    }

    fn hold(&self, held: bool) {
        self.write(if held { "held" } else { "let go" });
    }

    fn ask(&self, wish: tuner::Wish) {
        if *self.weather.borrow() == Weather::Mute {
            return self.write("ignored");
        }
        match wish {
            tuner::Wish::Join(net, secret) => self.join(net, secret),
            tuner::Wish::Leave => {
                self.write("leave");
                if *self.weather.borrow() == Weather::Refuses {
                    return self.say(tuner::News::Refused(
                        tuner::Deed::Leave,
                        tuner::Why::NotAllowed,
                    ));
                }
                self.linked().asked += 1;
                self.link(Link::None);
            }
            tuner::Wish::Radio(on) => {
                self.write(if on { "radio on" } else { "radio off" });
                if *self.weather.borrow() == Weather::Refuses {
                    return self.say(tuner::News::Refused(
                        tuner::Deed::Radio,
                        tuner::Why::NotAllowed,
                    ));
                }
                self.turn(Weather::Radio(if on { Radio::On } else { Radio::Off }));
            }
        }
    }
}

/// Give the antenna something to hear: a file with a network in each line.
pub fn tune_with(
    events: &EventLoop<'static, App>,
    app: &mut App,
    sky: &Path,
) -> Result<Rc<Airwaves>> {
    let lines =
        std::fs::read_to_string(sky).with_context(|| format!("reading {}", sky.display()))?;
    let lines = lines.lines().filter(|line| !line.trim().is_empty());
    let stations = lines
        .map(|line| station(line).with_context(|| format!("in {line:?}")))
        .collect::<Result<Vec<_>>>()?;
    let mut given = None;
    app.tune(&events.handle(), |news| {
        let airwaves = Rc::new(Airwaves {
            stations: RefCell::new(stations),
            weather: RefCell::new(Weather::Fine),
            radio: Cell::new(Radio::On),
            link: Arc::default(),
            told: RefCell::default(),
            news,
        });
        given = Some(airwaves.clone());
        Ok(Box::new(airwaves))
    })?;
    given.context("no radio")
}

/// An office whose signature is a word. It signs nothing, but remembers what it was told.
pub struct Office {
    word: String,
    habit: RefCell<Habit>,
    signers: Cell<usize>,
    /// Those that wait, the oldest first.
    waiting: RefCell<Vec<u64>>,
    requests: Cell<u64>,
    /// The request of the try that is under way, its number, and whether it wants the code.
    trying: Cell<(u64, u64, bool)>,
    told: RefCell<Vec<String>>,
    news: Sender<clerk::News>,
}

impl Office {
    fn say(&self, news: clerk::News) {
        let _ = self.news.send(news);
    }

    fn done(&self, what: &str, request: u64) {
        self.told.borrow_mut().push(format!("{what} {request}"));
        self.waiting.borrow_mut().retain(|id| *id != request);
    }

    /// What it was told, and what came of it.
    #[cfg(test)]
    pub fn told(&self) -> String {
        self.told.borrow().join(", ")
    }

    fn ask(&self, who: Who, message: String, action: String) {
        let id = self.requests.get() + 1;
        self.requests.set(id);
        self.waiting.borrow_mut().push(id);
        let names = ["you", "robin", "root"].into_iter().map(str::to_owned);
        self.say(clerk::News::Asks(Request {
            id,
            form: clerk::Form::Permission {
                message,
                action,
                signers: names.take(self.signers.get()).collect(),
            },
            subject: Some(who),
            caller: Some(Who::Called("systemd".into())),
        }));
    }
}

impl clerk::Office for Rc<Office> {
    fn begin(&self, request: u64, try_: u64, signer: &str) {
        self.told.borrow_mut().push(format!("{signer} {request}"));
        self.trying.set((request, try_, false));
        self.say(clerk::News::Tried(
            try_,
            match &*self.habit.borrow() {
                Habit::Mute => return,
                Habit::Finger => Turn::Says("Put your finger on the reader".into()),
                _ => Turn::Asks {
                    says: "Password: ".into(),
                    hidden: true,
                },
            },
        ));
    }

    fn answer(&self, try_: u64, secret: Secret) {
        let (request, trying, second) = self.trying.get();
        assert_eq!(trying, try_, "that try is over");
        let habit = self.habit.borrow().clone();
        let wanted = match &habit {
            Habit::Code(code) if second => code,
            _ => &self.word,
        };
        let mut turns = Vec::new();
        if habit == Habit::Broken {
            turns.push(Turn::Broken);
        } else if secret.bytes() != Some(wanted.as_bytes()) {
            if let Habit::Says(says) = &habit {
                turns.push(Turn::Says(says.clone()));
            }
            turns.push(Turn::Wrong);
        } else if matches!(habit, Habit::Code(_)) && !second {
            self.trying.set((request, try_, true));
            turns.push(Turn::Asks {
                says: "Code: ".into(),
                hidden: false,
            });
        } else {
            self.done("signed", request);
            turns.push(Turn::Right);
        }
        let signed = turns.contains(&Turn::Right);
        let news = self.news.clone();
        let tell = move || {
            for turn in turns {
                let _ = news.send(clerk::News::Tried(try_, turn));
            }
            if signed {
                let _ = news.send(clerk::News::Withdrawn(request));
            }
        };
        match habit {
            Habit::Slow(time) => ticks::pretend_to_take(time, tell),
            _ => tell(),
        }
    }

    fn give_up(&self, _: u64) {
        self.told.borrow_mut().push("gave up".into());
    }

    fn refuse(&self, request: u64) {
        self.done("refused", request);
    }
}

/// Have something need your signature, which is this word.
pub fn sign_with(
    events: &EventLoop<'static, App>,
    app: &mut App,
    word: String,
) -> Result<Rc<Office>> {
    let mut given = None;
    app.open_office(&events.handle(), |news| {
        let office = Rc::new(Office {
            word,
            habit: RefCell::new(Habit::Fine),
            signers: Cell::new(1),
            waiting: RefCell::default(),
            requests: Cell::new(0),
            trying: Cell::new((0, 0, false)),
            told: RefCell::default(),
            news,
        });
        given = Some(office.clone());
        Ok(Box::new(office))
    })?;
    given.context("no office")
}

/// A keyring whose password is a word. It unlocks nothing, but remembers what it was given.
pub struct Keyring {
    word: String,
    /// Those that wait, the oldest first, and what they are.
    waiting: RefCell<Vec<(u64, clerk::Access)>>,
    requests: Cell<u64>,
    /// The request of the try that is under way, its number, and the first of two typings.
    trying: RefCell<Option<(u64, u64, Option<Secret>)>>,
    refused: Cell<bool>,
    /// What was given last.
    last: RefCell<Option<(u64, clerk::Access)>>,
    told: RefCell<Vec<String>>,
    news: Sender<clerk::News>,
}

impl Keyring {
    fn say(&self, news: clerk::News) {
        let _ = self.news.send(news);
    }

    /// What it was given, and what came of it.
    #[cfg(test)]
    pub fn told(&self) -> String {
        self.told.borrow().join(", ")
    }

    fn ask(&self, access: clerk::Access, program: &str) {
        let id = self.requests.get() + 1;
        self.requests.set(id);
        self.waiting.borrow_mut().push((id, access.clone()));
        self.say(clerk::News::Asks(Request {
            id,
            form: clerk::Form::Access(access),
            subject: Some(Who::Called(program.into())),
            caller: None,
        }));
    }

    fn prompt(&self, prompt: Prompt) -> Result<()> {
        use clerk::{Access, Asker, Kind};
        let access = |asker, kind, words: &str, choice: Option<&str>| Access {
            asker,
            kind,
            words: words.into(),
            warning: String::new(),
            choice: choice.map(|label| (label.into(), false)),
            follows: None,
        };
        match prompt {
            Prompt::Keyring => self.ask(
                access(
                    Asker::Keyring,
                    Kind::Password,
                    "Authentication required. An application wants access to the keyring \
                     “Login”, but it is locked",
                    Some("Automatically unlock this keyring whenever I’m logged in"),
                ),
                "gnome-keyring-daemon",
            ),
            Prompt::Ssh => self.ask(
                access(
                    Asker::SshAgent,
                    Kind::Password,
                    "Unlock private key. Enter password to unlock the private key \
                     /home/pam/.ssh/id_ed25519",
                    Some("Automatically unlock this key whenever I’m logged in"),
                ),
                "gcr-ssh-agent",
            ),
            Prompt::Gpg => self.ask(
                access(
                    Asker::Gnupg,
                    Kind::Password,
                    "Passphrase: Please enter the passphrase to unlock the OpenPGP secret key: \
                     “Pam <pam@example.com>” 255-bit EDDSA key, ID 0123456789ABCDEF, \
                     created 2026-12-01.",
                    None,
                ),
                "pinentry-gnome3",
            ),
            Prompt::New => self.ask(
                access(
                    Asker::Keyring,
                    Kind::NewPassword,
                    "New Keyring Password. Choose password for new keyring. An application \
                     wants to create a new keyring called “Work”. Choose the password you \
                     want to use for it.",
                    None,
                ),
                "gnome-keyring-daemon",
            ),
            Prompt::Question => self.ask(
                access(
                    Asker::Keyring,
                    Kind::Question,
                    "Store passwords unencrypted? By choosing to use a blank password, your \
                     stored passwords will not be safely encrypted. They will be accessible \
                     by anyone with access to your files.",
                    None,
                ),
                "gnome-keyring-daemon",
            ),
            Prompt::Stranger => {
                self.told.borrow_mut().push("refused a stranger".into());
                if !self.refused.replace(true) {
                    self.say(clerk::News::Says(
                        "Pam will not ask for a password for seahorse".into(),
                    ));
                }
            }
            Prompt::Again => {
                let last = self.last.borrow().clone();
                let (id, access) = last.context("nothing was given")?;
                self.again(id, access);
            }
            Prompt::GivesUp => {
                let first = self.waiting.borrow().first().map(|(id, _)| *id);
                let first = first.context("nobody asks for anything")?;
                self.done("gave up", first);
                self.say(clerk::News::Withdrawn(first));
            }
        }
        Ok(())
    }

    fn again(&self, request: u64, access: clerk::Access) {
        let again = clerk::Access {
            warning: "The unlock password was incorrect".into(),
            follows: Some(request),
            ..access
        };
        let program = match again.asker {
            clerk::Asker::Keyring => "gnome-keyring-daemon",
            clerk::Asker::SshAgent => "gcr-ssh-agent",
            clerk::Asker::Gnupg => "pinentry-gnome3",
        };
        self.ask(again, program);
    }

    fn done(&self, what: &str, request: u64) {
        self.told.borrow_mut().push(format!("{what} {request}"));
        self.waiting.borrow_mut().retain(|(id, _)| *id != request);
        let mut trying = self.trying.borrow_mut();
        if trying.as_ref().is_some_and(|(id, ..)| *id == request) {
            *trying = None;
        }
    }
}

impl clerk::Office for Rc<Keyring> {
    fn begin(&self, request: u64, try_: u64, _: &str) {
        let waiting = self.waiting.borrow();
        let Some((_, access)) = waiting.iter().find(|(id, _)| *id == request) else {
            return;
        };
        let turn = match access.kind {
            clerk::Kind::Question => Turn::Confirms,
            clerk::Kind::NewPassword => asks("New password"),
            clerk::Kind::Password if access.asker == clerk::Asker::Keyring => asks("Password"),
            clerk::Kind::Password => asks("Passphrase"),
        };
        drop(waiting);
        *self.trying.borrow_mut() = Some((request, try_, None));
        self.say(clerk::News::Tried(try_, turn));
    }

    fn answer(&self, try_: u64, secret: Secret) {
        let Some((request, trying, first)) = self.trying.borrow_mut().take() else {
            return;
        };
        assert_eq!(trying, try_, "that try is over");
        let access = self
            .waiting
            .borrow()
            .iter()
            .find(|(id, _)| *id == request)
            .cloned();
        let Some((_, access)) = access else {
            return;
        };
        if access.kind == clerk::Kind::NewPassword {
            match first {
                None => {
                    *self.trying.borrow_mut() = Some((request, try_, Some(secret)));
                    return self.say(clerk::News::Tried(try_, asks("The same again")));
                }
                Some(first) if !first.same(&secret) => {
                    self.say(clerk::News::Tried(
                        try_,
                        Turn::Says("The two are not the same".into()),
                    ));
                    return self.say(clerk::News::Tried(try_, Turn::Wrong));
                }
                Some(_) => {}
            }
        }
        let right =
            access.kind != clerk::Kind::Password || secret.bytes() == Some(self.word.as_bytes());
        let ticked = access.choice.as_ref().is_some_and(|(_, ticked)| *ticked);
        self.done(if ticked { "given, ticked" } else { "given" }, request);
        *self.last.borrow_mut() = Some((request, access.clone()));
        // As the keyring does: it says nothing of a wrong one but to ask again, and that may
        // come before we hear that it has the answer.
        if !right {
            self.again(request, access);
        }
        self.say(clerk::News::Tried(try_, Turn::HandedOver));
        self.say(clerk::News::Withdrawn(request));
    }

    fn give_up(&self, _: u64) {
        self.trying.borrow_mut().take();
    }

    fn refuse(&self, request: u64) {
        self.done("refused", request);
    }

    fn tick(&self, request: u64, ticked: bool) {
        let mut waiting = self.waiting.borrow_mut();
        if let Some((_, access)) = waiting.iter_mut().find(|(id, _)| *id == request)
            && let Some((_, was)) = access.choice.as_mut()
        {
            *was = ticked;
        }
    }
}

fn asks(says: &str) -> Turn {
    Turn::Asks {
        says: says.into(),
        hidden: true,
    }
}

/// Have a keyring that asks for this word, as your keyring's would through its prompter.
pub fn keyring_with(
    events: &EventLoop<'static, App>,
    app: &mut App,
    word: String,
) -> Result<Rc<Keyring>> {
    let mut given = None;
    app.open_office(&events.handle(), |news| {
        let keyring = Rc::new(Keyring {
            word,
            waiting: RefCell::default(),
            requests: Cell::new(0),
            trying: RefCell::default(),
            refused: Cell::new(false),
            last: RefCell::default(),
            told: RefCell::default(),
            news,
        });
        given = Some(keyring.clone());
        Ok(Box::new(keyring))
    })?;
    given.context("no keyring")
}

const SHIFT: u32 = 42;
const TAP: Duration = Duration::from_millis(20);
/// Unshifted and shifted characters by key code, on a US keyboard.
const ROWS: [(u32, &str, &str); 5] = [
    (2, "1234567890-=", "!@#$%^&*()_+"),
    (16, "qwertyuiop[]", "QWERTYUIOP{}"),
    (30, "asdfghjkl;'`", "ASDFGHJKL:\"~"),
    (43, "\\zxcvbnm,./", "|ZXCVBNM<>?"),
    (57, " ", ""),
];

pub fn key_for(wanted: char) -> Option<(u32, bool)> {
    ROWS.iter().find_map(|(first, plain, shifted)| {
        let find = |row: &str| row.chars().position(|c| c == wanted);
        find(plain)
            .map(|i| (first + i as u32, false))
            .or_else(|| find(shifted).map(|i| (first + i as u32, true)))
    })
}

fn named_key(name: &str) -> Result<u32> {
    Ok(match name {
        "enter" => 28,
        "backspace" => 14,
        "delete" => 111,
        "home" => 102,
        "end" => 107,
        "page-up" => 104,
        "page-down" => 109,
        "esc" => 1,
        "tab" => 15,
        "space" => 57,
        "right-ctrl" => 97,
        "super" => 125,
        "mute" => 113,
        "volume-down" => 114,
        "volume-up" => 115,
        "mic-mute" => 248,
        "up" => 103,
        "down" => 108,
        "left" => 105,
        "right" => 106,
        _ => {
            let mut chars = name.chars();
            match (chars.next().and_then(key_for), chars.next()) {
                (Some((code, false)), None) => code,
                _ => bail!("unknown key {name:?}"),
            }
        }
    })
}

/// `APP | SUMMARY | BODY`, and `| low` or `| critical` after that.
fn message(text: &str) -> Result<Message> {
    let parts: Vec<&str> = text.split('|').map(str::trim).collect();
    let (app, summary, body, urgency) = match parts[..] {
        [app, summary, body] => (app, summary, body, Urgency::Normal),
        [app, summary, body, "low"] => (app, summary, body, Urgency::Low),
        [app, summary, body, "critical"] => (app, summary, body, Urgency::Critical),
        _ => bail!("expected APP | SUMMARY | BODY [| low or critical]"),
    };
    Ok(Message {
        app: app.into(),
        summary: summary.into(),
        body: body.into(),
        urgency,
        ..Message::default()
    })
}

impl FromStr for Step {
    type Err = anyhow::Error;

    fn from_str(step: &str) -> Result<Step> {
        let step = step.trim_start();
        let (verb, rest) = step.split_once(' ').unwrap_or((step.trim_end(), ""));
        let words: Vec<&str> = rest.split_whitespace().collect();
        let ms = |text: &str| Ok::<_, anyhow::Error>(Duration::from_millis(text.parse()?));
        Ok(match (verb, &words[..]) {
            ("wait", [time]) => Step::Wait(ms(time)?),
            ("windows", [count]) => Step::Windows(count.parse()?),
            ("menus", [count]) => Step::Menus(count.parse()?),
            ("messages", [count]) => Step::Messages(count.parse()?),
            ("room", [_, ..]) => Step::Room(rest.trim_end().into()),
            ("workspace", [number]) => Step::Workspace(number.parse()?),
            ("roof", []) => Step::Roof,
            ("sky", [_, ..]) => Step::Sky(weather(rest.trim())?),
            ("scroll", [y]) => Step::Scroll(y.parse()?),
            ("key", [name]) => Step::Key(named_key(name)?, TAP),
            ("key", [name, time]) => Step::Key(named_key(name)?, ms(time)?),
            ("chord", [held, name]) => Step::Chord(named_key(held)?, named_key(name)?),
            ("type", [_, ..]) => Step::Type(rest.to_owned()),
            ("look", [x, y]) => Step::Look(x.parse()?, y.parse()?),
            ("click", []) => Step::Click { shift: false },
            ("shift-click", []) => Step::Click { shift: true },
            ("right-click", []) => Step::RightClick,
            ("press", []) => Step::Button(true),
            ("let-go", []) => Step::Button(false),
            ("nod", []) => Step::Nod(Duration::ZERO),
            ("nod", [time]) => Step::Nod(ms(time)?),
            ("coffee", [minutes]) => {
                Step::Coffee(Duration::from_secs(60 * minutes.parse::<u32>()? as u64))
            }
            ("time", [time]) => Step::Time(Time::strptime("%H:%M", time)?),
            ("logged-out", []) => Step::LoggedOut,
            ("notify", [_, ..]) => Step::Notify(Box::new(message(rest)?)),
            ("volume", ["muted"]) => Step::Volume(None, Some(true)),
            ("volume", ["unmuted"]) => Step::Volume(None, Some(false)),
            ("volume", [percent]) => Step::Volume(Some(percent.parse()?), None),
            ("output", ["none"]) => Step::Output(None),
            ("output", [name @ .., percent]) if !name.is_empty() => {
                Step::Output(Some((name.join(" "), percent.parse()?)))
            }
            ("volume-is", [percent, muted @ ..]) if matches!(muted, [] | ["muted"]) => {
                Step::VolumeIs(Level {
                    percent: percent.parse()?,
                    muted: !muted.is_empty(),
                })
            }
            ("listen", ["none"]) => Step::Listen(Vec::new()),
            ("listen", [_, ..]) => Step::Listen(words.iter().map(|w| w.to_string()).collect()),
            ("mic", ["muted"]) => Step::Hush(true),
            ("mic", ["unmuted"]) => Step::Hush(false),
            ("mic", ["fine"]) => Step::Mic(microphone::Mood::Fine),
            ("mic", ["refuses"]) => Step::Mic(microphone::Mood::Refuses),
            ("mic", ["slow", time]) => Step::Mic(microphone::Mood::Slow(ms(time)?)),
            ("mic-is", ["muted"]) => Step::MicIs(true),
            ("mic-is", ["unmuted"]) => Step::MicIs(false),
            ("battery", ["none"]) => Step::Battery(None),
            ("battery", [percent, plugged @ ..]) if matches!(plugged, [] | ["charging"]) => {
                let percent = percent.parse()?;
                if percent > 100 {
                    bail!("a battery is at most 100% full");
                }
                Step::Battery(Some(Charge {
                    percent,
                    plugged: !plugged.is_empty(),
                }))
            }
            ("unit", [name, "gone"]) => Step::Unit(name.to_string(), None),
            ("unit", [name, "covered"]) => {
                Step::Guard(name.to_string(), Guard::Covered(Ends::Session))
            }
            ("unit", [name, "sealed"]) => Step::Guard(name.to_string(), Guard::Sealed),
            ("unit", [name, "bare"]) => Step::Guard(name.to_string(), Guard::Free),
            ("systemd", ["fine"]) => Step::Systemd(servers::Mood::Fine),
            ("systemd", ["slow", time]) => Step::Systemd(servers::Mood::Slow(ms(time)?)),
            ("systemd", ["refuses"]) => Step::Systemd(servers::Mood::Refuses),
            ("systemd", ["no", "agent"]) => Step::Systemd(servers::Mood::NoAgent),
            ("systemd", ["fails"]) => Step::Systemd(servers::Mood::Fails),
            ("systemd", ["silent"]) => Step::Systemd(servers::Mood::Silent),
            ("log", ["barred"]) => Step::LogBarred(true),
            ("log", ["fine"]) => Step::LogBarred(false),
            ("log", [name, how @ ("says" | "warns" | "fails"), _, ..]) => {
                let level = match *how {
                    "warns" => Matters::Warning,
                    "fails" => Matters::Error,
                    _ => Matters::Plain,
                };
                let (_, text) = rest.split_once(how).context("no text")?;
                Step::Writes(name.to_string(), level, text.trim().into())
            }
            ("unit", [name, state]) => {
                Step::Unit(name.to_string(), Some(servers::state_named(state)?))
            }
            ("screenshot", [number, _, ..]) if let Ok(number) = number.parse() => {
                let (_, path) = rest.trim().split_once(' ').context("no file")?;
                Step::Shot(number, path.trim().into())
            }
            ("size", [new]) => Step::Size(display(new)?.0),
            ("plug", [new]) => {
                let (view, scale) = display(new)?;
                Step::Plug(view, scale)
            }
            ("unplug", [number]) => Step::Unplug(number.parse()?),
            ("display", [number, new]) => {
                let (view, scale) = display(new)?;
                Step::Display(number.parse()?, view, scale)
            }
            ("power", [whim, words @ ..]) => {
                let words = words.join(" ");
                Step::Power(match (*whim, &*words) {
                    ("fine", "") => Whim::Fine,
                    ("battery", "") => Whim::Battery,
                    ("mute", "") => Whim::Mute,
                    ("restless", "") => Whim::Restless,
                    ("lid", "") => Whim::Lid,
                    ("others", said) if !said.is_empty() => Whim::Others(said.into()),
                    ("refuses", why) if !why.is_empty() => Whim::Refuses(why.into()),
                    ("fails", why) if !why.is_empty() => Whim::Fails(why.into()),
                    _ => bail!("a computer cannot be {rest:?}"),
                })
            }
            ("timedate", [pace, words @ ..]) => {
                let words = words.join(" ");
                Step::Timedate(match (*pace, &*words) {
                    ("fine", "") => Pace::Fine,
                    ("slow", time) => Pace::Slow(ms(time)?),
                    ("refuses", "") => Pace::Refuses,
                    ("no", "agent") => Pace::NoAgent,
                    ("half", "") => Pace::Half,
                    ("sync", "on") => Pace::Synced(Some(true)),
                    ("sync", "off") => Pace::Synced(Some(false)),
                    ("sync", "none") => Pace::Synced(None),
                    _ => bail!("what sets the time cannot be {rest:?}"),
                })
            }
            ("asks", ["clock"]) => Step::Asks(
                Who::Process(std::process::id()),
                "Authentication is required to set the system time.".into(),
                "org.freedesktop.timedate1.set-time".into(),
            ),
            ("asks", [_, ..]) => {
                let parts: Vec<&str> = rest.split('|').map(str::trim).collect();
                let (who, message, action) = match parts[..] {
                    [who, message] => (who, message, "org.example.do"),
                    [who, message, action] => (who, message, action),
                    _ => bail!("expected WHO | MESSAGE [| ACTION]"),
                };
                Step::Asks(Who::Called(who.into()), message.into(), action.into())
            }
            ("copies", [_, ..]) => {
                let (from, what) = rest.split_once('|').context("expected APP | TEXT")?;
                let what = what.trim();
                let words: Vec<&str> = what.split_whitespace().collect();
                let copy = match words[..] {
                    ["secret"] => Copy::Secret,
                    ["picture", path] => Copy::Picture(path.into()),
                    ["files", ref paths @ ..] => {
                        Copy::Files(paths.iter().map(PathBuf::from).collect())
                    }
                    _ => Copy::Text(what.replace("\\n", "\n")),
                };
                Step::Copies(from.trim().into(), copy)
            }
            ("office", [habit, words @ ..]) => {
                let words = words.join(" ");
                Step::Office(match (*habit, &*words) {
                    ("fine", "") => Habit::Fine,
                    ("slow", time) => Habit::Slow(ms(time)?),
                    ("mute", "") => Habit::Mute,
                    ("broken", "") => Habit::Broken,
                    ("says", said) if !said.is_empty() => Habit::Says(said.into()),
                    ("finger", "") => Habit::Finger,
                    ("code", code) if !code.is_empty() => Habit::Code(code.into()),
                    ("signers", count) => Habit::Signers(count.parse()?),
                    ("withdraws", "") => Habit::Withdraws,
                    ("closes", "") => Habit::Closes,
                    _ => bail!("an office cannot be {rest:?}"),
                })
            }
            ("prompt", [what]) => Step::Prompt(match *what {
                "keyring" => Prompt::Keyring,
                "ssh" => Prompt::Ssh,
                "gpg" => Prompt::Gpg,
                "new" => Prompt::New,
                "question" => Prompt::Question,
                "stranger" => Prompt::Stranger,
                "gives-up" => Prompt::GivesUp,
                "again" => Prompt::Again,
                _ => bail!("nothing asks as {what:?}"),
            }),
            ("lock", [mood, words @ ..]) => {
                let words = words.join(" ");
                Step::Lock(match (*mood, &*words) {
                    ("fine", "") => Mood::Fine,
                    ("slow", time) => Mood::Slow(ms(time)?),
                    ("mute", "") => Mood::Mute,
                    ("broken", "") => Mood::Broken,
                    ("says", said) if !said.is_empty() => Mood::Says(said.into()),
                    ("gone", "") => Mood::Gone,
                    ("shell", "") => Mood::Shell,
                    ("now", "") => Mood::Now,
                    ("slept", "") => Mood::Slept,
                    _ => bail!("a lock cannot be {rest:?}"),
                })
            }
            ("cue", [name, _, ..]) => {
                let what = rest.trim_start().strip_prefix(name).unwrap_or_default();
                Step::Cue((*name).into(), what.trim().into())
            }
            ("screenshot", [_, ..]) => Step::Screenshot(rest.trim_end().into()),
            _ => bail!("unknown step {step:?}"),
        })
    }
}

/// Steps are separated by semicolons or newlines. So `type` cannot type a
/// semicolon; nothing has needed to.
pub fn parse(steps: &str) -> Result<Vec<Step>> {
    steps
        .split([';', '\n'])
        .filter(|step| !step.trim().is_empty())
        .map(str::parse)
        .collect()
}

/// A world with no display, and what it takes to run it.
pub struct Stage {
    pub cast: Cast,
    pub events: EventLoop<'static, App>,
    pub app: App,
    /// The main display, which the world follows a little later.
    monitor: Monitor,
    /// Those who play the apps in a test.
    #[cfg(test)]
    pub troupe: crate::stage::Troupe,
}

impl Stage {
    pub fn new(events: EventLoop<'static, App>, app: App, cast: Cast) -> Stage {
        Stage {
            cast,
            events,
            monitor: app.monitor,
            app,
            #[cfg(test)]
            troupe: Default::default(),
        }
    }

    /// Move on by one picture.
    pub fn frame(&mut self) -> Result<()> {
        if ticks::is_stopped() {
            return self.beat();
        }
        let next = Instant::now() + FRAME;
        self.app.settle(Some(self.monitor));
        self.app.doze();
        self.app.draw()?;
        self.app.frame_done();
        for id in self.app.displays.ids() {
            if self.app.display_waits(id) {
                self.app.draw_display(id)?;
                self.app.display_done(id);
            }
        }
        if self.app.doze.darkened() {
            // All of them are, and there are no real screens to wait for.
            self.app.gone_dark();
        }
        self.app.flush();
        loop {
            let left = next.saturating_duration_since(Instant::now());
            self.events.dispatch(left, &mut self.app)?;
            self.app.flush();
            if left.is_zero() {
                return self.app.catch_up();
            }
        }
    }

    /// Move a stopped clock on by one picture, which nobody draws but for a tape.
    fn beat(&mut self) -> Result<()> {
        self.app.settle(Some(self.monitor));
        self.app.doze();
        if self.app.is_shot() {
            self.app.draw()?;
        } else {
            self.app.skip()?;
        }
        self.app.frame_done();
        for id in self.app.displays.ids() {
            if self.app.display_waits(id) {
                self.app.skip_display(id)?;
                self.app.display_done(id);
            }
        }
        if self.app.doze.darkened() {
            self.app.gone_dark();
        }
        ticks::pass(FRAME);
        ticks::ring(&mut self.app);
        self.listen()
    }

    /// Hear what has happened by now. Our own threads are as slow as the disk, so the
    /// clock waits for them. If that takes too long it goes by itself from then on, as they
    /// may take forever.
    pub fn listen(&mut self) -> Result<()> {
        self.app.flush();
        self.events.dispatch(Duration::ZERO, &mut self.app)?;
        let end = Instant::now() + PATIENCE;
        while self.app.working() {
            if Instant::now() > end {
                tracing::warn!("still at work after {PATIENCE:?}, so the clock goes on");
                ticks::resume(&self.app.events);
                break;
            }
            let nap = Duration::from_millis(5);
            self.events.dispatch(nap, &mut self.app)?;
        }
        if let Some(cues) = self.app.cues.clone() {
            cues.settle(&mut self.app, &mut self.events)?;
        }
        #[cfg(test)]
        self.troupe.play(&mut self.app, &mut self.events)?;
        self.app.flush();
        Ok(())
    }

    fn pretence(&mut self) -> Result<&mut microphone::Pretence> {
        self.app.boom.pretence().context("there is no --mic")
    }

    pub fn keyring(&self) -> Result<&Rc<Keyring>> {
        let keyring = self.cast.keyring.as_ref();
        keyring.context("there is no --keyring")
    }

    pub fn office(&self) -> Result<&Rc<Office>> {
        let office = self.cast.office.as_ref();
        office.context("there is no --signature")
    }

    fn numbered(&self, number: usize) -> Result<DisplayId> {
        let id = self.app.displays.numbered(number);
        id.with_context(|| format!("no display {number}"))
    }

    pub fn run_for(&mut self, time: Duration) -> Result<()> {
        let end = ticks::now() + time;
        while ticks::now() < end {
            self.frame()?;
        }
        Ok(())
    }

    fn arrive(&mut self, room: &RoomId) -> Result<()> {
        let end = ticks::now() + Duration::from_secs(5);
        while self.app.room.id != *room || self.app.trip.is_some() {
            if ticks::now() > end {
                bail!("still in {}", called(&self.app.room.id));
            }
            self.frame()?;
        }
        Ok(())
    }

    pub fn press(&mut self, code: u32, time: Duration) -> Result<()> {
        self.app.input(Event::Key {
            code,
            pressed: true,
        });
        self.run_for(time)?;
        self.app.input(Event::Key {
            code,
            pressed: false,
        });
        Ok(())
    }

    fn shifted(&mut self, shift: bool, act: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        let set = |stage: &mut Self, pressed| {
            if shift {
                stage.app.input(Event::Key {
                    code: SHIFT,
                    pressed,
                });
            }
        };
        set(self, true);
        act(self)?;
        set(self, false);
        Ok(())
    }

    pub fn step(&mut self, step: &Step) -> Result<()> {
        match step {
            Step::Wait(time) => self.run_for(*time)?,
            Step::Windows(count) => {
                let end = ticks::now() + Duration::from_secs(20);
                while self.app.windows_shown() != *count {
                    if ticks::now() > end {
                        bail!("waited 20 seconds for {count} windows");
                    }
                    self.frame()?;
                }
            }
            Step::Menus(count) => {
                let end = ticks::now() + Duration::from_secs(20);
                while self.app.menus_shown() != *count {
                    if ticks::now() > end {
                        bail!("waited 20 seconds for {count} menus");
                    }
                    self.frame()?;
                }
            }
            Step::Messages(count) => {
                let end = ticks::now() + Duration::from_secs(20);
                while self.app.messages() != *count {
                    if ticks::now() > end {
                        bail!("waited 20 seconds for {count} messages");
                    }
                    self.frame()?;
                }
            }
            Step::Key(code, time) => self.press(*code, *time)?,
            Step::Chord(held, code) => {
                let set = |stage: &mut Self, pressed| {
                    let code = *held;
                    stage.app.input(Event::Key { code, pressed });
                };
                set(self, true);
                // No picture yet, so that the next is the first.
                self.press(*code, Duration::ZERO)?;
                set(self, false);
            }
            Step::Type(text) => {
                for c in text.chars() {
                    let (code, shift) = key_for(c).with_context(|| format!("no key for {c:?}"))?;
                    self.shifted(shift, |stage| stage.press(code, Duration::ZERO))?;
                }
            }
            Step::Room(path) => self.arrive(&path.canonicalize()?.into())?,
            Step::Workspace(number) => {
                let workspace = Workspace::numbered(*number).context("no such workspace")?;
                self.arrive(&RoomId::Workspace(workspace))?;
            }
            Step::Roof => self.arrive(&RoomId::Roof)?,
            Step::Sky(weather) => {
                let airwaves = self.cast.airwaves.as_ref();
                airwaves.context("there is no --sky")?.turn(weather.clone());
            }
            Step::Scroll(y) => self.app.input(Event::Scroll { x: 0.0, y: *y }),
            Step::Look(x, y) => self.app.input(Event::Motion { x: *x, y: *y }),
            Step::Click { shift } => self.shifted(*shift, |stage| {
                for pressed in [true, false] {
                    stage.app.input(Event::Button {
                        code: 0x110,
                        pressed,
                    });
                }
                Ok(())
            })?,
            Step::Button(pressed) => self.app.input(Event::Button {
                code: 0x110,
                pressed: *pressed,
            }),
            Step::RightClick => {
                for pressed in [true, false] {
                    self.app.input(Event::Button {
                        code: 0x111,
                        pressed,
                    });
                }
            }
            Step::Nod(ago) => {
                self.app.nod(*ago);
                self.app.doze();
            }
            Step::Coffee(age) => {
                self.app.brew(*age);
                self.app.doze();
            }
            Step::Time(time) => {
                self.app.clock.set(*time);
                self.app.ladder.forget_hands();
            }
            Step::LoggedOut => {
                let end = ticks::now() + Duration::from_secs(10);
                while !self.app.quit {
                    if ticks::now() > end {
                        bail!("still logged in after 10 seconds");
                    }
                    self.frame()?;
                }
            }
            Step::Notify(message) => self.app.pretend(message.as_ref().clone()),
            Step::Volume(percent, muted) => self.app.pretend_volume(|output| {
                if let Some(output) = output {
                    let level = &mut output.level;
                    level.percent = percent.unwrap_or(level.percent);
                    level.muted = muted.unwrap_or(level.muted);
                }
            }),
            Step::Output(new) => {
                let new = new.clone().map(|(name, percent)| Output {
                    name,
                    level: Level {
                        percent,
                        muted: false,
                    },
                });
                self.app.pretend_volume(|output| *output = new);
            }
            Step::Listen(names) => {
                let names = names.iter().map(|name| microphone::Listener {
                    called: name.clone(),
                    ..microphone::Listener::default()
                });
                let listeners = names.collect();
                self.pretence()?.change(|all| all.listeners = listeners);
            }
            Step::Hush(muted) => self.pretence()?.change(|all| all.muted = *muted),
            Step::Mic(mood) => self.pretence()?.mood = *mood,
            Step::MicIs(muted) => {
                let end = ticks::now() + Duration::from_secs(5);
                while self.app.boom.muted() != *muted {
                    if ticks::now() > end {
                        bail!("it is not after 5 seconds");
                    }
                    self.frame()?;
                }
            }
            Step::Battery(charge) => self.app.battery_is(*charge),
            Step::Unit(name, state) => self.app.unit_is(name, *state)?,
            Step::Guard(name, guard) => {
                let units = self.cast.units.as_ref();
                units.context("there is no --units")?.guard(name, *guard);
            }
            Step::Systemd(mood) => {
                let units = self.cast.units.as_ref();
                units.context("there is no --units")?.feel(mood.clone());
            }
            Step::Writes(name, level, text) => {
                let units = self.cast.units.as_ref();
                units
                    .context("there is no --units")?
                    .say(name, *level, text);
            }
            Step::LogBarred(barred) => {
                let units = self.cast.units.as_ref();
                units.context("there is no --units")?.bar(*barred);
            }
            Step::VolumeIs(level) => {
                let end = ticks::now() + Duration::from_secs(5);
                loop {
                    let is = self.app.walkman.output().map(|output| output.level);
                    if is == Some(*level) {
                        break;
                    }
                    if ticks::now() > end {
                        bail!("it is {is:?}");
                    }
                    self.frame()?;
                }
            }
            Step::Screenshot(path) => {
                self.app.draw()?;
                let gl = self.app.renderer.with_context(Arc::clone)?;
                save(self.app.scene.read(&gl), path)?;
            }
            Step::Shot(1, path) => self.step(&Step::Screenshot(path.clone()))?,
            Step::Shot(number, path) => {
                let id = self.numbered(*number)?;
                self.app.draw_display(id)?;
                let gl = self.app.renderer.with_context(Arc::clone)?;
                save(self.app.scene.read_display(&gl, id), path)?;
            }
            Step::Plug(view, scale) => {
                self.app.plug(*view, *scale);
            }
            Step::Unplug(number) => self.app.unplug(self.numbered(*number)?),
            Step::Size(view) => self.app.resize(*view),
            Step::Display(1, view, scale) => self.monitor = Monitor::new(*view, *scale),
            Step::Display(number, view, scale) => {
                let id = self.numbered(*number)?;
                self.app.display_is(id, *view, *scale);
            }
            Step::Lock(Mood::Now) => self.app.lock_now(),
            Step::Lock(Mood::Slept) => self.app.has_slept(),
            Step::Lock(Mood::Shell) => self.app.guard.shell = true,
            Step::Lock(mood) => {
                let keeper = self.cast.keeper.as_ref();
                let keeper = keeper.context("there is no --password-is")?;
                *keeper.mood.borrow_mut() = mood.clone();
            }
            Step::Timedate(pace) => {
                let keeper = self.cast.timekeeper.as_ref();
                let keeper = keeper.context("there is no --time-log")?;
                match pace {
                    Pace::Synced(synced) => {
                        keeper.synced.set(*synced);
                        keeper.look();
                    }
                    pace => *keeper.pace.borrow_mut() = pace.clone(),
                }
            }
            Step::Cue(name, what) => {
                let cues = self.app.cues.clone().context("there are no --cues")?;
                cues.cue(&mut self.app, &mut self.events, name, what)?;
            }
            Step::Asks(who, message, action) => {
                self.office()?
                    .ask(who.clone(), message.clone(), action.clone());
            }
            Step::Office(habit) => {
                let office = self.office()?;
                match habit {
                    Habit::Signers(count) => office.signers.set(*count),
                    Habit::Closes => {
                        office.say(clerk::News::Closed("Pam has gone home. The log says why"));
                    }
                    Habit::Withdraws => {
                        let first = office.waiting.borrow().first().copied();
                        let first = first.context("nobody asks for anything")?;
                        office.done("withdrawn", first);
                        office.say(clerk::News::Withdrawn(first));
                    }
                    habit => *office.habit.borrow_mut() = habit.clone(),
                }
            }
            Step::Copies(from, copy) => {
                let what = match copy {
                    Copy::Secret => {
                        self.app.seal(true);
                        return Ok(());
                    }
                    Copy::Text(text) => Copied::text(text.as_bytes(), None),
                    Copy::Files(paths) => {
                        Copied::files(paths.iter().map(|path| Seen::look(path)).collect())
                    }
                    Copy::Picture(path) => {
                        let file = Arc::new(std::fs::read(path)?);
                        Copied::Picture {
                            mime: "image/png".into(),
                            scan: Scan::read(&file),
                            file,
                        }
                    }
                };
                let at = self.app.clock.written("%-H:%M");
                self.app.add_page(what, from, &at);
            }
            Step::Prompt(prompt) => self.keyring()?.prompt(*prompt)?,
            Step::Power(whim) => {
                let computer = self.cast.computer.as_ref();
                let computer = computer.context("there is no --power-log")?;
                match whim {
                    Whim::Lid => computer.say(News::Sleeping),
                    whim => *computer.whim.borrow_mut() = whim.clone(),
                }
            }
        }
        Ok(())
    }
}

/// What only stands in for the computer that this runs on.
pub struct Cast {
    pub computer: Option<Rc<Computer>>,
    pub units: Option<Rc<servers::MadeUp>>,
    pub keeper: Option<Rc<Keeper>>,
    pub timekeeper: Option<Rc<Timekeeper>>,
    pub airwaves: Option<Rc<Airwaves>>,
    pub office: Option<Rc<Office>>,
    pub keyring: Option<Rc<Keyring>>,
}

pub fn run(mut stage: Stage, steps: &[Step]) -> Result<()> {
    for step in steps {
        if stage.app.quit && !matches!(step, Step::Screenshot(_) | Step::Shot(..)) {
            bail!("logged out before {step:?}");
        }
        stage.step(step).with_context(|| format!("{step:?}"))?;
    }
    Ok(())
}

fn save(picture: Option<(u32, u32, Vec<u8>)>, path: &Path) -> Result<()> {
    let (w, h, rows) = picture.context("nothing drawn yet")?;
    std::fs::write(path, png(w, h, &rows)?).with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_steps() {
        let steps = parse("windows 1; key w 300\nclick;type echo  Hi!; key right-ctrl;").unwrap();
        assert_eq!(
            steps,
            [
                Step::Windows(1),
                Step::Key(17, Duration::from_millis(300)),
                Step::Click { shift: false },
                Step::Type("echo  Hi!".into()),
                Step::Key(97, TAP),
            ]
        );
        assert_eq!(
            parse("screenshot 2 a b.png; screenshot 2.png; plug 800x600@2").unwrap(),
            [
                Step::Shot(2, "a b.png".into()),
                Step::Screenshot("2.png".into()),
                Step::Plug((800, 600), 2.0),
            ]
        );
        assert_eq!(
            parse("power lid; power refuses foot: busy").unwrap(),
            [
                Step::Power(Whim::Lid),
                Step::Power(Whim::Refuses("foot: busy".into())),
            ]
        );
        assert_eq!(
            parse("lock slow 300; lock says No more tries; lock now").unwrap(),
            [
                Step::Lock(Mood::Slow(Duration::from_millis(300))),
                Step::Lock(Mood::Says("No more tries".into())),
                Step::Lock(Mood::Now),
            ]
        );
        assert_eq!(
            parse("unit a.service covered; systemd no agent; systemd slow 900").unwrap(),
            [
                Step::Guard("a.service".into(), Guard::Covered(Ends::Session)),
                Step::Systemd(servers::Mood::NoAgent),
                Step::Systemd(servers::Mood::Slow(Duration::from_millis(900))),
            ]
        );
        assert!(parse("systemd sulks").is_err());
        assert_eq!(
            parse("log a.service warns It is  hot; log barred").unwrap(),
            [
                Step::Writes("a.service".into(), Matters::Warning, "It is  hot".into()),
                Step::LogBarred(true),
            ]
        );
        assert!(parse("log a.service").is_err());
        assert!(parse("lock slow; lock tight").is_err());
        assert!(parse("power refuses").is_err());
        assert_eq!(
            parse("timedate slow 900; timedate no agent; timedate sync off; timedate sync none")
                .unwrap(),
            [
                Step::Timedate(Pace::Slow(Duration::from_millis(900))),
                Step::Timedate(Pace::NoAgent),
                Step::Timedate(Pace::Synced(Some(false))),
                Step::Timedate(Pace::Synced(None)),
            ]
        );
        assert!(parse("timedate sync maybe").is_err());
        let asks = |who, what: &str, action: &str| Step::Asks(who, what.into(), action.into());
        assert_eq!(
            parse("asks foot | Do it; asks foot | Do it | org.a.b; office code 12; office closes")
                .unwrap(),
            [
                asks(Who::Called("foot".into()), "Do it", "org.example.do"),
                asks(Who::Called("foot".into()), "Do it", "org.a.b"),
                Step::Office(Habit::Code("12".into())),
                Step::Office(Habit::Closes),
            ]
        );
        assert!(parse("asks foot").is_err() && parse("office party").is_err());
        let time = jiff::civil::time(17, 5, 0, 0);
        assert_eq!(parse("time 17:05").unwrap(), [Step::Time(time)]);
        assert!(parse("time 25:00").is_err());
        let level = |percent, muted| Level { percent, muted };
        assert_eq!(
            parse("key volume-up; volume 70; volume muted; output Head phones 30; output none")
                .unwrap(),
            [
                Step::Key(115, TAP),
                Step::Volume(Some(70), None),
                Step::Volume(None, Some(true)),
                Step::Output(Some(("Head phones".into(), 30))),
                Step::Output(None),
            ]
        );
        assert_eq!(
            parse("volume-is 45; volume-is 5 muted").unwrap(),
            [
                Step::VolumeIs(level(45, false)),
                Step::VolumeIs(level(5, true)),
            ]
        );
        let charge = |percent, plugged| Step::Battery(Some(Charge { percent, plugged }));
        assert_eq!(
            parse("battery 14; battery 14 charging; battery none").unwrap(),
            [charge(14, false), charge(14, true), Step::Battery(None)]
        );
        assert_eq!(
            parse("listen Firefox OBS; listen none; mic muted; mic slow 900; mic-is unmuted")
                .unwrap(),
            [
                Step::Listen(vec!["Firefox".into(), "OBS".into()]),
                Step::Listen(Vec::new()),
                Step::Hush(true),
                Step::Mic(microphone::Mood::Slow(Duration::from_millis(900))),
                Step::MicIs(false),
            ]
        );
        assert_eq!(parse("roof").unwrap(), [Step::Roof]);
        let office = Station {
            heard: Heard {
                net: Net {
                    ssid: b"The: Office".into(),
                    kind: NetKind::Password,
                },
                strength: 72,
                known: true,
            },
            changed: false,
        };
        assert_eq!(
            parse("sky no address; sky slow 900; sky on Office 2; sky off; sky comes 72 known password: The: Office")
                .unwrap(),
            [
                Step::Sky(Weather::Fails(tuner::Why::NoAddress)),
                Step::Sky(Weather::Slow(Duration::from_millis(900))),
                Step::Sky(Weather::On(Some("Office 2".into()))),
                Step::Sky(Weather::On(None)),
                Step::Sky(Weather::Comes(office)),
            ]
        );
        for wrong in [
            "sky",
            "sky blue",
            "sky comes Office",
            "sky comes 30 blue: Office",
            "roof 2",
            "listen",
            "mic loud",
            "mic-is slow",
            "battery 101",
            "battery 14 full",
            "volume loud",
            "volume-is 5 silent",
            "output 30",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        assert!(parse("dance").is_err());
        assert!(parse("key nope").is_err());
    }

    #[test]
    fn knows_a_us_keyboard() {
        assert_eq!(key_for('a'), Some((30, false)));
        assert_eq!(key_for('/'), Some((53, false)));
        assert_eq!(key_for('>'), Some((52, true)));
        assert_eq!(key_for('\\'), Some((43, false)));
        assert_eq!(key_for('é'), None);
    }
}
