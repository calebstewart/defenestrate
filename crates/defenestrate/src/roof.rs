//! On the roof over your home: getting there and back, and the chair.

use crate::{
    app::{Aimed, App, Subject},
    files::nearest_above,
    render::{Contents, roof as draw},
    sound::Noise,
};
use defenestrate_world::{
    camera::Camera,
    roof::{Climb, OPENS, sitting, steps},
    room::Room,
    scan,
    travel::Journey,
    workspace::RoomId,
};
use std::env;

/// The hatch.
#[derive(Default)]
pub struct Hatch {
    /// How far it is open, from 0 to 1, and its ladder down.
    open: f32,
    /// The room below, as you left it. Once its directory is gone nothing else says which
    /// it was.
    home: Option<RoomId>,
}

impl App {
    /// Through the hatch, whichever side of it you are on.
    pub fn use_hatch(&mut self) {
        if self.trip.is_some() {
            return;
        }
        let to = if self.room.is_roof() {
            let Some(home) = self.home_below() else {
                return;
            };
            home
        } else {
            let Some(home) = &self.room.home else {
                return;
            };
            // So that a way out leads back here, wherever you go from up there.
            let below = home.below_hatch();
            self.hatch.home = Some(self.room.id.clone());
            self.remember(below);
            Room::roof()
        };
        self.trip = Some(Journey::Climb(Climb::new(&self.camera, to)));
        self.notice = None;
        self.sounds.play(Noise::Ladder);
        self.stale = true;
    }

    /// The room at home, as it is now. If it is gone you are on your way to what is left.
    fn home_below(&mut self) -> Option<Room> {
        // `scan::home` knows it only while it is there.
        let Some(home) = scan::home().or_else(env::home_dir) else {
            self.notice("You have no home to go to");
            return None;
        };
        let why = match self.look_into(&RoomId::Dir(home.clone())) {
            Ok(room) if room.home.is_some() => return Some(room),
            Ok(_) => "That is not your home any more".into(),
            Err(why) => why,
        };
        let gone = self.hatch.home.take().filter(|_| !home.exists());
        match nearest_above(&home) {
            Some(listing) => {
                self.news = Some(why);
                let room = Room::new(&listing);
                if let Some(old) = gone {
                    self.move_windows(&old, &room.id);
                }
                let landing = Camera::entering(&room);
                self.land(room, landing);
            }
            None => self.notice(why),
        }
        None
    }

    /// Whether you are on the ladder below the hatch, or on your way to it.
    pub fn climbing(&self) -> bool {
        self.trip.as_ref().and_then(Journey::climb).is_some()
    }

    /// Back to where you were, if it is not too late.
    pub fn stop_climbing(&mut self) {
        if let Some(Journey::Climb(climb)) = &mut self.trip {
            climb.turn_back();
        }
    }

    pub fn sit_down(&mut self) {
        self.focus.snap(Subject::Chair, &self.camera, sitting());
        // Webbing creaks much like springs do.
        self.sounds.play(Noise::Bed);
        self.stale = true;
    }

    /// In the chair, and not on your way there.
    pub fn sits(&self) -> bool {
        self.focus.on() == Some(&Subject::Chair) && !self.focus.gliding()
    }

    /// You get up, and go on looking the way you looked.
    pub fn leave_chair(&mut self) {
        if self.focus.on() != Some(&Subject::Chair) {
            return;
        }
        if let Some(floor) = self.focus.floor() {
            self.focus.come_back_to(Camera {
                at: floor.at,
                ..self.camera
            });
        }
    }

    /// Move the hatch on by `dt` seconds.
    pub fn work_hatch(&mut self, dt: f32) {
        let climb = self.trip.as_ref().and_then(Journey::climb);
        if climb.is_some_and(|climb| climb.on_rung(dt)) {
            self.sounds.play(Noise::Step);
        }
        // Or what you still hold, as you arrive or turn back, would take you down at once.
        if climb.is_some() && self.room.is_roof() && self.held.walking() {
            self.refused = Some(RoomId::Roof);
        }
        let by = if climb.is_some() { dt } else { -dt } / OPENS;
        let was = self.hatch.open;
        self.hatch.open = (was + by).clamp(0.0, 1.0);
        if was > 0.0 && self.hatch.open == 0.0 {
            self.sounds.play(Noise::Clunk);
        }
    }

    pub fn hatch_moving(&self) -> bool {
        self.hatch.open != if self.climbing() { 1.0 } else { 0.0 }
    }

    pub fn roof_hint(&self, aimed: &Option<Aimed>) -> Option<String> {
        let hint = match aimed {
            Some(Aimed::Hatch) if self.room.is_roof() => "Click to climb down",
            Some(Aimed::Hatch) => "Click to climb up to the roof",
            Some(Aimed::Chair) => "Click to sit down",
            _ => return None,
        };
        Some(hint.into())
    }

    /// The hatch, and what you aim at of all this.
    pub fn roof_contents(&self, contents: &mut Contents, aimed: &Option<Aimed>) {
        let (open, light) = (self.hatch.open, contents.light);
        let up_there = self.room.is_roof();
        if up_there {
            draw::hatch_above(&mut contents.shining, open, light);
        } else if self.room.home.is_some() {
            let Contents {
                props,
                shining,
                signs,
                ..
            } = contents;
            draw::hatch_below(props, shining, signs, open, light);
            if open > 0.0 {
                draw::steps(props, &steps(open));
            }
        }
        match aimed {
            Some(Aimed::Hatch) => draw::hatch_outline(&mut contents.props, up_there),
            Some(Aimed::Chair) => draw::chair_outline(&mut contents.props),
            _ => {}
        }
    }

    #[cfg(test)]
    pub fn hatch_open(&self) -> f32 {
        self.hatch.open
    }
}
