//! Shutting down: out of the home room's window, or with the red button.
//!
//! Both only pretend. Your apps stay open, the picture goes black, and you wake
//! up in bed. Nothing here touches the computer.

use crate::{
    app::{Aimed, App, Subject},
    render::{Contents, Night, home as draw, mesh::Colour},
    sound::{Noise, passed},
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

const SHADE: u32 = 0x0b0818;
const NIGHT: u32 = 0x080614;

#[derive(Default)]
pub struct Shutdown {
    /// When you climbed up to the window.
    climbed: Option<Instant>,
    /// How far the button's cover is open, from 0 to 1.
    cover: f32,
    lifted: Option<Lifted>,
    ending: Option<Ending>,
}

/// The cover is up.
struct Lifted {
    since: Instant,
    /// How far from the button you were.
    from: f32,
    /// How long you have been looking elsewhere.
    astray: f32,
}

/// There is no way back.
struct Ending {
    way: Way,
    time: f32,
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
        self.ending.is_some() || self.lifted.is_some() || self.cover > 0.0
    }
}

impl App {
    /// Whether you are shutting down, and nothing you do matters.
    pub fn ending(&self) -> bool {
        self.shutdown.ending.is_some()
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
        self.shutdown.ending = Some(Ending { way, time: 0.0 });
    }

    pub fn climb_out(&mut self) {
        let view = on_sill(&self.room.outside);
        self.focus.snap(Subject::Sill, &self.camera, view);
        self.shutdown.climbed = Some(Instant::now());
    }

    /// Clicked again, up at the window.
    pub fn jump(&mut self) {
        let climbed = self.shutdown.climbed;
        let sure = climbed.is_some_and(|at| at.elapsed() >= DOUBLE_CLICK);
        if sure && !self.focus.gliding() && !self.ending() {
            self.sounds.play(Noise::Jump);
            self.end(Way::Window(self.room.outside));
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
                    since: Instant::now(),
                    from: self.camera.at.distance(home.button.centre),
                    astray: 0.0,
                });
            }
            Some(lifted) if lifted.since.elapsed() >= DOUBLE_CLICK => {
                self.sounds.play(Noise::RedPress);
                self.end(Way::Button);
            }
            Some(_) => {}
        }
    }

    /// Move the cover, or the end, on by `dt` seconds.
    pub fn shut_down(&mut self, dt: f32) {
        if let Some(ending) = &mut self.shutdown.ending {
            ending.time += dt;
            let goes = |step: usize| passed(ending.time, dt, LIGHTS * step as f32);
            if ending.way == Way::Button && (1..=DARK.len()).any(goes) {
                self.sounds.play(Noise::Light);
            }
            if ending.over() {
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
        let up = self.focus.on() == Some(&Subject::Sill);
        // The last warning goes before anything else there is to say.
        let last = match aimed {
            _ if self.ending() => return None,
            _ if up => Some("Click to jump and shut down. Step back to stay"),
            Some(Aimed::Button) if self.shutdown.lifted.is_some() => {
                Some("Click to shut down. Step back to stay")
            }
            _ => None,
        };
        let first = match aimed {
            Some(Aimed::Outside) => Some("Click to climb out and shut down"),
            Some(Aimed::Button) => Some("Click to lift the cover"),
            _ => None,
        };
        let own = |hint: &str| hint.to_owned();
        last.map(own).or(notice).or(first.map(own))
    }

    /// How dark the other displays are while you shut down: they go with the
    /// lights, or as you jump.
    pub fn dusk(&self) -> Option<Colour> {
        let Ending { way, time } = self.shutdown.ending.as_ref()?;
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
        let pressed = ending.is_some_and(|e| e.way == Way::Button);
        draw::button(
            &mut contents.props,
            &home.button,
            self.shutdown.cover,
            pressed,
        );
        let Some(Ending { way, time }) = ending else {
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
