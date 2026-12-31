//! Falling asleep, because you did nothing for a while or because you chose to,
//! and the alarm clock that wakes you.
//!
//! Asleep you are as far away as on the porch: see `App::outside`. Like the lock
//! there, this only pretends: what is typed is counted and never kept.
//!
//! If the world was given a computer (see `power.rs`), that is suspended meanwhile.
//! Every suspend goes through `App::before_sleep` first, whoever asked for it.

use crate::{
    app::{App, Subject},
    home::Rest,
    lock::{Back, Stage},
    power::{self, Deed, Leave},
    render::{
        Contents, clock as draw, cozy,
        mesh::{Colour, Mesh},
    },
    sound::{Noise, passed},
};
use anyhow::{Context as _, Result};
use defenestrate_world::{
    camera::Camera,
    doze::{
        CLOSING, CLUNK, CLUNKING, GLOWING, JARRED, NODDING, RINGING, RISING, UP, WARNED, Winding,
        closing, clunking, jarred, nodding, ringing, rising,
    },
    room::Room,
    scan::Listing,
};
use smithay::{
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
/// How long the dark has to be on the screens before a suspend, and how long to
/// wait for a screen that takes no picture.
const DARKENED: Duration = Duration::from_millis(100);
const BLIND: Duration = Duration::from_secs(1);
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
    /// When the first dark picture was drawn.
    drawn: Option<Instant>,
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
            rested: Instant::now(),
            eyes: Eyes::Open,
            present: true,
            awake: Vec::new(),
        }
    }

    /// Whether the computer waits for us before it is suspended.
    pub fn leaving(&self) -> bool {
        self.leaving.is_some()
    }

    /// There is a new picture, with nothing of the room in it.
    pub fn drawn(&mut self) {
        if let Some(leaving) = &mut self.leaving {
            leaving.drawn.get_or_insert_with(Instant::now);
        }
    }

    /// How open your eyes are, if not all the way.
    pub fn lids(&self) -> Option<f32> {
        match self.eyes {
            Eyes::Open => None,
            Eyes::Nodding(since) => Some(nodding(since.elapsed().as_secs_f32())),
            Eyes::Closing(since) => Some(closing(since.elapsed().as_secs_f32())),
            Eyes::Opening(from, since) => Some(jarred(from, since.elapsed().as_secs_f32())),
        }
    }

    /// Whether you want to sleep and are nearly there.
    pub fn closing(&self) -> bool {
        matches!(self.eyes, Eyes::Closing(_))
    }

    /// What to say while you nod off, if anything: nothing else is said then.
    pub fn warning(&self) -> Option<Option<&'static str>> {
        match self.eyes {
            Eyes::Nodding(since) => {
                let late = since.elapsed().as_secs_f32() >= WARNED;
                Some(late.then_some("Nodding off. Move to stay awake"))
            }
            Eyes::Closing(_) => Some(None),
            _ => None,
        }
    }

    pub fn open(&mut self, from: f32) {
        self.eyes = Eyes::Opening(from, Instant::now());
        self.rested = Instant::now();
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
    /// How much has been typed. What it was is not kept.
    typed: usize,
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
            left_alone: Instant::now(),
            asked: Asked::Not(None),
            excuse: None,
            in_bed,
            part: Part::Asleep(0.0),
            typed: 0,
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
        self.clock = Some((time, Instant::now()));
        self.left_alone = Instant::now();
    }

    /// Into the dark again, with what was typed.
    fn hide(&mut self) {
        if self.clock.take().is_some_and(|(time, _)| time >= EXCUSED) {
            self.excuse = None;
        }
        self.forget();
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
        self.left_alone = Instant::now();
    }

    fn forget(&mut self) {
        self.typed = 0;
        self.key.cock(false);
    }

    /// A key went down. Of what it types, only whether it does.
    pub fn key(&mut self, code: u32, types: bool) {
        if !matches!(self.part, Part::Asleep(_)) {
            return;
        }
        let dark = self.clock.is_none();
        self.touch();
        match code {
            // People reach for these to wake a screen.
            KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE if dark => {}
            KEY_ENTER | KEY_KEYPAD_ENTER => {
                self.part = if self.typed > 0 {
                    Part::Ringing(0.0)
                } else {
                    Part::Clunking(0.0)
                };
                self.forget();
            }
            KEY_ESC => self.forget(),
            KEY_BACKSPACE if self.typed > 0 => {
                self.typed -= 1;
                self.key.wind(true);
                self.key.cock(self.typed > 0);
            }
            KEY_BACKSPACE => {}
            _ if types => {
                self.typed += 1;
                self.key.wind(false);
                self.key.cock(true);
            }
            _ => {}
        }
    }

    /// The rest of the sounds, and what happens by itself. True once you are up.
    pub fn advance(&mut self, dt: f32, play: impl Fn(Noise), stop: impl Fn(Noise)) -> bool {
        self.key.advance(dt);
        if let Some((time, _)) = &mut self.clock {
            *time += dt;
        }
        let (Part::Asleep(time) | Part::Clunking(time) | Part::Ringing(time) | Part::Rising(time)) =
            &mut self.part;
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
        self.listen();
    }

    fn watch_eyes(&mut self) {
        let now = Instant::now();
        self.doze.awake.retain(Resource::is_alive);
        if self.outside() {
            self.doze.rested = now;
            if let Some(Stage::Asleep(slumber)) = &mut self.porch.stage
                && matches!(slumber.part, Part::Asleep(_))
                && (slumber.clock).is_some_and(|(_, touched)| touched.elapsed() >= SHOWN)
            {
                slumber.hide();
                self.stale = true;
            }
            self.let_go();
            self.drift_off();
            return;
        }
        self.let_go();
        if self.busy() {
            self.doze.rested = now;
        }
        match self.doze.eyes {
            Eyes::Open => {
                let after = self.doze.after;
                if after.is_some_and(|after| self.doze.rested.elapsed() >= after) {
                    self.nod(Duration::ZERO);
                }
            }
            Eyes::Nodding(_) if self.busy() => self.jar(),
            Eyes::Nodding(since) if since.elapsed().as_secs_f32() >= NODDING => {
                let in_bed = self.focus.on() == Some(&Subject::Bed);
                self.fall_asleep(in_bed);
            }
            Eyes::Closing(since) if since.elapsed().as_secs_f32() >= CLOSING => {
                self.fall_asleep(true);
                if let Some(slumber) = self.slumber() {
                    slumber.tired = true;
                }
            }
            Eyes::Opening(_, since) if since.elapsed().as_secs_f32() >= JARRED => {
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
        let now = Instant::now();
        self.doze.eyes = Eyes::Nodding(now.checked_sub(ago).unwrap_or(now));
        self.stale = true;
    }

    /// Something was touched. True if that did no more than wake you.
    pub fn stirred(&mut self) -> bool {
        self.doze.rested = Instant::now();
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
        self.doze.eyes = Eyes::Closing(Instant::now());
        self.stale = true;
    }

    pub fn stay_up(&mut self) {
        if self.doze.closing() {
            self.jar();
            self.release();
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
            Asked::Whether(since) if since.elapsed() > power::PATIENCE => {
                slumber.wide_awake(power::nothing(Deed::Sleep).into());
            }
            Asked::To(since) if since.elapsed() > SLOW => {
                slumber.wide_awake("The computer would not go to sleep".into());
            }
            Asked::Whether(_) | Asked::To(_) => {}
            Asked::Not(_) if wait => {
                if !slumber.tired {
                    slumber.left_alone = Instant::now();
                }
            }
            Asked::Not(from) => {
                let alone = slumber.left_alone.elapsed();
                let due = if slumber.tired {
                    alone >= SNORED
                } else {
                    after.is_some_and(|after| alone >= after)
                };
                if due && slumber.sound() && from.is_none_or(|from| Instant::now() >= from) {
                    slumber.asked = Asked::Whether(Instant::now());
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
                slumber.asked = Asked::To(Instant::now());
                self.power.tell(Deed::Sleep);
            }
            Leave::Yes { .. } => slumber.asked = Asked::Not(Some(Instant::now() + AGAIN)),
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
    /// Everything that has to happen before it sleeps goes here. That is where a
    /// lock that means it belongs: what you see on waking is decided now.
    pub fn before_sleep(&mut self) {
        let now = Instant::now();
        self.doze.leaving = Some(Leaving {
            since: now,
            drawn: None,
        });
        // Or it would go on when the lid is opened. Once the computer was told, that
        // is up to it.
        self.think_again();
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
        } else if !self.ending() {
            // Nobody dreams on through this.
            self.rest = Rest::default();
            let in_bed = self.focus.on() == Some(&Subject::Bed);
            self.fall_asleep(in_bed);
        }
        self.stale = true;
    }

    /// Let the computer go to sleep once there is nothing left to see.
    fn let_go(&mut self) {
        let gone = self.doze.leaving.take_if(|leaving| {
            leaving.since.elapsed() >= BLIND
                || leaving.drawn.is_some_and(|at| at.elapsed() >= DARKENED)
        });
        if gone.is_some() {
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
            slumber.clock = Some((0.0, Instant::now()));
        }
        if slept {
            slumber.excuse = None;
            slumber.tired = false;
            slumber.asked = Asked::Not(None);
            slumber.left_alone = Instant::now();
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
            (contents.props, contents.shining) = (shapes.inside, shapes.shining);
            cozy::hands(&mut contents.props, &self.bedroom.0, self.clock.hour());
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
        let mut caption =
            Some(excuse.unwrap_or("Type a password. Only pretending: anything rings it"));
        match slumber.part {
            Part::Clunking(time) => {
                clock.hammer = clunking(time);
                caption = Some("That is not it");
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
        // Only once there is something to read it by.
        let caption = caption.filter(|_| clock.glow >= 1.0);
        contents.captions = caption
            .map(|text| self.caption(text.into()))
            .into_iter()
            .collect();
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
        const KEY_A: u32 = 30;
        let rings = |keys: &[(u32, bool)]| {
            let mut slumber = Slumber::new(false);
            for (code, types) in keys {
                slumber.key(*code, *types);
            }
            slumber.key(KEY_ENTER, false);
            matches!(slumber.part, Part::Ringing(_))
        };
        // The first character counts, even typed in the dark.
        assert!(rings(&[(KEY_A, true)]));
        assert!(rings(&[(KEY_ENTER, false), (KEY_SPACE, true)]));
        assert!(!rings(&[]));
        assert!(!rings(&[(KEY_SPACE, true)]), "that only lit the clock");
        assert!(!rings(&[(42, false)]));
        assert!(!rings(&[(KEY_A, true), (KEY_BACKSPACE, false)]));
        assert!(!rings(&[(KEY_A, true), (KEY_ESC, false)]));
    }
}
