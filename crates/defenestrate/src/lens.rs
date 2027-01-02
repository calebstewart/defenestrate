//! The camera and the camcorder: taking them off the dresser, looking through
//! them, and what comes of a click then. What they make is in `keepsakes.rs`, and
//! how a tape is filled in `film.rs`.
//!
//! Both only ever get copies of the room as it is drawn. The porch is drawn
//! elsewhere, and going out there stops the tape first.

use crate::{
    app::{Aimed, App, Subject},
    disk,
    film::{Film, Take, Tapes, Trouble},
    on_path,
    parcels::plain,
    render::{
        Contents, hands as outlines, lens as draw,
        lens::Lettering,
        reel::{APART, Reel},
    },
    sound::Noise,
    ticks,
};
use anyhow::Result;
use defenestrate_world::{
    battery::Charge,
    hands::Item,
    lens::{Lens, Pose},
};
use glam::vec2;
use glow::Context;
use jiff::ZonedDateTime;
use smithay::reexports::calloop::{
    LoopHandle,
    channel::{self, Sender},
};
use std::{sync::Arc, time::Duration};

/// Seconds to raise one to your eye, or to lower it.
const RAISE: f32 = 0.22;
/// How long the finder is black when you take a picture, and how long until you
/// can take the next. The motor has to push it out first.
const SHUT: f32 = 0.13;
const MOTOR: f32 = 1.05;
/// After this the picture lands in your bag.
const OUT: f32 = 0.35;
/// The red dot is lit for as long, and dark for as long.
const BLINK: u128 = 500;
/// How long the last pictures of a tape may take.
const PATIENCE: Duration = Duration::from_millis(40);

/// How long to wait for the graphics card. While the clock stands still it does for that too.
fn patience(usual: Duration) -> Duration {
    if ticks::is_stopped() {
        Duration::from_secs(2)
    } else {
        usual
    }
}

pub struct Optics {
    events: LoopHandle<'static, App>,
    tapes: Tapes,
    done: Sender<Take>,
    /// What you took off the dresser, in the order of `Lens`.
    taken: Vec<Lens>,
    /// What you hold up: one of them, or a photo.
    raised: Option<Item>,
    /// How far up it is, from 0 to 1.
    up: f32,
    /// Since when you see nothing but what is in the finder.
    since: Option<Duration>,
    /// Seconds since the shutter clacked.
    shut: Option<f32>,
    /// A click asked for a picture. The next one drawn is it.
    wanted: bool,
    tape: Option<Tape>,
    /// What the tape that is being finished is about.
    last: Option<Label>,
}

/// The one that runs.
struct Tape {
    film: Film,
    reel: Reel,
    label: Label,
    /// Whether the dot was lit when it last had to be drawn.
    lit: bool,
}

/// What is written on a tape, and why it stopped if you did not stop it.
pub struct Label {
    pub place: String,
    pub started: ZonedDateTime,
    /// You went out.
    pub door: bool,
}

impl Tape {
    fn ran(&self) -> Duration {
        ticks::now().saturating_duration_since(self.film.began)
    }

    fn lit(&self) -> bool {
        (self.ran().as_millis() / BLINK).is_multiple_of(2)
    }

    fn seconds(&self) -> u64 {
        self.ran().as_secs()
    }
}

impl Optics {
    pub fn new(events: LoopHandle<'static, App>, tapes: Tapes) -> Result<Optics> {
        let (done, takes) = channel::channel::<Take>();
        events
            .insert_source(takes, |event, _, app| {
                if let channel::Event::Msg(take) = event {
                    app.tape_done(take);
                }
            })
            .map_err(|e| anyhow::anyhow!("event loop: {e}"))?;
        Ok(Optics {
            events,
            tapes,
            done,
            taken: Vec::new(),
            raised: None,
            up: 0.0,
            since: None,
            shut: None,
            wanted: false,
            tape: None,
            last: None,
        })
    }

    pub fn taken(&self) -> &[Lens] {
        &self.taken
    }

    /// Whether the next picture will be different.
    pub fn moving(&self) -> bool {
        let up = if self.raised.is_some() { 1.0 } else { 0.0 };
        self.up != up || self.wanted || self.shut.is_some()
    }

    /// How many tapes run or are being wound up.
    pub fn unsaved(&self) -> usize {
        usize::from(self.tape.is_some()) + usize::from(self.last.is_some())
    }

    /// For the tape, if one runs.
    pub fn reel(&mut self) -> Option<&mut Reel> {
        self.tape.as_mut().map(|tape| &mut tape.reel)
    }
}

/// On the dresser.
impl App {
    /// Take one off the dresser, or put it back.
    pub fn use_dresser(&mut self, lens: Lens) {
        let Some(home) = &self.room.home else {
            return;
        };
        let at = home.stand(lens).middle();
        let name = lens.name();
        if self.optics.taken.contains(&lens) {
            if lens == Lens::Camcorder {
                self.stop_tape(false);
            }
            self.optics.taken.retain(|other| *other != lens);
            self.hands.give_up(Item::Lens(lens));
            self.hear(Noise::Hang, at);
            self.notice(format!("The {name} is back on the dresser"));
        } else {
            self.optics.taken.push(lens);
            self.optics.taken.sort();
            self.hear(Noise::PickUp, at);
            self.take(Item::Lens(lens));
        }
        self.stale = true;
    }

    /// What a click on the dresser would do.
    pub fn dresser_hint(&self, aimed: &Option<Aimed>) -> Option<String> {
        let Some(Aimed::Lens(lens)) = aimed else {
            return None;
        };
        let name = lens.name();
        Some(if !self.optics.taken.contains(lens) {
            format!("Click to take the {name}")
        } else if *lens == Lens::Camcorder && self.filming() {
            "Click to stop the tape and put the camcorder back".into()
        } else {
            format!("Click to put the {name} back")
        })
    }
}

/// At your eye.
impl App {
    /// Whether you hold something up, or are about to.
    pub fn holding_up(&self) -> bool {
        self.optics.raised.is_some()
    }

    /// What you look through, once you see nothing else.
    pub fn looking_through(&self) -> Option<Lens> {
        match self.optics.raised? {
            Item::Lens(lens) if self.optics.up >= 1.0 => Some(lens),
            _ => None,
        }
    }

    /// How far up what you hold is, from 0 to 1.
    pub fn held_up(&self) -> f32 {
        self.optics.up
    }

    /// Hold up what is in your hand, or lower it again.
    pub fn hold_up(&mut self) {
        if self.holding_up() {
            return self.lower();
        }
        let item = self.hands.held();
        self.optics.raised = Some(item);
        self.notice = None;
        if let Item::Keepsake(_) = item {
            // With the mouse free for what is beneath it.
            self.focus.stand(Subject::Print);
            self.cursor = vec2(0.5, 0.5);
        }
        if let Item::Lens(lens) = item {
            let hint = match lens {
                Lens::Camera => "Click to take a picture, right-click to lower the camera",
                Lens::Camcorder if self.filming() => "Click to stop the tape",
                Lens::Camcorder => "Click to start a tape, right-click to lower the camcorder",
            };
            self.notice(hint);
        }
        self.stale = true;
    }

    pub fn lower(&mut self) {
        self.optics.raised = None;
        self.optics.wanted = false;
        self.stale = true;
        if let Some(since) = self.optics.since.take() {
            self.beeper_again(since);
        }
        if self.at_print() {
            self.release();
        }
    }

    /// A click while you hold something up.
    pub fn press_shutter(&mut self) {
        match self.looking_through() {
            Some(Lens::Camera) => {
                if self.optics.shut.is_none() {
                    self.sounds.play(Noise::Shutter);
                    self.optics.shut = Some(0.0);
                    self.optics.wanted = true;
                    self.notice = None;
                }
            }
            Some(Lens::Camcorder) if self.filming() => self.stop_tape(false),
            Some(Lens::Camcorder) => self.start_tape(),
            // On its way up.
            None => {}
        }
        self.stale = true;
    }

    /// Move all of that on by `dt` seconds.
    pub fn work_lens(&mut self, dt: f32) {
        let print = matches!(self.optics.raised, Some(Item::Keepsake(_)));
        let busy = match self.focus.on() {
            Some(Subject::Print) => !print,
            on => on.is_some() || print,
        };
        let busy = busy || self.ending() || self.trash.in_arms();
        if self
            .optics
            .raised
            .is_some_and(|item| item != self.hands.held() || busy)
        {
            self.lower();
        }
        let up = self.optics.raised.is_some() && !self.hands.changing();
        let by = if up { dt } else { -dt } / RAISE;
        self.optics.up = (self.optics.up + by).clamp(0.0, 1.0);
        if self.looking_through().is_some() && self.optics.since.is_none() {
            self.optics.since = Some(self.time());
        }
        if let Some(time) = &mut self.optics.shut {
            *time += dt;
        }
        self.optics.shut.take_if(|time| *time > MOTOR);
    }

    /// If a click asked for a picture, take it: the room as it is, without
    /// anything in front of it.
    pub fn develop(&mut self, gl: &Context) -> Result<()> {
        if !std::mem::take(&mut self.optics.wanted) || self.outside() {
            return Ok(());
        }
        let contents = self.contents(true);
        // Perhaps nobody has drawn the room since its light changed.
        self.scene.relight(gl, &self.room, contents.light);
        self.scene
            .draw(gl, self.view, &self.camera, &contents, None)?;
        if let Some((w, h, rows)) = self.scene.read(gl) {
            let kept = self.scene.keep(gl)?;
            self.keep_photo((w, h), rows, kept, OUT);
        }
        Ok(())
    }
}

/// The tape.
impl App {
    pub fn filming(&self) -> bool {
        self.optics.tape.is_some()
    }

    /// Whether a tape runs that wants the next picture.
    pub fn is_shot(&self) -> bool {
        let tape = self.optics.tape.as_ref();
        tape.is_some_and(|tape| !tape.reel.early())
    }

    /// What the camcorder writes over its picture right now.
    fn lettering(&self) -> Lettering {
        let tape = self.optics.tape.as_ref();
        let written = |format| self.clock.written(format).to_uppercase();
        Lettering {
            runs: tape.map(Tape::seconds),
            lit: tape.is_some_and(Tape::lit),
            bars: self.battery.charge.map(Charge::bars),
            time: written("%p %-I:%M"),
            date: written("%b. %-d %Y"),
        }
    }

    /// Have the tape show the right time in the next picture.
    pub fn letter_tape(&mut self) {
        if self.filming() {
            let says = self.lettering();
            if let Some(tape) = &mut self.optics.tape {
                tape.lit = says.lit;
                tape.reel.says = says;
            }
        }
    }

    fn start_tape(&mut self) {
        if self.optics.last.is_some() {
            return self.notice("The last tape is still winding");
        }
        if self.optics.tapes == Tapes::Ffmpeg && !on_path("ffmpeg") {
            return self.notice("The camcorder needs ffmpeg, which is not installed");
        }
        let file = match disk::nameless() {
            Ok(file) => file,
            Err(error) => {
                return self.notice(format!("There is nowhere to put a tape: {}", plain(&error)));
            }
        };
        self.sounds.play(Noise::TapeStart);
        match self.roll(file) {
            Ok(tape) => {
                self.optics.tape = Some(tape);
                self.notice = None;
            }
            Err(error) => {
                self.sounds.stop_recording();
                tracing::warn!("the camcorder: {error:#}");
                self.notice("The camcorder does not start");
            }
        }
    }

    fn roll(&mut self, file: std::fs::File) -> Result<Tape> {
        if self.optics.tapes == Tapes::Ffmpeg {
            // That will not wait for anybody who stops the clock.
            ticks::resume(&self.optics.events);
        }
        let says = self.lettering();
        let gl = self.renderer.with_context(Arc::clone)?;
        let reel = Reel::new(&gl, self.view, says)?;
        let done = self.optics.done.clone();
        let sounds = self.sounds.record();
        let film = Film::start(self.optics.tapes, file, reel.size, sounds, move |take| {
            // Nobody listens any more once we quit.
            let _ = done.send(take);
        });
        let film = match film {
            Ok(film) => film,
            Err(error) => {
                reel.delete(&gl);
                return Err(error);
            }
        };
        ticks::after(&self.optics.events, APART, |app| {
            app.wind();
            app.filming().then_some(APART)
        })?;
        Ok(Tape {
            film,
            reel,
            label: Label {
                place: self.place_name(),
                started: ZonedDateTime::now(),
                door: false,
            },
            lit: true,
        })
    }

    /// Hand over the pictures that have arrived, and ask for another when the dot
    /// blinks or one was missed.
    fn wind(&mut self) {
        let Some(tape) = &mut self.optics.tape else {
            return;
        };
        match self.renderer.with_context(Arc::clone) {
            Ok(gl) => {
                for still in tape.reel.collect(&gl, patience(Duration::ZERO)) {
                    tape.film.show(still);
                }
            }
            Err(error) => tracing::warn!("the camcorder sees nothing: {error}"),
        }
        self.stale |= tape.reel.owed || tape.lit != tape.lit();
    }

    /// Stop the tape, if one runs. It comes to your bag once it is wound up. If
    /// you go out, it says so.
    pub fn stop_tape(&mut self, door: bool) {
        self.sounds.stop_recording();
        let Some(mut tape) = self.optics.tape.take() else {
            return;
        };
        match self.renderer.with_context(Arc::clone) {
            Ok(gl) => {
                for still in tape.reel.collect(&gl, patience(PATIENCE)) {
                    tape.film.show(still);
                }
                tape.reel.delete(&gl);
            }
            Err(error) => tracing::warn!("the camcorder sees nothing: {error}"),
        }
        tape.film.stop();
        if !door {
            self.sounds.play(Noise::TapeStop);
        }
        self.optics.last = Some(Label { door, ..tape.label });
        self.stale = true;
    }

    /// A tape is wound up, because you stopped it or by itself.
    fn tape_done(&mut self, take: Take) {
        if self.filming() {
            self.stop_tape(false);
        }
        let Some(label) = self.optics.last.take() else {
            return;
        };
        let why = match take.trouble {
            Some(Trouble::Full) => Some("The disk is almost full, so the tape stopped"),
            Some(Trouble::Broken) => Some("Something is wrong with ffmpeg, so the tape stopped"),
            None if label.door => Some("The tape stopped when you went out"),
            None => None,
        };
        match take.length {
            Some(length) => self.keep_tape(take.file, length, label, why),
            None => self.tell(why.unwrap_or("There is nothing on the tape").into()),
        }
    }
}

/// Drawing them.
impl App {
    /// Both, wherever they are but in your bag.
    pub fn lens_contents(&self, contents: &mut Contents, aimed: &Option<Aimed>) {
        let m = &mut contents.props;
        if let Some(home) = &self.room.home {
            for lens in Lens::ALL {
                let stand = home.stand(lens);
                if !self.optics.taken.contains(&lens) {
                    draw::shadow(m, stand.low, stand.high);
                    draw::lens(m, &Pose::standing(home, lens), lens, false);
                }
                if matches!(aimed, Some(Aimed::Lens(aimed)) if *aimed == lens) {
                    // Clear of the wood it stands on.
                    let mut front = stand.front();
                    front.centre.y += front.across.length() * 0.11;
                    outlines::outline(m, &front);
                }
            }
        }
        if let Item::Lens(lens) = self.hands.shown()
            && !self.arms.away()
            && self.looking_through().is_none()
        {
            let pose = self.arms.hold_lens(&self.camera, self.optics.up);
            let runs = self.camcorder_lit(lens);
            draw::lens(m, &pose, lens, runs);
        }
    }

    /// Whether the lamp at its front is on.
    pub fn camcorder_lit(&self, lens: Lens) -> bool {
        lens == Lens::Camcorder && self.optics.tape.as_ref().is_some_and(Tape::lit)
    }

    /// What you see in the finder, and that a tape runs if you do not look.
    pub fn finder_contents(&self, contents: &mut Contents) {
        let (m, size) = (&mut contents.overlay, self.view_size());
        let finder = match self.hands.shown() {
            Item::Lens(lens) => Some(lens),
            _ => None,
        };
        let looking = self.looking_through();
        match looking {
            Some(Lens::Camera) if self.optics.shut.is_some_and(|time| time < SHUT) => {
                draw::dark(m, size);
            }
            Some(Lens::Camera) => draw::frame_lines(m, size),
            Some(Lens::Camcorder) => draw::lettering(m, size, &self.lettering()),
            None => {}
        }
        if finder.is_some() {
            draw::eyepiece(m, size, self.optics.up);
        }
        if let Some(tape) = &self.optics.tape
            && looking != Some(Lens::Camcorder)
        {
            draw::running(m, size, tape.seconds(), tape.lit());
        }
    }
}
