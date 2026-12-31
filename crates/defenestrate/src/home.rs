//! What you do at home: lie down, and log out.

use crate::{
    app::{App, Subject},
    render::{
        Contents, Night, home as draw,
        mesh::{Colour, Mesh},
    },
    windows::Spot,
};
use defenestrate_world::home::Choice;
use glam::{Vec3, vec2};
use std::{
    f32::consts::PI,
    time::{Duration, Instant},
};

/// Seconds in which you can still turn back from the front door.
const SECOND_THOUGHTS: f32 = 2.0;
/// How far away from it you must step to do so.
const STEP: f32 = 0.5;
/// How long apps get to close before you stay after all.
const PATIENCE: Duration = Duration::from_secs(4);
/// A night's sleep, in seconds.
const NIGHT: f32 = 2.4;
/// Seconds for the light to go down when you lie down.
const DUSK: f32 = 0.2;

/// On your way out of the front door.
pub struct Leaving {
    /// Where you stood when you set off.
    from: Vec3,
    time: f32,
    /// When the apps were asked to close. After that there is no turning back,
    /// but any of them can keep you in.
    asked: Option<Instant>,
}

/// In bed.
#[derive(Default)]
pub struct Rest {
    /// How far the lights are down, from 0 to 1.
    dusk: f32,
    /// How long you have slept, and what you hear on waking up.
    asleep: Option<(f32, &'static str)>,
}

impl App {
    pub fn log_out(&mut self) {
        if self.leaving.is_none() {
            self.leaving = Some(Leaving {
                from: self.camera.at,
                time: 0.0,
                asked: None,
            });
            self.stale = true;
        }
    }

    /// Whether the apps have been asked to close, so that you must wait.
    pub fn packing(&self) -> bool {
        self.leaving.as_ref().is_some_and(|l| l.asked.is_some())
    }

    fn leave_world(&mut self, dt: f32) {
        let (Some(leaving), Some(home)) = (&mut self.leaving, &self.room.home) else {
            self.leaving = None;
            return;
        };
        if let Some(asked) = leaving.asked {
            let late = asked.elapsed() > PATIENCE;
            match self.windows.iter().map(|w| w.id).next() {
                None => self.quit = true,
                Some(id) if late => self.stay_for(id),
                Some(_) => {}
            }
            return;
        }
        let door = home.front_door.centre;
        if self.camera.at.distance(door) > leaving.from.distance(door) + STEP {
            self.leaving = None;
            self.notice("You stay");
            return;
        }
        leaving.time += dt;
        if leaving.time >= SECOND_THOUGHTS {
            leaving.asked = Some(Instant::now());
            for window in &mut self.windows {
                // Dialogs go with their windows.
                if !matches!(window.spot, Spot::Over(_)) {
                    window.toplevel().send_close();
                    window.thrown = Some(Instant::now());
                }
            }
        }
    }

    /// This window will not close, so nobody leaves.
    pub fn stay_for(&mut self, id: crate::app::Id) {
        self.leaving = None;
        for window in &mut self.windows {
            window.thrown = None;
        }
        let Some(window) = self.window(id) else {
            return;
        };
        let title = window.title();
        let room = crate::files::pretty(&window.room);
        self.notice(format!("{title} in {room} is not ready to close"));
    }

    pub fn go_to_bed(&mut self) {
        let Some(home) = &self.room.home else {
            return;
        };
        let view = home.lying();
        self.focus.snap(Subject::Bed, &self.camera, view);
        self.cursor = vec2(0.5, 0.5);
        self.rest = Rest::default();
        self.stale = true;
    }

    /// Whether you can choose anything: not while lying down or asleep.
    pub fn in_bed(&self) -> bool {
        self.focus.on() == Some(&Subject::Bed)
            && !self.focus.gliding()
            && self.rest.asleep.is_none()
    }

    /// The sign the mouse is on.
    fn choice(&self) -> Option<Choice> {
        let home = self.room.home.as_ref().filter(|_| self.in_bed())?;
        let way = self.camera.through(self.cursor, self.view_size());
        home.choice(&self.camera, way)
    }

    /// Sleeping does nothing to the computer yet: it only pretends.
    pub fn choose_in_bed(&mut self) {
        if !self.in_bed() {
            return;
        }
        match self.choice() {
            Some(Choice::Sleep) => self.rest.asleep = Some((0.0, "Good morning")),
            Some(Choice::GetUp) | None => self.release(),
        }
        self.stale = true;
    }

    /// It is the middle of the night, and what went before was a dream.
    pub fn wake_up(&mut self, waking: &'static str) {
        self.release();
        self.focus.let_go();
        let Some(home) = &self.room.home else {
            // It went while you were on your way out.
            self.camera.settle(&self.room);
            return;
        };
        self.camera = home.beside_bed();
        self.focus.snap(Subject::Bed, &self.camera, home.lying());
        // You are there already.
        self.focus.advance(&mut self.camera, f32::INFINITY);
        self.cursor = vec2(0.5, 0.5);
        self.rest = Rest {
            dusk: 1.0,
            asleep: Some((NIGHT / 2.0, waking)),
        };
    }

    /// Whether you are asleep, and nothing you do matters.
    pub fn asleep(&self) -> bool {
        self.rest.asleep.is_some()
    }

    /// Move whatever you are up to at home on by `dt` seconds.
    pub fn live(&mut self, dt: f32) {
        if self.leaving.is_some() {
            self.leave_world(dt);
        }
        self.shut_down(dt);
        let down = self.focus.on() == Some(&Subject::Bed) && !self.focus.gliding();
        let by = if down { dt } else { -dt } / DUSK;
        self.rest.dusk = (self.rest.dusk + by).clamp(0.0, 1.0);
        if let Some((time, waking)) = &mut self.rest.asleep {
            *time += dt;
            if *time >= NIGHT {
                let waking = *waking;
                self.rest.asleep = None;
                self.release();
                self.notice(waking);
            }
        }
    }

    pub fn living(&self) -> bool {
        self.leaving.is_some()
            || self.shutdown.moving()
            || self.rest.asleep.is_some()
            || (self.rest.dusk > 0.0 && self.rest.dusk < 1.0)
            // It has only just become time for the lights to go down, or up.
            || (self.in_bed() != (self.rest.dusk > 0.0))
    }

    pub fn home_contents(&self, contents: &mut Contents) {
        if self.rest.dusk > 0.0 {
            let mut night = Night {
                shade: Colour(0x161230, 0.62 * self.rest.dusk),
                props: Mesh::default(),
                signs: Vec::new(),
            };
            if let Some(home) = self.room.home.as_ref().filter(|_| self.in_bed()) {
                let (m, signs) = (&mut night.props, &mut night.signs);
                draw::choices(m, signs, home, self.choice());
            }
            contents.night = Some(night);
        }
        if let Some((time, _)) = self.rest.asleep {
            let dark = (time / NIGHT * PI).sin().max(0.0);
            contents.veil = Some(Colour(0x080614, (dark * 1.2).min(1.0)));
        }
        if let Some(leaving) = &self.leaving {
            // Out into the daylight.
            let light = (leaving.time / SECOND_THOUGHTS).min(1.0) * 0.9;
            contents.veil = Some(Colour(0xfffaec, light));
        }
    }

    /// What to say at the bottom of the screen on your way out.
    pub fn farewell(&self) -> Option<&'static str> {
        let leaving = self.leaving.as_ref()?;
        Some(match leaving.asked {
            None => "Logging out. Step back to stay",
            Some(_) => "Closing your windows",
        })
    }
}
