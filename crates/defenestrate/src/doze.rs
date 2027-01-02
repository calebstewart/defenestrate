//! Falling asleep, because you did nothing for a while or because you chose to,
//! and the alarm clock that wakes you.
//!
//! Asleep you are as far away as on the porch: see `App::outside`. The clock rings for
//! what would open the lock there: see `guard.rs`.
//!
//! If the world was given a computer (see `power.rs`), that is suspended meanwhile.
//! Every suspend goes through `App::before_sleep` first, whoever asked for it.

use crate::{
    app::{App, Subject},
    guard::Lock,
    home::Rest,
    lock::{Back, Stage},
    power::{self, Deed, Leave},
    render::{
        Contents, clock as draw, cozy,
        mesh::{Colour, Mesh},
    },
    sound::{Noise, passed},
    ticks,
};
use anyhow::{Context as _, Result};
use defenestrate_world::{
    camera::Camera,
    doze::{
        CLOSING, CLUNK, CLUNKING, COCKED, GLOWING, JARRED, NODDING, RINGING, RISING, UP, WARNED,
        Winding, closing, clunking, jarred, nodding, ringing, rising,
    },
    room::Room,
    scan::Listing,
};
use smithay::{
    input::keyboard::Keysym,
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    wayland::compositor::get_parent,
};
use std::{
    str::FromStr,
    time::{Duration, Instant},
};

const KEY_ESC: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const KEY_ENTER: u32 = 28;
const KEY_SPACE: u32 = 57;
const KEY_KEYPAD_ENTER: u32 = 96;

/// The dark behind your eyelids.
pub const DARK: u32 = 0x080614;
/// How long the clock stays once you leave it alone.
const SHOWN: Duration = Duration::from_secs(20);
/// When you snore after falling asleep, and after a wrong password.
const SNORES: [f32; 2] = [1.5, 3.3];
const SNORE: f32 = 0.5;
/// How long after you chose to sleep the computer does too: once you have snored.
const SNORED: Duration = Duration::from_millis(4200);
/// How long to wait before asking again whether it may do so by itself.
const AGAIN: Duration = Duration::from_secs(60);
/// How long the computer has to begin with it.
const SLOW: Duration = Duration::from_secs(10);
/// How long to wait before a suspend for a screen that does not go dark. logind waits
/// five seconds, unless it was told otherwise.
const BLIND: Duration = Duration::from_secs(4);
/// How long the clock may take over a password before it says so.
const PONDERING: f32 = 0.5;
/// How many seconds the clock says why the computer did not sleep.
const EXCUSED: f32 = 4.0;

/// How long you can do nothing before you nod off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct After(pub Option<Duration>);

impl FromStr for After {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<After> {
        if text == "never" {
            return Ok(After(None));
        }
        let wanted = "expected a time such as 90s, 5m or 1h, or never";
        let unit = text.chars().last().context(wanted)?;
        let seconds = match unit {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            _ => anyhow::bail!(wanted),
        };
        let count: u32 = text[..text.len() - 1].parse().context(wanted)?;
        anyhow::ensure!(count > 0, wanted);
        Ok(After(Some(Duration::from_secs(u64::from(count) * seconds))))
    }
}

pub struct Doze {
    after: Option<Duration>,
    /// How long after that the computer is suspended, on battery.
    suspend_after: Option<Duration>,
    leaving: Option<Leaving>,
    /// A suspend came to nothing, and the screens may not have survived that.
    pub shaken: bool,
    /// Since when you have done nothing.
    rested: Instant,
    eyes: Eyes,
    /// Whether you are at this desktop at all, and not at the one around it.
    present: bool,
    /// What asks to keep the screen on.
    awake: Vec<WlSurface>,
}

/// The computer is about to be suspended, and waits for us.
struct Leaving {
    since: Instant,
    /// There has been a picture since, with nothing of the room in it.
    drawn: bool,
}

#[derive(Clone, Copy)]
enum Eyes {
    Open,
    /// They fall shut, unless something happens.
    Nodding(Instant),
    /// You are closing them to sleep.
    Closing(Instant),
    /// They fly open, from as far as they were.
    Opening(f32, Instant),
}

impl Doze {
    pub fn new(after: Option<Duration>, suspend_after: Option<Duration>) -> Doze {
        Doze {
            after,
            suspend_after,
            leaving: None,
            shaken: false,
            rested: ticks::now(),
            eyes: Eyes::Open,
            present: true,
            awake: Vec::new(),
        }
    }

    /// Whether you ever do by yourself.
    pub fn nods_off(&self) -> bool {
        self.after.is_some()
    }

    /// Whether the computer waits for us before it is suspended.
    pub fn leaving(&self) -> bool {
        self.leaving.is_some()
    }

    /// There is a new picture, with nothing of the room in it.
    pub fn drawn(&mut self) {
        if let Some(leaving) = &mut self.leaving {
            leaving.drawn = true;
        }
    }

    /// Whether the computer waits for that picture to get to the screens.
    pub fn darkened(&self) -> bool {
        self.leaving.as_ref().is_some_and(|leaving| leaving.drawn)
    }

    /// Whether it cannot wait any longer.
    pub fn overdue(&self) -> bool {
        let leaving = self.leaving.as_ref();
        leaving.is_some_and(|leaving| ticks::since(leaving.since) >= BLIND)
    }

    /// How open your eyes are, if not all the way.
    pub fn lids(&self) -> Option<f32> {
        match self.eyes {
            Eyes::Open => None,
            Eyes::Nodding(since) => Some(nodding(ticks::since(since).as_secs_f32())),
            Eyes::Closing(since) => Some(closing(ticks::since(since).as_secs_f32())),
            Eyes::Opening(from, since) => Some(jarred(from, ticks::since(since).as_secs_f32())),
        }
    }

    /// Whether you want to sleep and are nearly there.
    pub fn closing(&self) -> bool {
        matches!(self.eyes, Eyes::Closing(_))
    }

    /// For how many seconds you have nodded off.
    pub fn nodding_for(&self) -> Option<f32> {
        match self.eyes {
            Eyes::Nodding(since) => Some(ticks::since(since).as_secs_f32()),
            _ => None,
        }
    }

    /// What to say while you nod off, if anything: nothing else is said then.
    pub fn warning(&self) -> Option<Option<&'static str>> {
        match self.eyes {
            Eyes::Nodding(since) => {
                let late = ticks::since(since).as_secs_f32() >= WARNED;
                Some(late.then_some("Nodding off. Move to stay awake"))
            }
            Eyes::Closing(_) => Some(None),
            _ => None,
        }
    }

    pub fn open(&mut self, from: f32) {
        self.eyes = Eyes::Opening(from, ticks::now());
        self.rested = ticks::now();
    }

    /// An app wants the screen to stay on for this surface, or no longer.
    pub fn keep_awake(&mut self, surface: WlSurface, on: bool) {
        self.awake.retain(|other| *other != surface);
        if on {
            self.awake.push(surface);
        }
    }
}

/// Asleep: what became of you, and of the clock.
pub struct Slumber {
    /// You lay down yourself, and get up there.
    pub in_bed: bool,
    part: Part,
    key: Winding,
    /// Seconds since the clock came out of the dark, if it has, and when it was
    /// last touched.
    clock: Option<(f32, Instant)>,
    /// You chose to sleep, and the computer has yet to.
    tired: bool,
    /// Since when nothing was touched.
    left_alone: Instant,
    asked: Asked,
    /// Why the computer did not sleep, until the clock has said so.
    excuse: Option<String>,
}

/// How far we are with suspending the computer.
enum Asked {
    /// Not before this, if there is a reason to wait.
    Not(Option<Instant>),
    /// Whether it may, since then.
    Whether(Instant),
    /// To do it, since then.
    To(Instant),
}

enum Part {
    /// For this many seconds.
    Asleep(f32),
    /// The hammer is held back until we know whether that is the password.
    Checking(f32),
    /// That does not wake you.
    Clunking(f32),
    Ringing(f32),
    /// Your eyes open, and you get up.
    Rising(f32),
}

impl Slumber {
    fn new(in_bed: bool) -> Slumber {
        Slumber {
            tired: false,
            left_alone: ticks::now(),
            asked: Asked::Not(None),
            excuse: None,
            in_bed,
            part: Part::Asleep(0.0),
            key: Winding::default(),
            clock: None,
        }
    }

    pub fn moving(&self) -> bool {
        match self.part {
            Part::Asleep(time) => {
                time <= SNORES[1]
                    || self.key.moving()
                    || self.clock.is_some_and(|(time, _)| {
                        time < GLOWING || (self.excuse.is_some() && time < EXCUSED)
                    })
            }
            _ => true,
        }
    }

    /// Bring the clock out of the dark, or keep it there.
    fn touch(&mut self) {
        let time = self.clock.map_or(0.0, |(time, _)| time);
        self.clock = Some((time, ticks::now()));
        self.left_alone = ticks::now();
    }

    /// Into the dark again. What was typed has to go too.
    fn hide(&mut self) {
        if self.clock.take().is_some_and(|(time, _)| time >= EXCUSED) {
            self.excuse = None;
        }
        self.key.cock(false);
    }

    /// Whether you lie there in the dark, and nothing is going on.
    fn sound(&self) -> bool {
        matches!(self.part, Part::Asleep(_)) && self.clock.is_none()
    }

    /// The computer stays awake, and this is why.
    fn wide_awake(&mut self, why: String) {
        tracing::info!("not suspended: {why}");
        self.excuse = Some(why);
        self.tired = false;
        self.asked = Asked::Not(None);
        self.left_alone = ticks::now();
    }

    /// Whether the clock has yet to find out if that is the password.
    pub fn waiting(&self) -> bool {
        matches!(self.part, Part::Checking(_))
    }

    /// It has.
    pub fn told(&mut self, right: bool) {
        self.touch();
        self.key.cock(false);
        self.part = if right {
            Part::Ringing(0.0)
        } else {
            // From where the hammer is.
            Part::Clunking(COCKED)
        };
    }

    /// Whether the clock has rung, so that you may get up.
    pub fn rung(&self) -> bool {
        matches!(self.part, Part::Ringing(_) | Part::Rising(_))
    }

    /// A key went down, which stands for this symbol. True if the lock has to be
    /// checked.
    pub fn key(&mut self, code: u32, key: Option<Keysym>, lock: &mut Lock) -> bool {
        match self.part {
            Part::Asleep(_) => {}
            // The next try does not have to wait for the last one to end.
            Part::Clunking(_) if lock.types(key) => {
                self.touch();
                self.part = Part::Asleep(SNORES[1] + 1.0);
                self.key.wind(false);
                self.key.cock(true);
                return false;
            }
            _ => return false,
        }
        let dark = self.clock.is_none();
        self.touch();
        match code {
            // People reach for these to wake a screen.
            KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE if dark => {}
            KEY_ENTER | KEY_KEYPAD_ENTER => {
                if lock.count() == 0 {
                    self.part = Part::Clunking(0.0);
                } else if lock.real() {
                    self.part = Part::Checking(0.0);
                    return true;
                } else {
                    self.part = Part::Ringing(0.0);
                }
                lock.forget();
                self.key.cock(false);
            }
            KEY_ESC => {
                lock.forget();
                self.key.cock(false);
            }
            KEY_BACKSPACE => {
                let before = lock.count();
                lock.pop();
                if lock.count() < before {
                    self.key.wind(true);
                    self.key.cock(lock.count() > 0);
                }
            }
            _ if lock.types(key) => {
                self.key.wind(false);
                self.key.cock(true);
            }
            _ => {}
        }
        false
    }

    /// The rest of the sounds, and what happens by itself. True once you are up.
    pub fn advance(&mut self, dt: f32, play: impl Fn(Noise), stop: impl Fn(Noise)) -> bool {
        self.key.advance(dt);
        if let Some((time, _)) = &mut self.clock {
            *time += dt;
        }
        let (Part::Asleep(time)
        | Part::Checking(time)
        | Part::Clunking(time)
        | Part::Ringing(time)
        | Part::Rising(time)) = &mut self.part;
        *time += dt;
        let time = *time;
        let now = |at| passed(time, dt, at);
        match self.part {
            Part::Asleep(_) => {
                if now(f32::EPSILON) && !self.in_bed {
                    play(Noise::IntoBed);
                }
                if SNORES.into_iter().any(now) {
                    play(Noise::Snore);
                }
            }
            Part::Checking(_) => {}
            Part::Clunking(_) => {
                if now(CLUNK) {
                    play(Noise::Clunk);
                }
                if now(SNORE) {
                    play(Noise::Snore);
                }
                if time >= CLUNKING {
                    // You have snored enough already.
                    self.part = Part::Asleep(SNORES[1] + 1.0);
                }
            }
            Part::Ringing(_) => {
                if now(f32::EPSILON) {
                    stop(Noise::Snore);
                    play(Noise::Alarm);
                }
                if time >= RINGING {
                    stop(Noise::Alarm);
                    self.part = Part::Rising(0.0);
                }
            }
            Part::Rising(_) => {
                if now(UP) {
                    play(Noise::Bed);
                    if self.in_bed {
                        play(Noise::Waking);
                    }
                }
                return time >= RISING;
            }
        }
        false
    }

    /// Whether you are getting up.
    pub fn rising(&self) -> bool {
        matches!(self.part, Part::Rising(_))
    }

    /// How far you are up, if you see the bedroom again.
    fn up(&self) -> Option<f32> {
        match self.part {
            Part::Rising(time) => Some(rising(time).1),
            _ => None,
        }
    }
}

/// The bedroom in anybody's home, with nothing of yours in it.
pub struct Bedroom(Room);

impl Bedroom {
    pub fn new() -> Bedroom {
        Bedroom(Room::new(&Listing {
            path: "/".into(),
            entries: Vec::new(),
            crowded_above: false,
            home: true,
        }))
    }

    fn view(&self, up: f32) -> Option<Camera> {
        Some(self.0.home.as_ref()?.sitting_up(up))
    }
}

impl App {
    /// Whether something keeps you from nodding off.
    fn busy(&self) -> bool {
        self.trip.is_some()
            || self.ending()
            || self.asleep()
            || self.trash.busy()
            || (self.walking() && self.held.walking())
            || !self.doze.present
            || self.kept_awake()
            || self.coffee.works()
    }

    /// Whether an app you could be looking at asks to keep the screen on.
    fn kept_awake(&self) -> bool {
        self.doze.awake.iter().any(|surface| {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            let mut windows = self.windows.iter();
            let window = windows.find(|w| *w.toplevel().wl_surface() == root);
            window.filter(|w| w.picture.is_some()).is_some_and(|w| {
                self.display_of(w).is_some() || (w.room == self.room.id && !self.put_away(w))
            })
        })
    }

    /// Whether you have the desktop around this one to yourself here.
    pub fn attend(&mut self, present: bool) {
        self.doze.present = present;
    }

    /// Whether you are at this desktop, and not at the one around it.
    pub fn attended(&self) -> bool {
        self.doze.present
    }

    /// See whether it is time to nod off, or to sleep, and what there is to hear.
    /// This goes by the clock and not by pictures, as nobody may be asking for any.
    pub fn doze(&mut self) {
        self.watch_eyes();
        self.mind_plug();
        self.mind_slip();
        self.mind_tag();
        self.listen();
        self.listen_to_sky();
    }

    fn watch_eyes(&mut self) {
        let now = ticks::now();
        self.doze.awake.retain(Resource::is_alive);
        if self.coffee.wears_off() {
            self.doze.rested = now;
            self.stale = true;
            if !self.outside() {
                self.notice("Your coffee has worn off");
            }
        }
        if self.outside() {
            self.doze.rested = now;
            if let Some(Stage::Asleep(slumber)) = &mut self.porch.stage
                && matches!(slumber.part, Part::Asleep(_))
                && (slumber.clock).is_some_and(|(_, touched)| ticks::since(touched) >= SHOWN)
            {
                slumber.hide();
                self.forget_typed();
                self.stale = true;
            }
            // Nobody is to find the door with half a password in it.
            if matches!(self.porch.stage, Some(Stage::Locked { .. }))
                && self.porch.lock.abandoned(SHOWN)
            {
                self.forget_typed();
            }
            self.drift_off();
            return;
        }
        if self.busy() {
            self.doze.rested = now;
        }
        match self.doze.eyes {
            Eyes::Open => {
                let after = self.doze.after;
                if after.is_some_and(|after| ticks::since(self.doze.rested) >= after) {
                    self.nod(Duration::ZERO);
                }
            }
            Eyes::Nodding(_) if self.busy() => self.jar(),
            Eyes::Nodding(since) if ticks::since(since).as_secs_f32() >= NODDING => {
                let in_bed = self.focus.on() == Some(&Subject::Bed);
                let fell = self.fall_off_ladder();
                self.fall_asleep(in_bed);
                if fell {
                    // Or it would be hushed with the rest.
                    self.sounds.play(Noise::Clatter);
                }
            }
            Eyes::Closing(since) if ticks::since(since).as_secs_f32() >= CLOSING => {
                self.fall_asleep(true);
                if let Some(slumber) = self.slumber() {
                    slumber.tired = true;
                }
            }
            Eyes::Opening(_, since) if ticks::since(since).as_secs_f32() >= JARRED => {
                self.doze.eyes = Eyes::Open;
                self.stale = true;
            }
            _ => {}
        }
    }

    /// Begin to nod off, as if that was this long ago.
    pub fn nod(&mut self, ago: Duration) {
        if self.outside() || self.asleep() || self.ending() {
            return;
        }
        let now = ticks::now();
        self.doze.eyes = Eyes::Nodding(now.checked_sub(ago).unwrap_or(now));
        self.stale = true;
    }

    /// Something was touched. True if that did no more than wake you.
    pub fn stirred(&mut self) -> bool {
        self.doze.rested = ticks::now();
        let nodding = matches!(self.doze.eyes, Eyes::Nodding(_));
        if nodding {
            self.jar();
        }
        nodding
    }

    /// The same for what is not a key. In your sleep it brings up the clock.
    pub fn nudged(&mut self) -> bool {
        if let Some(Stage::Asleep(slumber)) = &mut self.porch.stage {
            slumber.touch();
            self.stale = true;
        }
        self.stirred()
    }

    /// Your eyes fly open.
    fn jar(&mut self) {
        let from = self.doze.lids().unwrap_or(1.0);
        self.doze.open(from);
        self.stale = true;
    }

    /// You have chosen to sleep. Until your eyes are shut you can still get up.
    pub fn close_eyes(&mut self) {
        self.doze.eyes = Eyes::Closing(ticks::now());
        self.stale = true;
    }

    pub fn stay_up(&mut self) {
        if self.doze.closing() {
            self.jar();
            self.release();
        }
    }

    /// Wipe what was typed at the door or to the clock.
    pub fn forget_typed(&mut self) {
        self.porch.lock.forget();
        if let Some(slumber) = self.slumber() {
            slumber.key.cock(slumber.waiting());
        }
    }

    fn fall_asleep(&mut self, in_bed: bool) {
        self.doze.eyes = Eyes::Open;
        self.go_out(Stage::Asleep(Slumber::new(in_bed)));
    }

    fn slumber(&mut self) -> Option<&mut Slumber> {
        match &mut self.porch.stage {
            Some(Stage::Asleep(slumber)) => Some(slumber),
            _ => None,
        }
    }

    /// See whether it is time to suspend the computer.
    fn drift_off(&mut self) {
        // Files on their way are a reason to wait, and so is somebody at another
        // terminal.
        let wait = !self.doze.present || self.unfinished().is_some();
        let (real, after) = (self.power.real(), self.doze.suspend_after);
        let Some(slumber) = self.slumber().filter(|_| real) else {
            return;
        };
        match slumber.asked {
            Asked::Whether(since) if ticks::since(since) > power::PATIENCE => {
                slumber.wide_awake(power::nothing(Deed::Sleep).into());
            }
            Asked::To(since) if ticks::since(since) > SLOW => {
                slumber.wide_awake("The computer would not go to sleep".into());
            }
            Asked::Whether(_) | Asked::To(_) => {}
            Asked::Not(_) if wait => {
                if !slumber.tired {
                    slumber.left_alone = ticks::now();
                }
            }
            Asked::Not(from) => {
                let alone = ticks::since(slumber.left_alone);
                let due = if slumber.tired {
                    alone >= SNORED
                } else {
                    after.is_some_and(|after| alone >= after)
                };
                if due && slumber.sound() && from.is_none_or(|from| ticks::now() >= from) {
                    slumber.asked = Asked::Whether(ticks::now());
                    self.power.ask(Deed::Sleep);
                }
            }
        }
    }

    pub fn may_suspend(&mut self, leave: Leave) {
        let Some(slumber) = self.slumber() else {
            return;
        };
        if !matches!(slumber.asked, Asked::Whether(_)) {
            return;
        }
        slumber.asked = Asked::Not(None);
        if !slumber.sound() {
            // Something was touched meanwhile.
            return;
        }
        match leave {
            Leave::No(why) => slumber.wide_awake(why),
            Leave::Yes { unasked, .. } if slumber.tired || unasked => {
                slumber.asked = Asked::To(ticks::now());
                self.power.tell(Deed::Sleep);
            }
            Leave::Yes { .. } => slumber.asked = Asked::Not(Some(ticks::now() + AGAIN)),
        }
    }

    pub fn not_suspended(&mut self, why: String) {
        // Or it was suspended by somebody else first.
        let slumber = self.slumber().filter(|s| matches!(s.asked, Asked::To(_)));
        if let Some(slumber) = slumber {
            slumber.wide_awake(why);
        }
    }

    /// The computer is about to be suspended, because of us, the lid, or anybody
    /// else. It waits until `let_go`, though not for long.
    ///
    /// Everything that has to happen before it sleeps goes here.
    pub fn before_sleep(&mut self) {
        self.doze.leaving = Some(Leaving {
            since: ticks::now(),
            drawn: false,
        });
        self.lock_up();
    }

    /// The computer slept, perhaps without a word of it before. If there was one, this
    /// changes nothing. If not, a try from before is over, whatever comes of it.
    pub fn has_slept(&mut self) {
        if !self.shut_out() {
            return self.lock_up();
        }
        self.porch.shut();
        if let Some(slumber) = self.slumber() {
            if slumber.waiting() {
                slumber.part = Part::Asleep(SNORES[1] + 1.0);
            }
            slumber.key.cock(false);
        }
        self.stale = true;
    }

    /// Why the computer is not off, for when you look at the clock.
    pub fn tell_the_clock(&mut self, why: &str) {
        if let Some(slumber) = self.slumber() {
            slumber.excuse = Some(why.into());
        }
    }

    /// logind says to lock.
    pub fn lock_now(&mut self) {
        // Somebody may be at the clock already.
        if !self.shut_out() {
            self.lock_up();
        }
    }

    /// From here on only a password gets you in, whatever you were doing.
    fn lock_up(&mut self) {
        let now = ticks::now();
        // Or it would go on when the lid is opened.
        self.think_again();
        self.porch.lock.shut();
        if let Some(slumber) = self.slumber() {
            slumber.hide();
            // Also if you were about to get up.
            slumber.part = Part::Asleep(SNORES[1] + 1.0);
            // This is it. Do not ask for another.
            slumber.tired = false;
            slumber.asked = Asked::Not(None);
            slumber.left_alone = now;
        } else if self.outside() {
            if self.packing() {
                self.unask(None);
            }
            self.porch.shut();
        } else {
            // The computer may have been told to turn off. If it does not, it is not to
            // let anybody in.
            self.never_mind();
            // Nobody dreams on through this.
            self.rest = Rest::default();
            let in_bed = self.focus.on() == Some(&Subject::Bed);
            self.fall_asleep(in_bed);
        }
        self.stale = true;
    }

    /// There is nothing left to see on any screen. Let the computer go to sleep.
    pub fn gone_dark(&mut self) {
        if self.doze.leaving.take().is_some() {
            self.power.ready();
        }
    }

    /// It is awake, if it `slept` at all. You are not: the clock is there, as
    /// somebody just opened the lid.
    pub fn after_sleep(&mut self, slept: bool) {
        self.doze.leaving = None;
        self.doze.shaken = !slept;
        self.sounds.slept();
        self.stale = true;
        let Some(slumber) = self.slumber() else {
            return;
        };
        if matches!(slumber.part, Part::Asleep(_)) {
            // You have snored enough.
            slumber.part = Part::Asleep(SNORES[1] + 1.0);
            slumber.clock = Some((0.0, ticks::now()));
        }
        if slept {
            slumber.excuse = None;
            slumber.tired = false;
            slumber.asked = Asked::Not(None);
            slumber.left_alone = ticks::now();
        } else {
            slumber.wide_awake("The computer would not go to sleep".into());
        }
    }

    /// Up again: beside the bed, or back where you were.
    pub fn rise(&mut self, in_bed: bool) {
        self.doze.open(0.0);
        self.come_in(None, if in_bed { Back::Bedside } else { Back::Here });
    }

    /// Where you see all this from.
    pub fn slumber_view(&self, slumber: &Slumber) -> Option<Camera> {
        self.bedroom.view(slumber.up()?)
    }

    /// Whether you are asleep, with the alarm clock out of the dark.
    pub fn alarm_clock_shows(&self) -> bool {
        matches!(&self.porch.stage, Some(Stage::Asleep(slumber)) if slumber.clock.is_some())
    }

    /// The whole picture while you are asleep: nothing of the room is in it.
    pub fn slumber_contents(&self, slumber: &Slumber) -> Contents {
        let mut contents = Contents {
            outside: true,
            veil: Some(Colour(DARK, 1.0)),
            ..Contents::default()
        };
        if let Part::Rising(time) = slumber.part {
            contents.veil = None;
            contents.light = self.light();
            let shapes = cozy::room(&self.bedroom.0, contents.light);
            (contents.props, contents.shining) = (shapes.inside, shapes.view);
            contents.shining.vertices.extend(shapes.shining.vertices);
            self.clock_on_wall(&mut contents, &self.bedroom.0);
            contents.lids = Some(rising(time).0);
            return contents;
        }
        let Some((shown, _)) = slumber.clock else {
            return contents;
        };
        let mut clock = draw::Clock {
            hour: self.clock.hour(),
            turned: slumber.key.turned(),
            hammer: -slumber.key.cocked,
            shaken: 0.0,
            glow: (shown / GLOWING).min(1.0),
        };
        let excuse = slumber.excuse.as_deref().filter(|_| shown < EXCUSED);
        let prompt = || self.password_prompt("rings");
        let mut caption = Some(excuse.map_or_else(prompt, str::to_owned));
        match slumber.part {
            Part::Checking(time) => {
                caption = (time >= PONDERING).then(|| "Trying it".into());
            }
            Part::Clunking(time) => {
                clock.hammer = clunking(time);
                caption = Some(self.porch.lock.refusal());
            }
            Part::Ringing(time) => {
                clock.hammer = ringing(time);
                clock.shaken = ringing(time);
                caption = None;
            }
            _ => {}
        }
        let mut face = Mesh::default();
        draw::clock(&mut face, self.view_size(), &clock);
        contents.overlay = face;
        // By the light of its face.
        self.boom_contents(&mut contents, &self.porch_view(), 0.5 * clock.glow);
        // Only once there is something to read it by.
        let caption = caption.filter(|_| clock.glow >= 1.0);
        contents.captions = caption.map(|text| self.caption(text)).into_iter().collect();
        contents
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_how_long_to_wait() {
        let after = |text: &str| text.parse::<After>().ok().map(|After(time)| time);
        assert_eq!(after("never"), Some(None));
        assert_eq!(after("90s"), Some(Some(Duration::from_secs(90))));
        assert_eq!(after("5m"), Some(Some(Duration::from_secs(300))));
        assert_eq!(after("1h"), Some(Some(Duration::from_secs(3600))));
        for wrong in ["", "5", "m", "0m", "-5m", "5 minutes", "5é"] {
            assert_eq!(after(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn only_something_typed_rings_the_clock() {
        let rings = |keys: &[(u32, Keysym)]| {
            let (mut slumber, mut lock) = (Slumber::new(false), Lock::default());
            for (code, key) in keys {
                slumber.key(*code, Some(*key), &mut lock);
            }
            // Nobody has to check a lock that pretends.
            assert!(!slumber.key(KEY_ENTER, Some(Keysym::Return), &mut lock));
            slumber.rung()
        };
        let a = (30, Keysym::a);
        let space = (KEY_SPACE, Keysym::space);
        // The first character counts, even typed in the dark.
        assert!(rings(&[a]));
        assert!(rings(&[(KEY_ENTER, Keysym::Return), space]));
        assert!(!rings(&[]));
        assert!(!rings(&[space]), "that only lit the clock");
        assert!(!rings(&[(42, Keysym::Shift_L)]));
        assert!(!rings(&[a, (KEY_BACKSPACE, Keysym::BackSpace)]));
        assert!(!rings(&[a, (KEY_ESC, Keysym::Escape)]));
    }
}
