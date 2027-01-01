//! Shutting down: out of the home room's window, or with the red button.
//!
//! Both only pretend, unless the world was given a computer (see `power.rs`). Your
//! apps stay open, the picture goes black, and you wake up in bed.
//!
//! With a computer the second click first asks whether it may, then has every app
//! close, and only then do you fall or do the lights go out. Once it is black the
//! computer is told to turn off, and it stays black. Whatever goes wrong on the
//! way, you find yourself back in the room or in bed, with the reason.

use crate::{
    app::{Aimed, App, Id, Subject, capital},
    lock::PATIENCE,
    power::{self, Deed, Leave},
    render::{Contents, Night, home as draw, mesh::Colour},
    sound::{Noise, passed},
    ticks,
    windows::Spot,
};
use defenestrate_world::{
    jump::{FALL, falling, iris, on_sill},
    room::Place,
};
use std::time::{Duration, Instant};

/// A second click sooner than this belongs to the first.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);
/// Seconds for the button's cover to open or fall shut.
const COVER: f32 = 0.3;
/// How long you may look away, in seconds, or how far you may step back,
/// before it falls shut.
const ASTRAY: f32 = 0.6;
const STEP: f32 = 0.5;
/// Seconds until the first of the lights goes out, and between them.
const LIGHTS: f32 = 0.45;
/// How dark it gets with each.
const DARK: [f32; 3] = [0.4, 0.7, 0.88];
/// When the button's glow fades too, and how long that takes.
const GLOW: f32 = 1.9;
const FADE: f32 = 0.45;
/// How long it stays black before you wake up.
const BLACK: f32 = 0.6;
/// How long the computer has to turn off. Programs may hold it up for a while.
const STILL_ON: Duration = Duration::from_secs(30);
/// How long to say why you are still here.
const TOLD: Duration = Duration::from_secs(6);

const SHADE: u32 = 0x0b0818;
const NIGHT: u32 = 0x080614;

#[derive(Default)]
pub struct Shutdown {
    /// When you climbed up to the window.
    climbed: Option<Instant>,
    /// How far the button's cover is open, from 0 to 1.
    cover: f32,
    lifted: Option<Lifted>,
    /// Whether the computer may, as far as we know since the first click.
    leave: Option<Leave>,
    trying: Option<Trying>,
    /// The windows whose apps did not answer the last time. The next time they
    /// are left behind, unless they answer after all.
    pub hung: Vec<Id>,
    ending: Option<Ending>,
}

/// You have clicked twice, and nothing has happened yet that you can see.
struct Trying {
    way: Way,
    since: Instant,
    /// The apps have been asked to close. Before that, the computer is asked
    /// whether it may.
    closing: bool,
}

/// The cover is up.
struct Lifted {
    since: Instant,
    /// How far from the button you were.
    from: f32,
    /// How long you have been looking elsewhere.
    astray: f32,
}

/// You are falling, or the lights go out.
struct Ending {
    way: Way,
    time: f32,
    /// When the computer was told to turn off. There is no way back after that.
    told: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// Out of this window.
    Window(Place),
    Button,
}

impl Ending {
    fn over(&self) -> bool {
        let dark = match self.way {
            Way::Window(_) => FALL,
            Way::Button => GLOW + FADE,
        };
        self.time > dark + BLACK
    }
}

impl Shutdown {
    /// Whether the next picture will be different.
    pub fn moving(&self) -> bool {
        self.ending.is_some() || self.trying.is_some() || self.lifted.is_some() || self.cover > 0.0
    }
}

impl App {
    /// Whether you are shutting down, and nothing you do matters but thinking
    /// again.
    pub fn ending(&self) -> bool {
        self.shutdown.ending.is_some() || self.shutdown.trying.is_some()
    }

    /// Whether the apps have been asked to close for it.
    pub fn shutting(&self) -> bool {
        self.shutdown.trying.as_ref().is_some_and(|t| t.closing)
    }

    /// Whether the background goes too: as you jump, or with the last light.
    pub fn fading(&self) -> bool {
        self.shutdown.ending.as_ref().is_some_and(|ending| {
            let last = LIGHTS * DARK.len() as f32;
            matches!(ending.way, Way::Window(_)) || ending.time >= last
        })
    }

    fn end(&mut self, way: Way) {
        self.notice = None;
        self.shutdown.trying = None;
        self.shutdown.ending = Some(Ending {
            way,
            time: 0.0,
            told: None,
        });
        self.sounds.play(match way {
            Way::Window(_) => Noise::Jump,
            Way::Button => Noise::RedPress,
        });
    }

    /// The second click.
    fn set_off(&mut self, way: Way) {
        if !self.power.real() {
            return self.end(way);
        }
        // Again, as that may be long ago.
        self.power.ask(Deed::Off);
        self.shutdown.trying = Some(Trying {
            way,
            since: ticks::now(),
            closing: false,
        });
    }

    pub fn may_shut_down(&mut self, leave: Leave) {
        if let Some(trying) = self.shutdown.trying.as_mut().filter(|t| !t.closing) {
            match &leave {
                Leave::Yes { .. } => {
                    trying.closing = true;
                    trying.since = ticks::now();
                    self.ask_to_close();
                }
                Leave::No(why) => {
                    let why = why.clone();
                    self.stay_on(why, None);
                }
            }
        }
        self.shutdown.leave = Some(leave);
    }

    /// Back into the room, as if you had not clicked.
    fn stay_on(&mut self, why: String, window: Option<Id>) {
        if self.shutting() {
            self.unask(window);
        }
        self.shutdown.trying = None;
        if self.shutdown.lifted.take().is_some() {
            self.sounds.play(Noise::RedCover);
        }
        if self.focus.on() == Some(&Subject::Sill) {
            self.release();
        }
        self.notice_for(why, TOLD);
    }

    /// This window has something to ask before it closes.
    pub fn stay_on_for(&mut self, id: Id) {
        let window = self.named_with_room(id).unwrap_or_default();
        self.stay_on(format!("{window} is not ready to close"), Some(id));
    }

    /// Esc, or the release key.
    pub fn think_again(&mut self) {
        if self.shutdown.trying.is_some() {
            self.stay_on("You stay".into(), None);
        } else if self.power.real()
            && (self.shutdown.ending.as_ref()).is_some_and(|ending| ending.told.is_none())
        {
            self.shutdown = Shutdown::default();
            self.wake_up("It was only a dream");
        }
    }

    /// Whether you are up at the window, waiting for the apps, where S takes you
    /// back.
    pub fn stepping_back(&self) -> bool {
        self.shutdown.trying.is_some() && self.focus.on() == Some(&Subject::Sill)
    }

    /// It is black, and the apps have closed. Some open another window then, to ask
    /// about your work.
    fn turn_off(&mut self) {
        let late = self.windows.iter().find(|window| {
            !matches!(window.spot, Spot::Over(_)) && !self.shutdown.hung.contains(&window.id)
        });
        let late = late.map(|window| window.id);
        let why = late
            .and_then(|id| self.named_with_room(id))
            .map(|window| format!("{window} is still open"))
            .or_else(|| self.unfinished());
        if let Some(why) = why {
            self.shutdown = Shutdown::default();
            self.wake_up(why);
        } else if let Some(ending) = &mut self.shutdown.ending {
            ending.told = Some(ticks::now());
            self.power.tell(Deed::Off);
        }
    }

    /// The computer does not turn off after all. Do not stay in the dark.
    pub fn still_on(&mut self, why: &str) {
        let ending = self.shutdown.ending.as_ref();
        if ending.is_some_and(|ending| ending.told.is_some()) {
            tracing::warn!("still on: {why}");
            self.shutdown = Shutdown::default();
            self.wake_up(why);
        } else {
            // You were locked out meanwhile.
            self.tell_the_clock(why);
        }
    }

    /// Nobody falls any more, or stands in the dark: you are back in bed. This is also
    /// for when the computer was told to turn off, in case it does not.
    pub fn never_mind(&mut self) {
        if self.shutdown.ending.is_some() {
            self.wake_up("");
        }
        self.shutdown = Shutdown::default();
    }

    /// See which apps have yet to close, and whether to go on without them.
    fn see_who_stays(&mut self) {
        let Some(trying) = &self.shutdown.trying else {
            return;
        };
        let (way, late) = (trying.way, ticks::since(trying.since) > PATIENCE);
        if !trying.closing {
            if ticks::since(trying.since) > power::PATIENCE {
                self.stay_on(power::nothing(Deed::Off).into(), None);
            }
            return;
        }
        let mut open = Vec::new();
        let mut silent = Vec::new();
        for window in &self.windows {
            if matches!(window.spot, Spot::Over(_)) {
                continue;
            }
            if window.silent {
                silent.push(window.id);
            } else {
                open.push(window.id);
            }
        }
        let unfinished = self.unfinished();
        if open.is_empty() && silent.is_empty() && unfinished.is_none() {
            return self.end(way);
        }
        if !late {
            return;
        }
        if let Some(id) = open.first() {
            self.stay_on_for(*id);
        } else if let Some(why) = unfinished {
            self.stay_on(why, None);
        } else if silent.iter().all(|id| self.shutdown.hung.contains(id)) {
            tracing::warn!("leaving {} windows behind that do not answer", silent.len());
            self.unask(None);
            self.end(way);
        } else if let Some(id) = silent.first() {
            let window = self.named_with_room(*id).unwrap_or_default();
            let why = format!("{window} is not answering. Try again to leave it behind");
            self.stay_on(why, Some(*id));
            self.shutdown.hung = silent;
        }
    }

    /// The first click: find out whether the computer may.
    fn consider(&mut self) {
        self.shutdown.leave = None;
        self.power.ask(Deed::Off);
    }

    pub fn climb_out(&mut self) {
        let view = on_sill(&self.room.outside);
        self.focus.snap(Subject::Sill, &self.camera, view);
        self.shutdown.climbed = Some(ticks::now());
        self.consider();
    }

    /// Clicked again, up at the window.
    pub fn jump(&mut self) {
        let climbed = self.shutdown.climbed;
        let sure = climbed.is_some_and(|at| ticks::since(at) >= DOUBLE_CLICK);
        if sure && !self.focus.gliding() && !self.ending() {
            self.set_off(Way::Window(self.room.outside));
        }
    }

    /// The first click lifts its cover.
    pub fn press_button(&mut self) {
        let Some(home) = &self.room.home else {
            return;
        };
        match &self.shutdown.lifted {
            None => {
                self.sounds.play(Noise::RedCover);
                self.shutdown.lifted = Some(Lifted {
                    since: ticks::now(),
                    from: self.camera.at.distance(home.button.centre),
                    astray: 0.0,
                });
                self.consider();
            }
            Some(lifted) if ticks::since(lifted.since) >= DOUBLE_CLICK => {
                self.set_off(Way::Button);
            }
            Some(_) => {}
        }
    }

    /// Move the cover, or the end, on by `dt` seconds.
    pub fn shut_down(&mut self, dt: f32) {
        self.see_who_stays();
        if self.shutdown.trying.is_some() {
            // The cover stays as it is.
            return;
        }
        if let Some(ending) = &mut self.shutdown.ending {
            ending.time += dt;
            let goes = |step: usize| passed(ending.time, dt, LIGHTS * step as f32);
            if ending.way == Way::Button && (1..=DARK.len()).any(goes) {
                self.sounds.play(Noise::Light);
            }
            if ending.over() && self.power.real() {
                let told = ending.told;
                match told {
                    None => self.turn_off(),
                    Some(told) if ticks::since(told) > STILL_ON => {
                        self.still_on("The computer is still on");
                    }
                    Some(_) => {}
                }
            } else if ending.over() {
                self.shutdown = Shutdown::default();
                self.wake_up("Good morning. It was only pretending");
            } else if let Way::Window(window) = ending.way {
                self.camera = falling(&window, ending.time);
            }
            return;
        }
        let aimed = matches!(self.aimed(), Some(Aimed::Button)) && self.walking();
        let button = self.room.home.as_ref().map(|home| home.button.centre);
        let lifted = &mut self.shutdown.lifted;
        if let Some(open) = lifted {
            open.astray = if aimed { 0.0 } else { open.astray + dt };
            let gone = button.is_none_or(|b| self.camera.at.distance(b) > open.from + STEP);
            if gone || open.astray > ASTRAY {
                *lifted = None;
                if let Some(at) = button {
                    let away = self.camera.at.distance(at);
                    self.sounds.play_from(Noise::RedCover, away);
                }
            }
        }
        let by = if lifted.is_some() { dt } else { -dt } / COVER;
        self.shutdown.cover = (self.shutdown.cover + by).clamp(0.0, 1.0);
    }

    /// What a click would do, if it leads to shutting down.
    pub fn shutdown_hint(&self, aimed: &Option<Aimed>, notice: Option<String>) -> Option<String> {
        if let Some(trying) = &self.shutdown.trying {
            return trying
                .closing
                .then(|| "Closing your windows. Esc to stay".into());
        }
        if self.ending() {
            return None;
        }
        let up = self.focus.on() == Some(&Subject::Sill);
        // The last warning goes before anything else there is to say.
        let last = match aimed {
            _ if up => Some(self.last_warning("Click to jump and")),
            Some(Aimed::Button) if self.shutdown.lifted.is_some() => {
                Some(self.last_warning("Click to"))
            }
            _ => None,
        };
        let first = match aimed {
            Some(Aimed::Outside) => Some("Click to climb out and shut down"),
            Some(Aimed::Button) => Some("Click to lift the cover"),
            _ => None,
        };
        last.or(notice).or(first.map(str::to_owned))
    }

    fn last_warning(&self, click: &str) -> String {
        if !self.power.real() {
            return format!("{click} shut down. Step back to stay");
        }
        let others = match &self.shutdown.leave {
            Some(Leave::No(why)) => return why.clone(),
            Some(Leave::Yes { others, .. }) => others.clone(),
            None => None,
        };
        let unsaved = self.unsaved().map(|what| capital(&what));
        let mut words: Vec<String> = unsaved.into_iter().chain(others).collect();
        words.push(format!("{click} turn the computer off"));
        // There is only so much room.
        if words.len() == 1 {
            words.push("Step back to stay".into());
        }
        words.join(". ")
    }

    /// How dark the other displays are while you shut down: they go with the
    /// lights, or as you jump.
    pub fn dusk(&self) -> Option<Colour> {
        let Ending { way, time, .. } = self.shutdown.ending.as_ref()?;
        let dark = match way {
            Way::Window(_) => (time / FADE).min(1.0),
            Way::Button => {
                let out = ((*time / LIGHTS) as usize).min(DARK.len());
                let lights = out.checked_sub(1).map_or(0.0, |out| DARK[out]);
                let black = ((time - GLOW) / FADE).clamp(0.0, 1.0);
                1.0 - (1.0 - lights) * (1.0 - black)
            }
        };
        Some(Colour(NIGHT, dark))
    }

    pub fn shutdown_contents(&self, contents: &mut Contents) {
        let Some(home) = &self.room.home else {
            return;
        };
        let ending = self.shutdown.ending.as_ref();
        let trying = self.shutdown.trying.as_ref().map(|trying| trying.way);
        let pressed = ending.map(|ending| ending.way).or(trying) == Some(Way::Button);
        draw::button(
            &mut contents.props,
            &home.button,
            self.shutdown.cover,
            pressed,
        );
        let Some(Ending { way, time, .. }) = ending else {
            return;
        };
        contents.pointer = None;
        match way {
            Way::Window(_) => contents.iris = Some(iris(*time)),
            Way::Button => {
                let out = (*time / LIGHTS) as usize;
                if out > 0 {
                    let mut night = Night {
                        shade: Colour(SHADE, DARK[out.min(DARK.len()) - 1]),
                        ..Night::default()
                    };
                    draw::glow(&mut night.props, &home.button);
                    contents.night = Some(night);
                }
                let black = ((time - GLOW) / FADE).clamp(0.0, 1.0);
                contents.veil = Some(Colour(NIGHT, black));
            }
        }
    }
}
