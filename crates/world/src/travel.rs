//! Leaving through a door or portal, and arriving somewhere else.

use crate::{
    camera::{BODY, Camera, EYE, SPEED},
    hop::HEIGHT,
    lift::Ride,
    roof::Climb,
    room::{Look, Place, Room},
    workspace::RoomId,
};
use glam::vec2;
use std::path::Path;

/// How long the picture takes to fade out, and again to fade in.
pub(crate) const FADE: f32 = 0.16;

#[derive(Debug, Clone, PartialEq)]
pub struct Exit {
    /// For the lift down and the front door, the room they are in.
    pub to: RoomId,
    pub place: Place,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Door,
    Portal,
    /// A portal whose target is missing.
    Boarded,
    /// `../`, when the directory above has a lift.
    LiftUp,
    /// The lift with the board in it.
    LiftDown,
    /// Out of a workspace.
    WayOut,
    /// Out of the home room, and so out of this world.
    FrontDoor,
    /// Beside the bed, to the server room.
    Servers,
}

impl Room {
    /// Every way out.
    pub fn exits(&self) -> impl Iterator<Item = Exit> + '_ {
        let doors = self.doors.iter().map(|d| Exit {
            to: d.to.clone().into(),
            place: d.place,
            kind: if d.lift { Kind::LiftUp } else { Kind::Door },
        });
        let portals = self.portals.iter().map(|p| Exit {
            to: p.to.clone().into(),
            place: p.place,
            kind: if p.broken {
                Kind::Boarded
            } else {
                Kind::Portal
            },
        });
        let lift = self.lift.iter().map(|lift| Exit {
            to: self.id.clone(),
            place: lift.place,
            kind: Kind::LiftDown,
        });
        let front = self.home.iter().map(|home| Exit {
            to: self.id.clone(),
            place: home.front_door,
            kind: Kind::FrontDoor,
        });
        let servers = self.home.iter().map(|home| Exit {
            to: RoomId::Servers,
            place: home.servers,
            kind: Kind::Servers,
        });
        let out = self.way_out.iter().map(|way| Exit {
            to: way.to.clone().into(),
            place: way.place,
            kind: Kind::WayOut,
        });
        let ways = doors.chain(portals).chain(lift).chain(front);
        ways.chain(servers).chain(out)
    }

    /// The way out you are walking into, if any.
    pub fn walked_into(&self, camera: &Camera, ahead: f32, right: f32) -> Option<Exit> {
        self.exits()
            .find(|exit| camera.walks_into(&exit.place, ahead, right))
    }
}

impl Camera {
    /// Whether you stand right at a place and walk towards it.
    pub(crate) fn walks_into(&self, place: &Place, ahead: f32, right: f32) -> bool {
        let normal = place.normal();
        let offset = self.at - place.centre;
        let towards = -self.heading(ahead, right).dot(vec2(normal.x, normal.z));
        towards > 0.4
            && (0.0..BODY + 0.08).contains(&offset.dot(normal))
            && offset.dot(place.right()).abs() < place.size.x / 2.0
    }
}

/// Standing in front of a place, looking at it.
pub fn before(place: &Place) -> Camera {
    let mut at = place.centre + place.normal() * (BODY + 0.05);
    at.y = EYE;
    Camera {
        at,
        yaw: (-place.angle).rem_euclid(std::f32::consts::TAU),
        pitch: 0.0,
    }
}

/// Having just come out of a place, with your back to it.
pub fn out_of(place: &Place) -> Camera {
    let mut camera = before(place);
    camera.at += place.normal() * 0.35;
    camera.look(std::f32::consts::PI, 0.0);
    camera
}

/// Where you stand on arriving. Going up, you come out of the door or lift you
/// would have gone down by. Otherwise you come in at the entrance.
pub fn arrive(room: &Room, from: &RoomId) -> Camera {
    if let Some(home) = &room.home {
        match from {
            RoomId::Roof => return home.below_hatch(),
            RoomId::Servers => return out_of(&home.servers),
            RoomId::Dir(_) | RoomId::Workspace(_) => {}
        }
    }
    let Some(from) = from.dir() else {
        return Camera::entering(room);
    };
    let above = room.id.dir().and_then(Path::parent);
    let came_by = room
        .doors
        .iter()
        .find(|door| door.to == from && above != Some(from));
    let by_lift = || {
        let listed = room
            .stops
            .iter()
            .any(|s| s.look == Look::Plain && s.to == from);
        room.lift.filter(|_| listed).map(|lift| lift.place)
    };
    match came_by.map(|door| door.place).or_else(by_lift) {
        Some(place) => out_of(&place),
        None => Camera::entering(room),
    }
}

/// On the way between rooms: up to the door, then a fade out and in.
#[derive(Debug, Clone)]
pub struct Trip {
    from: Camera,
    door: Camera,
    walk: f32,
    time: f32,
    /// The room ahead, until you are in it.
    to: Option<Room>,
    /// Where you come out, if not where you usually would.
    pub landing: Option<Camera>,
    /// Whether a door falls shut behind you.
    pub shuts: bool,
}

impl Trip {
    pub fn new(camera: &Camera, exit: &Place, to: Room) -> Trip {
        Trip::towards(camera, before(exit), to)
    }

    /// To where the view is `door`, and then on.
    pub fn towards(camera: &Camera, door: Camera, to: Room) -> Trip {
        let distance = (door.at - camera.at).length();
        // In the middle of a hop you come down first, however near the door is.
        let landing = (camera.at.y - EYE).clamp(0.0, HEIGHT) * 0.6;
        Trip {
            from: *camera,
            door,
            walk: (distance / (SPEED * 2.5)).min(0.6).max(landing),
            time: 0.0,
            to: Some(to),
            landing: None,
            shuts: false,
        }
    }

    /// Move along. Returns the new room at the moment you step into it.
    pub fn advance(&mut self, dt: f32) -> Option<Room> {
        self.time += dt;
        if self.time >= self.walk + FADE {
            return self.to.take();
        }
        None
    }

    /// Your view on the way to the door, or `None` if you stay put.
    pub fn camera(&self) -> Option<Camera> {
        let there = self.time / self.walk;
        (self.time < self.walk).then(|| Camera::between(&self.from, &self.door, there))
    }

    /// How dark the picture is, from 0 to 1.
    pub fn darkness(&self) -> f32 {
        (1.0 - (self.time - self.walk - FADE).abs() / FADE).clamp(0.0, 1.0)
    }

    pub fn done(&self) -> bool {
        self.to.is_none() && self.time >= self.walk + 2.0 * FADE
    }
}

/// On the way between rooms, by whatever means.
#[derive(Debug, Clone)]
pub enum Journey {
    Walk(Trip),
    Ride(Ride),
    /// Up to the roof, or down from it.
    Climb(Climb),
}

impl Journey {
    /// Move along. Returns the new room at the moment you change to it.
    pub fn advance(&mut self, dt: f32) -> Option<Room> {
        match self {
            Journey::Walk(trip) => trip.advance(dt),
            Journey::Ride(ride) => ride.advance(dt),
            Journey::Climb(climb) => climb.advance(dt),
        }
    }

    /// Your view, given the room you are now in, or `None` if you stay put.
    pub fn camera(&self, room: &Room) -> Option<Camera> {
        match self {
            Journey::Walk(trip) => trip.camera(),
            Journey::Ride(ride) => Some(ride.camera(room)),
            Journey::Climb(climb) => Some(climb.camera()),
        }
    }

    pub fn darkness(&self) -> f32 {
        match self {
            Journey::Walk(trip) => trip.darkness(),
            Journey::Ride(ride) => ride.darkness(),
            Journey::Climb(climb) => climb.darkness(),
        }
    }

    pub fn done(&self) -> bool {
        match self {
            Journey::Walk(trip) => trip.done(),
            Journey::Ride(ride) => ride.done(),
            Journey::Climb(climb) => climb.done(),
        }
    }

    pub fn ride(&self) -> Option<&Ride> {
        match self {
            Journey::Walk(_) | Journey::Climb(_) => None,
            Journey::Ride(ride) => Some(ride),
        }
    }

    pub fn climb(&self) -> Option<&Climb> {
        match self {
            Journey::Climb(climb) => Some(climb),
            Journey::Walk(_) | Journey::Ride(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{Entry, Kind as Entered, Listing};

    fn room(path: &str, dirs: &[&str]) -> Room {
        Room::new(&Listing {
            path: path.into(),
            entries: dirs
                .iter()
                .map(|name| Entry {
                    name: name.into(),
                    kind: Entered::Dir,
                })
                .collect(),
            crowded_above: false,
            home: false,
        })
    }

    #[test]
    fn walking_at_any_door_leads_through_it() {
        let many: Vec<String> = (0..20).map(|i| format!("d{i:02}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        for dirs in [&["a", "b", "c", "d", "e", "f"][..], &many] {
            let room = room("/x", dirs);
            for exit in room.exits() {
                let mut camera = before(&exit.place);
                camera.at += exit.place.normal() * 0.6;
                let mut found = None;
                for _ in 0..60 {
                    camera.walk(&room, 1.0, 0.0, 1.0 / 60.0);
                    found = found.or(room.walked_into(&camera, 1.0, 0.0));
                }
                assert_eq!(found.expect("reached it"), exit);
                // Backing away from it, or standing there, does not.
                assert_eq!(room.walked_into(&camera, -1.0, 0.0), None);
                assert_eq!(room.walked_into(&camera, 0.0, 0.0), None);
            }
        }
    }

    #[test]
    fn going_up_you_come_out_of_the_right_door() {
        let up = room("/x", &["a", "b"]);
        let camera = arrive(&up, &RoomId::Dir("/x/b".into()));
        let door = up.doors[1].place;
        assert!((camera.at - door.centre).length() < 1.5);
        assert!(camera.forward().dot(door.normal()) > 0.99);
        assert_eq!(up.walked_into(&camera, 1.0, 0.0), None);

        let many: Vec<String> = (0..20).map(|i| format!("d{i:02}")).collect();
        let large = room("/x", &many.iter().map(String::as_str).collect::<Vec<_>>());
        let lift = out_of(&large.lift.unwrap().place);
        assert_eq!(arrive(&large, &RoomId::Dir("/x/d07".into())), lift);
        assert_eq!(
            arrive(&large, &RoomId::Dir("/x/gone".into())),
            Camera::entering(&large)
        );

        // Going down, and through portals, you come in at the entrance.
        assert_eq!(arrive(&up, &RoomId::Dir("/".into())), Camera::entering(&up));
        assert_eq!(
            arrive(&up, &RoomId::Dir("/else".into())),
            Camera::entering(&up)
        );
    }

    #[test]
    fn a_trip_changes_rooms_in_the_dark() {
        let here = room("/x", &["a"]);
        let camera = Camera::entering(&here);
        let mut trip = Trip::new(&camera, &here.doors[0].place, room("/x/a", &[]));
        let mut arrived = 0;
        for _ in 0..600 {
            if trip.advance(1.0 / 60.0).is_some() {
                arrived += 1;
                assert!(trip.darkness() > 0.85, "{}", trip.darkness());
            }
            if trip.done() {
                break;
            }
        }
        assert_eq!(arrived, 1);
        assert!(trip.done());
        assert_eq!(trip.darkness(), 0.0);
    }

    #[test]
    fn a_trip_from_mid_air_lands_first() {
        let here = room("/x", &["a"]);
        let door = before(&here.doors[0].place);
        // Right at the door, and on the spot anywhere else.
        for ground in [door, Camera::entering(&here)] {
            let mut camera = ground;
            camera.at.y += HEIGHT;
            let mut trip = Trip::towards(&camera, ground, room("/x/a", &[]));
            let mut last = camera.at.y;
            while let Some(view) = trip.camera() {
                assert!((0.0..0.06).contains(&(last - view.at.y)), "a jolt");
                assert_eq!(trip.darkness(), 0.0);
                last = view.at.y;
                trip.advance(1.0 / 60.0);
            }
            assert!(last - EYE < 0.02, "still at {last}");
        }
    }
}
