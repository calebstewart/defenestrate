//! Firing the portal guns, the portal they open, and the way out of a
//! workspace.

use crate::{
    app::App,
    files::{called, nearest_above},
    lift::look_in,
    render::{
        Contents,
        gun::{self as draw, Eye, Palette},
    },
    sound::Noise,
};
use defenestrate_world::{
    camera::Camera,
    gun::{Gun, Spot, shoot},
    hands::Item,
    room::{Place, Quad, Room},
    scan,
    travel::{Journey, Trip, before},
    workspace::RoomId,
};
use glam::Vec3;
use std::path::{Path, PathBuf};

/// Seconds for a shot to land, for the portal to open, and for the gun to come
/// back down.
const FLY: f32 = 0.16;
const OPEN: f32 = 0.25;
const KICK: f32 = 0.25;

/// The open portal. There is one at a time, whichever gun opened it.
pub struct Gate {
    gun: Gun,
    /// Where you fired.
    pub room: RoomId,
    pub spot: Spot,
    /// The window spots there that it takes up.
    pub covers: Vec<usize>,
    /// Seconds since it opened.
    age: f32,
}

/// An end of a portal in the room you are in.
pub struct Mouth {
    pub spot: Spot,
    pub to: RoomId,
    /// It leads back to where you fired, rather than away from there.
    pub back: bool,
    gun: Gun,
}

/// The last directory you were in, and where you come out when you go back.
pub struct Left {
    pub dir: PathBuf,
    pub landing: Camera,
}

/// A shot on its way.
pub struct Bolt {
    to: Vec3,
    /// What it opens there, or why it does not.
    then: Result<Spot, String>,
    gun: Gun,
    time: f32,
}

impl Gate {
    /// One as if `gun` had just opened it at `spot` in `room`.
    pub fn new(gun: Gun, room: RoomId, spot: Spot) -> Gate {
        Gate {
            gun,
            room,
            spot,
            covers: Vec::new(),
            age: 0.0,
        }
    }
}

impl App {
    /// The gun in your hands.
    fn armed(&self) -> Option<Gun> {
        match self.hands.held() {
            Item::Gun(gun) => Some(gun),
            _ => None,
        }
    }

    pub fn fire(&mut self) {
        let Some(gun) = self
            .armed()
            .filter(|_| self.walking() && self.bolt.is_none())
        else {
            return;
        };
        self.kick = 1.0;
        self.sounds.play(Noise::Gun);
        let there = match gun {
            Gun::Home => self.room.home.is_some(),
            Gun::Workspace(workspace) => self.room.id.workspace() == Some(workspace),
        };
        let (to, then) = if self.room.is_roof() {
            let to = self.camera.at + self.camera.forward() * 12.0;
            (to, Err("There is no wall up here for a portal".into()))
        } else if there {
            let why = match gun {
                Gun::Home => "You are home already".into(),
                Gun::Workspace(_) => format!("You are in {} already", called(&self.room.id)),
            };
            // The foyer has walls of its own.
            (self.camera.at + self.camera.forward() * 3.0, Err(why))
        } else {
            let cards = self.waiting_here().into_iter().map(|(_, place)| place);
            let hung: Vec<Place> = self.hung().map(|w| self.place(w)).chain(cards).collect();
            let (to, spot) = shoot(&self.camera, &self.room, &hung);
            (to, spot.ok_or_else(|| "No room for a portal there".into()))
        };
        let time = 0.0;
        self.bolt = Some(Bolt {
            to,
            then,
            gun,
            time,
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
        match self.bolt.take().map(|bolt| (bolt.gun, bolt.then)) {
            Some((gun, Ok(spot))) => {
                self.sounds.play(Noise::Gate);
                self.gate = Some(Gate {
                    gun,
                    room: self.room.id.clone(),
                    spot,
                    covers: Vec::new(),
                    age: 0.0,
                });
                self.check_gate();
            }
            Some((_, Err(why))) => {
                self.sounds.play(Noise::Fizz);
                self.notice(why);
            }
            None => {}
        }
    }

    /// The end of the portal in this room.
    pub fn gate_here(&self) -> Option<Mouth> {
        let gate = self.gate.as_ref()?;
        let gun = gate.gun;
        if gate.room == self.room.id {
            let to = match gun {
                Gun::Home => scan::home()?.into(),
                Gun::Workspace(workspace) => RoomId::Workspace(workspace),
            };
            return Some(Mouth {
                spot: gate.spot,
                to,
                back: false,
                gun,
            });
        }
        // A workspace has a way out of its own.
        let home = self.room.home.as_ref().filter(|_| gun == Gun::Home)?;
        Some(Mouth {
            spot: Spot::Wall(home.way_back),
            to: gate.room.clone(),
            back: true,
            gun,
        })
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
        let Some(mouth) = self.gate_here() else {
            return;
        };
        match self.look_into(&mouth.to) {
            Ok(room) => {
                let landing = match &self.gate {
                    Some(gate) if mouth.back => gate.spot.after(&room),
                    // Not out of a door, even if one leads to where you were.
                    _ => Camera::entering(&room),
                };
                self.remember(mouth.spot.after(&self.room));
                let door = mouth.spot.before(&self.camera);
                self.step_through(door, room, landing);
            }
            Err(why) => {
                self.sounds.play(Noise::Fizz);
                self.gate = None;
                self.notice(why);
            }
        }
    }

    fn step_through(&mut self, door: Camera, room: Room, landing: Camera) {
        self.sounds.play(Noise::Portal);
        let mut trip = Trip::towards(&self.camera, door, room);
        trip.landing = Some(landing);
        self.trip = Some(Journey::Walk(trip));
        self.stale = true;
    }

    /// A room to go to, or why you cannot.
    pub fn look_into(&self, id: &RoomId) -> Result<Room, String> {
        match id {
            RoomId::Dir(path) => match look_in(path) {
                Ok(listing) => Ok(Room::new(&listing)),
                Err((why, _)) => Err(why),
            },
            RoomId::Workspace(workspace) => {
                let left = self.left.as_ref().map(|left| left.dir.clone());
                let here = self.room.id.dir().map(Path::to_owned);
                let back = here.or(left).or_else(scan::home);
                let back = back.unwrap_or_else(|| "/".into());
                Ok(Room::workspace(*workspace, back))
            }
            RoomId::Roof => Ok(Room::roof()),
            RoomId::Servers => self.server_room(),
        }
    }

    /// You are about to leave. If this is a directory, the way out of a
    /// workspace brings you back, to `landing`.
    pub fn remember(&mut self, landing: Camera) {
        if let Some(dir) = self.room.id.dir() {
            let dir = dir.to_owned();
            self.left = Some(Left { dir, landing });
        }
    }

    /// Out of a workspace, to the last directory you were in. If that is no
    /// longer there, to the nearest one above it that is.
    pub fn way_out(&mut self, place: &Place, to: &Path) {
        let (room, landing) = match self.look_into(&RoomId::Dir(to.to_owned())) {
            Ok(room) => {
                let left = self.left.as_ref().filter(|left| left.dir == to);
                let mut landing = left.map_or(Camera::entering(&room), |left| left.landing);
                // Someone may have made a room of it with less floor.
                landing.settle(&room);
                (room, landing)
            }
            Err(why) => {
                let Some(listing) = nearest_above(to) else {
                    self.sounds.play(Noise::Refused);
                    return self.notice(why);
                };
                self.news = Some(why);
                let room = Room::new(&listing);
                let landing = Camera::entering(&room);
                (room, landing)
            }
        };
        self.step_through(before(place), room, landing);
    }

    /// Every portal that turns in this room.
    fn portals(&self) -> impl Iterator<Item = (Quad, Eye, Palette, f32)> {
        let gate = self.gate_here().zip(self.gate.as_ref());
        let gate = gate.map(|(mouth, gate)| {
            let eye = match mouth.gun {
                _ if mouth.back => Eye::Back,
                Gun::Home => Eye::House,
                Gun::Workspace(workspace) => Eye::Number(workspace.number()),
            };
            let grown = (gate.age / OPEN).min(1.0);
            (mouth.spot.quad(), eye, Palette::for_gun(mouth.gun), grown)
        });
        let out = self.room.way_out.as_ref().zip(self.room.id.workspace());
        let out = out.map(|(way, which)| (way.place.quad(), Eye::Back, Palette::of(which), 1.0));
        gate.into_iter().chain(out)
    }

    /// Whether any of it needs another frame soon.
    pub fn shooting(&self) -> bool {
        // A portal never stops turning, but that only matters if you see it.
        let turning = self.portals().any(|(quad, ..)| {
            let offset = quad.centre - self.camera.at;
            offset.dot(self.camera.forward()) > -1.0
                && self.room.in_sight(self.camera.at, quad.centre)
        });
        self.kick > 0.0 || self.bolt.is_some() || turning
    }

    pub fn gun_contents(&self, contents: &mut Contents) {
        let m = &mut contents.props;
        for (quad, eye, palette, grown) in self.portals() {
            draw::portal(m, &quad, eye, &palette, grown, self.time().as_secs_f32());
        }
        let Item::Gun(gun) = self.hands.shown() else {
            return;
        };
        if self.arms.away() {
            return;
        }
        let grip = self.arms.grip(&self.camera, self.kick);
        draw::gun(m, &grip, gun, self.kick > 0.4);
        if let Some(bolt) = &self.bolt {
            let at = grip.muzzle().lerp(bolt.to, (bolt.time / FLY).min(1.0));
            draw::bolt(m, at, self.camera.at, &Palette::for_gun(bolt.gun));
        }
    }
}
