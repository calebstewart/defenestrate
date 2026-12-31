//! Firing the portal gun, and the portal between here and home.

use crate::{
    app::App,
    lift::look_in,
    render::{Contents, gun as draw},
    sound::Noise,
};
use defenestrate_world::{
    camera::Camera,
    gun::{Spot, shoot},
    hands::Item,
    room::{Place, Room},
    scan,
    travel::{Journey, Trip},
    workspace::RoomId,
};
use glam::Vec3;

/// Seconds for a shot to land, for the portal to open, and for the gun to come
/// back down.
const FLY: f32 = 0.16;
const OPEN: f32 = 0.25;
const KICK: f32 = 0.25;

/// The open portal. One end is where you fired, the other in the home room.
pub struct Gate {
    /// Where you fired.
    pub room: RoomId,
    pub spot: Spot,
    /// The window spots there that it takes up.
    pub covers: Vec<usize>,
    /// Seconds since it opened.
    age: f32,
}

/// A shot on its way.
pub struct Bolt {
    to: Vec3,
    /// What it opens there, or why it does not.
    then: Result<Spot, &'static str>,
    time: f32,
}

impl App {
    fn armed(&self) -> bool {
        self.hands.held() == Item::Gun
    }

    pub fn fire(&mut self) {
        if !self.walking() || !self.armed() || self.bolt.is_some() {
            return;
        }
        let cards = self.waiting_here().into_iter().map(|(_, place)| place);
        let hung: Vec<Place> = self.hung().map(|w| self.place(w)).chain(cards).collect();
        let (to, spot) = shoot(&self.camera, &self.room, &hung);
        self.kick = 1.0;
        self.sounds.play(Noise::Gun);
        self.bolt = Some(if self.room.home.is_some() {
            Bolt {
                // The foyer has walls of its own.
                to: self.camera.at + self.camera.forward() * 3.0,
                then: Err("You are home already"),
                time: 0.0,
            }
        } else {
            Bolt {
                to,
                then: spot.ok_or("No room for a portal there"),
                time: 0.0,
            }
        });
    }

    /// Move the shot, the gun and the portal on by `dt` seconds.
    pub fn work_gun(&mut self, dt: f32) {
        self.kick = (self.kick - dt / KICK).max(0.0);
        if let Some(gate) = &mut self.gate {
            gate.age += dt;
        }
        let Some(bolt) = &mut self.bolt else {
            return;
        };
        bolt.time += dt;
        if bolt.time < FLY {
            return;
        }
        match self.bolt.take().map(|bolt| bolt.then) {
            Some(Ok(spot)) => {
                self.sounds.play(Noise::Gate);
                self.gate = Some(Gate {
                    room: self.room.id.clone(),
                    spot,
                    covers: Vec::new(),
                    age: 0.0,
                });
                self.check_gate();
            }
            Some(Err(why)) => {
                self.sounds.play(Noise::Fizz);
                self.notice(why);
            }
            None => {}
        }
    }

    /// The end of the portal in this room, and where that leads.
    pub fn gate_here(&self) -> Option<(Spot, draw::End, RoomId)> {
        let gate = self.gate.as_ref()?;
        if gate.room == self.room.id {
            return Some((gate.spot, draw::End::Out, scan::home()?.into()));
        }
        let home = self.room.home.as_ref()?;
        let spot = Spot::Wall(home.way_back);
        Some((spot, draw::End::Home, gate.room.clone()))
    }

    /// The room changed: a directory's door matters more than a portal.
    pub fn check_gate(&mut self) {
        let Some(gate) = self.gate.as_mut().filter(|g| g.room == self.room.id) else {
            return;
        };
        if !gate.spot.fits(&self.room) {
            self.gate = None;
            return;
        }
        let slots = self.room.slots.iter().enumerate();
        let covered = slots.filter(|(_, slot)| gate.spot.covers(slot));
        gate.covers = covered.map(|(i, _)| i).collect();
    }

    /// Step through, to the other end.
    pub fn through_gate(&mut self) {
        if self.trip.is_some() {
            return;
        }
        let Some((spot, end, to)) = self.gate_here() else {
            return;
        };
        let Some(to) = to.dir() else {
            return;
        };
        match look_in(to) {
            Ok(listing) => {
                let room = Room::new(&listing);
                let landing = match (end, &self.gate) {
                    (draw::End::Home, Some(gate)) => gate.spot.after(&room),
                    // Not out of a door, even if one leads to where you were.
                    _ => Camera::entering(&room),
                };
                let mut trip = Trip::towards(&self.camera, spot.before(&self.camera), room);
                trip.landing = Some(landing);
                self.sounds.play(Noise::Portal);
                self.trip = Some(Journey::Walk(trip));
                self.stale = true;
            }
            Err((why, _)) => {
                self.gate = None;
                self.sounds.play(Noise::Refused);
                self.notice(why);
            }
        }
    }

    /// Whether any of it needs another frame soon.
    pub fn shooting(&self) -> bool {
        // The portal never stops turning, but that only matters if you see it.
        let turning = self.gate_here().is_some_and(|(spot, ..)| {
            let offset = spot.quad().centre - self.camera.at;
            offset.dot(self.camera.forward()) > -1.0
                && self.room.in_sight(self.camera.at, spot.quad().centre)
        });
        self.kick > 0.0 || self.bolt.is_some() || turning
    }

    pub fn gun_contents(&self, contents: &mut Contents) {
        let m = &mut contents.props;
        if let (Some((spot, end, _)), Some(gate)) = (self.gate_here(), &self.gate) {
            let grown = (gate.age / OPEN).min(1.0);
            draw::portal(m, &spot.quad(), end, grown, self.time().as_secs_f32());
        }
        if self.hands.shown() != Item::Gun || self.arms.away() {
            return;
        }
        let grip = self.arms.grip(&self.camera, self.kick);
        draw::gun(m, &grip, self.kick > 0.4);
        if let Some(bolt) = &self.bolt {
            let at = grip.muzzle().lerp(bolt.to, (bolt.time / FLY).min(1.0));
            draw::bolt(m, at, self.camera.at);
        }
    }
}
