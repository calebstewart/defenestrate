//! What a session does with its screens and its keys: the real `Round` and `Card`, with a
//! graphics card and a terminal that only pretend.
//!
//! The card keeps what it was handed, and what the world had drawn for that. It gives
//! nobody anything of the computer: what a session may do to that takes a `Host`.

use super::*;
use crate::{
    app::App,
    backend::tty::{
        Wishes,
        round::{Happening, Next, Round, Seat},
        screen::{Card, Gpu, Plugged, Surface},
    },
    displays::DisplayId,
};
use anyhow::{Result, bail};
use std::{
    cell::{RefCell, RefMut},
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// How long a picture takes to the screen.
const FLIP: Duration = ms(16);
/// The laptop's own display, and two others.
const LAPTOP: &str = "eDP-1";
const LEFT: &str = "DP-1";
const RIGHT: &str = "DP-2";

const CTRL: u32 = 29;
const ALT: u32 = 56;
const BACKSPACE: u32 = 14;
const F2: u32 = 60;
const ENTER: u32 = 28;
const W: u32 = 17;

/// What the world drew.
#[derive(Debug, PartialEq)]
enum Drawn {
    /// What you look through.
    View(Box<(Camera, Contents)>),
    Display(Show),
}

impl Drawn {
    /// Whether it has nothing of the inside.
    fn is_plain(&self) -> bool {
        match self {
            Drawn::View(view) => view.1.outside,
            Drawn::Display(show) => show.black() && show.sheets.is_empty() && show.faces.is_empty(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Picture {
    on: &'static str,
    at: Instant,
    drawn: Rc<Drawn>,
}

impl Picture {
    fn is_view(&self) -> bool {
        matches!(*self.drawn, Drawn::View(_))
    }
}

/// What the card and the terminal were told, and what they are like.
#[derive(Default)]
struct Devices {
    /// Which displays there are, with their sizes.
    plugged: Vec<(&'static str, (i32, i32))>,
    /// Those that take no pictures, and those where they never get to the screen.
    refuse: HashSet<&'static str>,
    stuck: HashSet<&'static str>,
    /// One that takes this long, if it is not `FLIP`.
    slow: Option<(&'static str, Duration)>,
    /// What was handed over, in order.
    pictures: Vec<Picture>,
    /// How often a screen was tried in vain.
    refused: Vec<(&'static str, Instant)>,
    /// What is on its way, and when it is there.
    coming: HashMap<u32, (Instant, Picture, bool)>,
    arrived: HashMap<u32, bool>,
    /// What is on each screen.
    showing: HashMap<&'static str, Picture>,
    /// The last that the world drew for the one you look through, or for another.
    drawn: HashMap<Option<DisplayId>, Rc<Drawn>>,
    /// Whatever else they were told.
    told: Vec<String>,
    suspended: Duration,
    /// The input devices do not come back.
    broken: bool,
}

type Shared = Rc<RefCell<Devices>>;

struct FakeCard(Shared);

struct FakeScreen {
    devices: Shared,
    name: &'static str,
    crtc: u32,
}

struct FakeSeat(Shared);

impl Gpu for FakeCard {
    type Mode = (i32, i32);
    type Surface = FakeScreen;

    fn plugged_in(&self) -> Result<Vec<Plugged<(i32, i32)>>> {
        let devices = self.0.borrow();
        let all = [LAPTOP, LEFT, RIGHT].into_iter().zip(1..);
        let find = |name| devices.plugged.iter().find(|(other, _)| *other == name);
        let all = all.filter_map(|(name, connector)| {
            let size = find(name)?.1;
            Some(Plugged {
                connector,
                name: name.into(),
                built_in: name == LAPTOP,
                mode: size,
                size,
                rate: 60,
                millimetres: (300, 190),
            })
        });
        Ok(all.collect())
    }

    fn light(&mut self, display: &Plugged<(i32, i32)>, used: &[u32]) -> Result<(u32, FakeScreen)> {
        let mut free = (100..).filter(|crtc| !used.contains(crtc));
        let crtc = free.next().unwrap();
        let screen = FakeScreen {
            devices: self.0.clone(),
            name: self
                .0
                .borrow()
                .plugged
                .iter()
                .find(|p| p.0 == display.name)
                .unwrap()
                .0,
            crtc,
        };
        Ok((crtc, screen))
    }

    fn pause(&mut self) {
        let mut devices = self.0.borrow_mut();
        devices.told.push("pause".into());
        // Nobody hears of those any more.
        devices.coming.clear();
    }

    fn activate(&mut self) -> Result<()> {
        self.0.borrow_mut().told.push("activate".into());
        Ok(())
    }

    fn reset(&mut self) -> Result<()> {
        self.0.borrow_mut().told.push("reset".into());
        Ok(())
    }
}

impl Surface for FakeScreen {
    fn draw(&self, app: &mut App, id: Option<DisplayId>) -> Result<()> {
        let drawn = match id {
            None => {
                let before = app.seen();
                app.skip()?;
                // Out there time only goes on after the picture.
                let seen = if app.plain { before } else { app.seen() };
                Drawn::View(Box::new(seen))
            }
            Some(id) => {
                app.skip_display(id)?;
                Drawn::Display(app.displays.shown(id).expect("it was just drawn").clone())
            }
        };
        self.devices.borrow_mut().drawn.insert(id, Rc::new(drawn));
        Ok(())
    }

    fn queue(
        &mut self,
        _app: &mut App,
        id: Option<DisplayId>,
        _size: (i32, i32),
        plain: bool,
    ) -> Result<()> {
        let mut devices = self.devices.borrow_mut();
        let at = ticks::now();
        assert!(!devices.coming.contains_key(&self.crtc), "one at a time");
        if devices.refuse.contains(self.name) {
            devices.refused.push((self.name, at));
            bail!("it says no");
        }
        let drawn = devices.drawn.get(&id).expect("nothing was drawn for it");
        let picture = Picture {
            on: self.name,
            at,
            drawn: drawn.clone(),
        };
        // A suspend goes by this.
        assert_eq!(picture.drawn.is_plain(), plain, "{picture:?}");
        devices.pictures.push(picture.clone());
        if !devices.stuck.contains(self.name) {
            let slow = devices.slow.filter(|(name, _)| *name == self.name);
            let time = slow.map_or(FLIP, |(_, time)| time);
            devices
                .coming
                .insert(self.crtc, (at + time, picture, plain));
        }
        Ok(())
    }

    fn submitted(&mut self) -> Result<Option<bool>> {
        Ok(self.devices.borrow_mut().arrived.remove(&self.crtc))
    }

    fn clear(&mut self) -> Result<()> {
        let mut devices = self.devices.borrow_mut();
        devices.told.push(format!("clear {}", self.name));
        devices.showing.remove(self.name);
        Ok(())
    }
}

impl Drop for FakeScreen {
    fn drop(&mut self) {
        let mut devices = self.devices.borrow_mut();
        devices.coming.remove(&self.crtc);
        devices.arrived.remove(&self.crtc);
        devices.showing.remove(self.name);
    }
}

impl Seat for FakeSeat {
    fn switch_to(&mut self, terminal: i32) -> Result<()> {
        let told = format!("terminal {terminal}");
        self.0.borrow_mut().told.push(told);
        Ok(())
    }

    fn let_go(&mut self) {
        self.0.borrow_mut().told.push("let go".into());
    }

    fn take_back(&mut self) -> Result<()> {
        let mut devices = self.0.borrow_mut();
        devices.told.push("take back".into());
        anyhow::ensure!(!devices.broken, "they are gone");
        Ok(())
    }

    fn rest_while_typing(&mut self, on: bool) {
        self.0.borrow_mut().told.push(format!("rest {on}"));
    }

    fn suspended(&self) -> Duration {
        self.0.borrow().suspended
    }
}

/// A world in a session.
struct Session {
    world: World,
    devices: Shared,
    round: Round<FakeCard, FakeSeat>,
    news: Vec<Happening>,
    over: bool,
}

impl Session {
    fn open(setting: Setting, displays: &[&'static str]) -> Session {
        Session::open_for(setting, displays, None)
    }

    fn open_for(
        setting: Setting,
        displays: &[&'static str],
        quit_after: Option<Duration>,
    ) -> Session {
        let world = setting.open();
        let devices = Shared::default();
        let all = displays.iter().map(|name| (*name, size(name)));
        devices.borrow_mut().plugged = all.collect();
        let card = Card::new(FakeCard(devices.clone()), Wishes::default()).unwrap();
        let round = Round::new(card, FakeSeat(devices.clone()), quit_after);
        let mut session = Session {
            world,
            devices,
            round,
            news: Vec::new(),
            over: false,
        };
        session.pass(ms(600));
        session
    }

    fn devices(&self) -> RefMut<'_, Devices> {
        self.devices.borrow_mut()
    }

    /// Go round once, and let time pass until there is a reason to do that again.
    fn turn(&mut self, most: Duration) -> Result<()> {
        assert!(!self.over, "it has quit");
        let news = std::mem::take(&mut self.news);
        let Next::Nap(nap) = self.round.turn(news, &mut self.world.stage.app)? else {
            self.over = true;
            return Ok(());
        };
        let now = ticks::now();
        let next = self
            .devices()
            .coming
            .values()
            .map(|(at, ..)| *at - now)
            .min();
        // The world has something else to do now and then.
        let nap = nap.min(next.unwrap_or(nap)).min(ms(50)).clamp(ms(1), most);
        ticks::pass(nap);
        ticks::ring(&mut self.world.stage.app);
        self.world.stage.listen()?;
        let mut devices = self.devices.borrow_mut();
        let now = ticks::now();
        let mut there: Vec<_> = devices
            .coming
            .extract_if(|_, (at, ..)| *at <= now)
            .collect();
        there.sort_by_key(|(crtc, _)| *crtc);
        for (crtc, (_, picture, plain)) in there {
            devices.showing.insert(picture.on, picture);
            devices.arrived.insert(crtc, plain);
            self.news.push(Happening::Shown(crtc));
        }
        Ok(())
    }

    /// Go on for this long, or until it ends.
    fn try_for(&mut self, time: Duration) -> Result<()> {
        let end = ticks::now() + time;
        while !self.over && ticks::now() < end {
            self.turn(end - ticks::now())?;
        }
        Ok(())
    }

    fn pass(&mut self, time: Duration) {
        self.try_for(time).unwrap();
    }

    fn until(&mut self, what: &str, is: impl Fn(&Session) -> bool) {
        let end = ticks::now() + LONG;
        while !is(self) {
            assert!(ticks::now() < end, "waited {LONG:?} for {what}");
            self.turn(LONG).unwrap();
        }
    }

    /// Do some steps that take no time.
    fn steps(&mut self, steps: &str) {
        let before = ticks::now();
        self.world.steps(steps);
        assert_eq!(ticks::now(), before, "the session did not go on meanwhile");
    }

    fn hear(&mut self, happening: Happening) {
        self.news.push(happening);
    }

    fn key(&mut self, code: u32, pressed: bool) {
        self.hear(Happening::Key { code, pressed });
    }

    /// Press these together.
    fn chord(&mut self, codes: &[u32]) {
        codes.iter().for_each(|code| self.key(*code, true));
        codes.iter().rev().for_each(|code| self.key(*code, false));
    }

    fn plug(&mut self, displays: &[&'static str]) {
        let all = displays.iter().map(|name| (*name, size(name)));
        self.devices().plugged = all.collect();
        self.hear(Happening::Plugged);
    }

    /// Switch to another terminal, or back.
    fn has_screens(&mut self, ours: bool) {
        self.hear(Happening::Active(ours));
    }

    /// Type the password, and wait for what comes of it.
    fn unlock(&mut self) {
        self.steps(&format!("type {WORD}"));
        self.chord(&[ENTER]);
    }

    fn locked(&self) -> bool {
        self.world.stage.app.locked()
    }

    /// What was handed over since the last time.
    fn pictures(&self) -> Vec<Picture> {
        std::mem::take(&mut self.devices().pictures)
    }

    /// Whatever else the devices were told since the last time.
    fn told(&self) -> Vec<String> {
        std::mem::take(&mut self.devices().told)
    }

    /// The display you look through, by the last picture for it.
    fn main(&self) -> &'static str {
        let devices = self.devices();
        let last = devices.pictures.iter().rfind(|picture| picture.is_view());
        last.expect("no picture of it").on
    }

    fn others(&self) -> usize {
        self.world.stage.app.displays.ids().len()
    }
}

/// So that they can be told apart.
fn size(name: &str) -> (i32, i32) {
    match name {
        LAPTOP => (990, 630),
        LEFT => (656, 416),
        _ => (800, 500),
    }
}

fn on(pictures: &[Picture], name: &str) -> usize {
    pictures.iter().filter(|picture| picture.on == name).count()
}

/// Nothing of ours goes to the screens meanwhile, nothing you type there comes here, and
/// then every screen is drawn anew, whatever was left on it.
#[test]
fn another_terminal_has_the_screens_to_itself() {
    alone(|| {
        let mut session = Session::open(World::at_home(), &[LAPTOP, LEFT]);
        session.chord(&[CTRL, ALT, F2]);
        // You are on your way, and let go of this key over there.
        session.key(W, true);
        session.pass(ms(100));
        assert!(session.told().contains(&"terminal 2".to_owned()));
        assert!(session.world.stage.app.held.walking());

        session.has_screens(false);
        session.pass(ms(50));
        assert_eq!(session.told(), ["let go", "pause"]);
        assert!(!session.world.stage.app.held.walking());
        let camera = session.world.stage.app.camera;
        session.pictures();
        session.key(W, true);
        session.hear(Happening::Touched(Event::Motion { x: 300.0, y: 0.0 }));
        session.plug(&[LAPTOP, LEFT, RIGHT]);
        session.pass(ms(3000));
        assert!(session.pictures().is_empty());
        assert_eq!(session.told(), [""; 0]);
        assert!(session.world.stage.app.camera == camera);
        assert!(!session.world.stage.app.attended());
        assert_eq!(session.others(), 1, "it looks once it is back");

        session.has_screens(true);
        session.pass(ms(60));
        assert_eq!(session.told(), ["take back", "activate"]);
        let pictures = session.pictures();
        for name in [LAPTOP, LEFT, RIGHT] {
            assert!(on(&pictures, name) > 0, "nothing on {name}");
        }
        assert!(session.world.stage.app.attended());
        assert_eq!(session.others(), 2);

        // Also if nothing else is new.
        session.has_screens(false);
        session.pass(ms(1000));
        session.pictures();
        session.has_screens(true);
        session.pass(ms(60));
        let pictures = session.pictures();
        for name in [LAPTOP, LEFT, RIGHT] {
            assert!(on(&pictures, name) > 0, "nothing on {name}");
        }
    });
}

/// Or nobody could get out any more.
#[test]
fn without_input_devices_it_ends() {
    alone(|| {
        let mut session = Session::open(World::at_home(), &[LAPTOP]);
        session.devices().broken = true;
        session.has_screens(false);
        session.pass(ms(100));
        session.has_screens(true);
        let error = session.try_for(ms(100)).unwrap_err();
        assert!(error.to_string().contains("did not come back"), "{error:#}");
    });
}

/// Another takes over when the one you look through goes, until that is back. Without any
/// the world waits.
#[test]
fn displays_come_and_go() {
    alone(|| {
        let mut session = Session::open(World::at_home(), &[LAPTOP]);
        assert_eq!((session.main(), session.others()), (LAPTOP, 0));
        for (plugged, main) in [
            (&[LAPTOP, LEFT][..], LAPTOP),
            (&[LAPTOP, LEFT, RIGHT], LAPTOP),
            (&[LEFT, RIGHT], LEFT),
            (&[RIGHT], RIGHT),
            // It stays until the first one is back.
            (&[LEFT, RIGHT], RIGHT),
            (&[LAPTOP, LEFT, RIGHT], LAPTOP),
            (&[LAPTOP], LAPTOP),
            (&[], ""),
            (&[LEFT], LEFT),
            (&[], ""),
            (&[LAPTOP, LEFT], LAPTOP),
        ] {
            session.pictures();
            session.plug(plugged);
            session.pass(ms(1500));
            let pictures = session.devices().pictures.clone();
            if plugged.is_empty() {
                assert!(pictures.is_empty());
                assert_eq!(session.others(), 0);
                continue;
            }
            assert_eq!(session.others(), plugged.len() - 1, "{plugged:?}");
            // The world follows its size.
            assert_eq!(session.world.stage.app.view, size(main), "{plugged:?}");
            if on(&pictures, main) > 0 {
                assert_eq!(session.main(), main, "{plugged:?}");
            }
            let devices = session.devices();
            for name in plugged {
                let showing = devices.showing.get(name);
                let is_main = showing.expect("never lit").is_view();
                assert_eq!(is_main, *name == main, "{name} of {plugged:?}");
            }
        }
    });
}

/// The same display with more pixels is lit anew.
#[test]
fn a_display_can_change_its_size() {
    alone(|| {
        let mut session = Session::open(World::at_home(), &[LAPTOP, LEFT]);
        session.devices().plugged[1].1 = (1312, 832);
        session.hear(Happening::Plugged);
        session.pass(ms(1000));
        assert_eq!(session.others(), 1);
        let devices = session.devices();
        let Drawn::Display(show) = &*devices.showing[LEFT].drawn else {
            panic!("you look through {LAPTOP}");
        };
        assert_eq!(show.size, (1312, 832));
    });
}

/// Nobody sees the display of a laptop that is shut, unless it has no other.
#[test]
fn a_shut_laptop_shows_you_another_display() {
    alone(|| {
        let mut session = Session::open(World::at_home(), &[LAPTOP, LEFT]);
        for (shut, main, others) in [(true, LEFT, 0), (false, LAPTOP, 1)] {
            session.pictures();
            session.hear(Happening::Lid { shut });
            session.pass(ms(1000));
            assert_eq!((session.main(), session.others()), (main, others));
            assert!(!shut || on(&session.pictures(), LAPTOP) == 0);
        }
        session.plug(&[LAPTOP]);
        session.hear(Happening::Lid { shut: true });
        session.pass(ms(1000));
        assert_eq!(session.main(), LAPTOP);
    });
}

/// The computer waits until each screen shows that, and not just has it on the way.
#[test]
fn it_goes_dark_before_a_suspend() {
    alone(|| {
        for (restless, slow) in [(false, LAPTOP), (true, LEFT)] {
            let mut session = Session::open(World::at_home(), &[LAPTOP, LEFT]);
            // The other one is dark long before, and it goes round meanwhile.
            session.devices().slow = Some((slow, ms(300)));
            if restless {
                session.steps("power restless");
            }
            let lit = |session: &Session| {
                let devices = session.devices();
                let mut all = devices.showing.values();
                all.any(|picture| !picture.drawn.is_plain())
            };
            assert!(lit(&session));
            session.steps("power lid");
            session.told();
            session.until("the computer to hear", |session| {
                let ready = session.world.told() == "ready";
                assert!(!ready || !lit(session), "one is not dark");
                ready
            });
            session.devices().slow = None;
            session.pictures();
            session.told();
            if !restless {
                session.devices().suspended += Duration::from_secs(3600);
            }
            // A picture from before may still be on its slow way.
            session.pass(ms(1000));
            // If it never slept, nobody knows what the card has been through.
            let anew = session.told().contains(&"reset".to_owned());
            assert_eq!(anew, restless);
            let pictures = session.pictures();
            assert!(on(&pictures, LAPTOP) > 0, "the clock is there");
            assert!(!restless || on(&pictures, LEFT) > 0);
            assert!(pictures.iter().all(|picture| picture.drawn.is_plain()));
            assert!(session.world.shows_alarm_clock());
            // And all of it is back once you are up.
            session.chord(&[ENTER]);
            session.steps("type x");
            session.chord(&[ENTER]);
            session.pass(ms(6000));
            let devices = session.devices();
            for name in [LAPTOP, LEFT] {
                assert!(!devices.showing[name].drawn.is_plain(), "{name} is dark");
            }
        }
    });
}

/// A screen that does not go dark is switched off, just before logind would wait no more.
#[test]
fn a_stuck_screen_is_switched_off_before_a_suspend() {
    alone(|| {
        for stuck in [LAPTOP, LEFT] {
            let mut session = Session::open(World::at_home(), &[LAPTOP, LEFT]);
            session.devices().stuck.insert(stuck);
            session.steps("power lid");
            session.told();
            session.pass(ms(3900));
            assert_eq!(session.world.told(), "", "{stuck}");
            session.pictures();
            session.pass(ms(200));
            assert_eq!(session.world.told(), "ready", "{stuck}");
            let told = session.told();
            let cleared = told.iter().filter(|told| told.starts_with("clear"));
            assert_eq!(cleared.collect::<Vec<_>>(), [&format!("clear {stuck}")]);
            // It is lit again after.
            session.devices().stuck.clear();
            session.devices().suspended += Duration::from_secs(60);
            session.pass(ms(1500));
            assert!(on(&session.pictures(), stuck) > 0, "{stuck}");
        }
    });
}

/// There is nothing of ours to see on another terminal, so nobody has to wait.
#[test]
fn from_another_terminal_it_sleeps_at_once() {
    alone(|| {
        let mut session = Session::open(World::at_home(), &[LAPTOP]);
        session.has_screens(false);
        session.pass(ms(100));
        session.steps("power lid");
        session.pass(ms(100));
        assert_eq!(session.world.told(), "ready");
    });
}

/// logind may not be there to say so.
#[test]
fn a_suspend_without_a_word_locks() {
    alone(|| {
        let mut session = Session::open(World::at_home().locked(), &[LAPTOP]);
        session.devices().suspended += ms(900);
        session.pass(ms(100));
        assert!(!session.locked(), "the clocks are never quite the same");
        session.devices().suspended += ms(1100);
        session.pass(ms(100));
        assert!(session.locked());
    });
}

/// A home with something in it that nobody else may see: files, coffee, and an app on
/// the second display that goes on drawing, and that you type in.
fn live_in(session: &mut Session) {
    session.world.stage.troupe.manner.draws = true;
    session.steps("key t 0");
    session.until("a window", |s| s.world.stage.app.windows_shown() == 1);
    session.pass(ms(900));
    session.world.look_at(Target::Display(2));
    // It is in your hands. Put it there, and then type in it.
    session.steps("click");
    session.pass(ms(900));
    session.steps("click; coffee 1");
    session.pass(ms(700));
    let show = session.devices().showing[LEFT].drawn.clone();
    let Drawn::Display(show) = &*show else {
        panic!("you look through it");
    };
    assert!(!show.sheets.is_empty(), "the app is not there");
    assert!(session.world.stage.app.focus.on().is_some());
}

/// Whatever happens to the screens, each picture that one of them is handed is the same as
/// if there was nothing in your home.
#[test]
fn while_locked_no_screen_has_anything_of_the_room() {
    type Deed = fn(&mut Session);
    let deeds: [(&str, Deed); 10] = [
        ("nothing", |_| {}),
        ("another terminal", |session| {
            session.has_screens(false);
            session.pass(ms(700));
            session.has_screens(true);
        }),
        ("another display", |s| s.plug(&[LAPTOP, LEFT, RIGHT])),
        ("none but the first", |s| s.plug(&[LAPTOP])),
        // It was one of the others before.
        ("without the first", |s| s.plug(&[LEFT])),
        ("none for a while", |session| {
            session.plug(&[]);
            session.pass(ms(700));
            session.plug(&[LAPTOP, LEFT]);
        }),
        ("another size", |session| {
            session.devices().plugged[0].1 = (1200, 800);
            session.hear(Happening::Plugged);
        }),
        ("the lid", |session| {
            session.hear(Happening::Lid { shut: true });
            session.pass(ms(700));
            session.hear(Happening::Lid { shut: false });
        }),
        ("a suspend", |session| {
            session.steps("power lid");
            session.pass(ms(300));
            session.devices().suspended += Duration::from_secs(60);
        }),
        ("a suspend that failed", |session| {
            session.steps("power restless; power lid");
        }),
    ];
    alone(|| {
        each(&deeds, |(name, deed)| {
            let pictures = [false, true].map(|full| {
                let mut session = Session::open(World::at_home().locked(), &[LAPTOP, LEFT]);
                if full {
                    live_in(&mut session);
                }
                session.steps("lock now");
                assert!(session.locked());
                session.pictures();
                session.pass(ms(1000));
                deed(&mut session);
                session.pass(ms(1000));
                // A key brings up the clock, and that is all.
                session.chord(&[W]);
                session.pass(ms(1000));
                assert!(session.locked(), "{name}");
                let pictures = session.pictures();
                assert!(!pictures.is_empty());
                for picture in &pictures {
                    assert!(picture.drawn.is_plain(), "{name}: {picture:?}");
                }
                pictures
            });
            let [empty, full] = pictures;
            for on in [LAPTOP, LEFT, RIGHT] {
                // An app that goes on drawing may have the same picture sent again.
                let seen = |all: &[Picture]| {
                    let all = all.iter().filter(|picture| picture.on == on);
                    let mut seen: Vec<_> = all.map(|picture| picture.drawn.clone()).collect();
                    seen.dedup();
                    seen
                };
                assert!(seen(&empty) == seen(&full), "{name}: {on}");
            }
        });
    });
}

/// Ctrl+Alt+Backspace, whatever state things are in, but not for whoever finds the
/// computer locked. They can still go to another terminal.
#[test]
fn it_quits_at_once_unless_it_is_locked() {
    alone(|| {
        let mut session = Session::open(World::at_home().locked(), &[LAPTOP]);
        session.steps("lock now");
        session.chord(&[CTRL, ALT, BACKSPACE]);
        session.chord(&[CTRL, ALT, F2]);
        session.pass(ms(1000));
        assert!(!session.over && session.locked());
        assert!(session.told().contains(&"terminal 2".to_owned()));
        session.has_screens(false);
        session.pass(ms(500));
        session.has_screens(true);
        session.chord(&[CTRL, ALT, BACKSPACE]);
        session.pass(ms(500));
        assert!(!session.over && session.locked());

        session.unlock();
        session.until("the door", |session| !session.locked());
        session.chord(&[CTRL, ALT, BACKSPACE]);
        session.pass(ms(100));
        assert!(session.over);

        // One that pretends keeps nobody in.
        let mut session = Session::open(World::at_home(), &[LAPTOP]);
        session.steps("lock now");
        session.chord(&[CTRL, ALT, BACKSPACE]);
        session.pass(ms(100));
        assert!(session.over);
    });
}

/// `--quit-after`. Locked it waits, as there may be a shell behind it.
#[test]
fn it_quits_by_itself_once_you_are_in() {
    alone(|| {
        let after = Some(ms(3000));
        let mut session = Session::open_for(World::at_home(), &[LAPTOP], after);
        session.pass(ms(2300));
        assert!(!session.over);
        session.pass(ms(200));
        assert!(session.over);

        let setting = World::at_home().locked();
        let mut session = Session::open_for(setting, &[LAPTOP], after);
        session.steps("lock now");
        session.pass(ms(10_000));
        assert!(!session.over);
        session.unlock();
        session.pass(ms(3000));
        assert!(session.over);
    });
}

#[test]
fn logging_out_ends_it() {
    alone(|| {
        let mut session = Session::open(World::at_home(), &[LAPTOP]);
        session.world.click_on(Target::FrontDoor);
        session.pass(ms(10_000));
        assert!(session.over && session.world.logged_out());
    });
}

/// Nobody is left with a black screen for good, but one of several may be.
#[test]
fn a_screen_that_takes_no_pictures_ends_it_if_you_look_through_it() {
    alone(|| {
        let mut session = Session::open(World::at_home(), &[LAPTOP, LEFT]);
        session.devices().refuse.insert(LEFT);
        session.plug(&[LAPTOP]);
        session.pass(ms(100));
        session.plug(&[LAPTOP, LEFT]);
        let began = ticks::now();
        session.pass(ms(9500));
        let times = |from, to| {
            let devices = session.devices();
            let when = devices.refused.iter().map(|(_, at)| *at - began);
            when.filter(|at| (ms(from)..ms(to)).contains(at)).count()
        };
        // Often at first, and then now and then.
        let (often, seldom) = (times(0, 4000), times(6000, 9500));
        assert!((40..=90).contains(&often), "{often}");
        assert!((3..=4).contains(&seldom), "{seldom}");
        session.pictures();
        session.devices().refuse.clear();
        session.pass(ms(1100));
        assert!(on(&session.pictures(), LEFT) > 0);

        session.devices().refuse.insert(LAPTOP);
        session.world.stage.app.stale = true;
        session.pass(ms(4800));
        let error = session.try_for(ms(1300)).unwrap_err();
        assert!(error.to_string().contains("takes no pictures"), "{error:#}");
    });
}

/// The card does not always say that a picture is there.
#[test]
fn a_lost_picture_is_given_up() {
    alone(|| {
        let mut session = Session::open(World::at_home(), &[LAPTOP]);
        session.devices().stuck.insert(LAPTOP);
        session.pictures();
        session.world.stage.app.stale = true;
        session.pass(ms(900));
        assert_eq!(session.pictures().len(), 1);
        session.world.stage.app.stale = true;
        session.devices().stuck.clear();
        session.pass(ms(200));
        assert!(!session.pictures().is_empty());
    });
}

/// While you walk they must not, or you could not look around with a key held down.
#[test]
fn touchpads_rest_only_while_you_type() {
    alone(|| {
        let mut session = Session::open(World::at_home(), &[LAPTOP, LEFT]);
        assert_eq!(session.told(), ["rest false"]);
        session.hear(Happening::Touchpad);
        session.pass(ms(100));
        assert_eq!(
            session.told(),
            ["rest false"],
            "so that the new one hears it"
        );
        live_in(&mut session);
        assert_eq!(session.told(), ["rest true"]);
    });
}
