//! Leaving through a door or portal, and arriving somewhere else.

use crate::{
    camera::{BODY, Camera, EYE, SPEED},
    room::{Place, Room},
};
use glam::vec2;
use std::path::{Path, PathBuf};

/// How long the picture takes to fade out, and again to fade in.
const FADE: f32 = 0.16;

#[derive(Debug, Clone, PartialEq)]
pub struct Exit {
    pub to: PathBuf,
    pub place: Place,
    pub portal: bool,
    pub broken: bool,
}

impl Room {
    /// Every way out: the doors, then the portals.
    pub fn exits(&self) -> impl Iterator<Item = Exit> + '_ {
        let doors = self.doors.iter().map(|d| Exit {
            to: d.to.clone(),
            place: d.place,
            portal: false,
            broken: false,
        });
        let portals = self.portals.iter().map(|p| Exit {
            to: p.to.clone(),
            place: p.place,
            portal: true,
            broken: p.broken,
        });
        doors.chain(portals)
    }

    /// The way out you are walking into, if any.
    pub fn walked_into(&self, camera: &Camera, ahead: f32, right: f32) -> Option<Exit> {
        let heading = camera.heading(ahead, right);
        self.exits().find(|exit| {
            let normal = exit.place.normal();
            let offset = camera.at - exit.place.centre;
            let towards = -heading.dot(vec2(normal.x, normal.z));
            towards > 0.4
                && offset.dot(normal) < BODY + 0.08
                && offset.dot(exit.place.right()).abs() < exit.place.size.x / 2.0
        })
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

/// Where you stand on arriving. Going up, you come out of the door you would
/// have gone down by. Otherwise you come in at the entrance.
pub fn arrive(room: &Room, from: &Path) -> Camera {
    let came_by = room
        .doors
        .iter()
        .find(|door| door.to == from && room.path.parent() != Some(from));
    match came_by {
        Some(door) => {
            let mut camera = before(&door.place);
            camera.at += door.place.normal() * 0.35;
            camera.look(std::f32::consts::PI, 0.0);
            camera
        }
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
}

impl Trip {
    pub fn new(camera: &Camera, exit: &Place, to: Room) -> Trip {
        let mut door = before(exit);
        door.at.y = camera.at.y;
        let distance = (door.at - camera.at).length();
        Trip {
            from: *camera,
            door,
            walk: (distance / (SPEED * 2.5)).min(0.6),
            time: 0.0,
            to: Some(to),
        }
    }

    /// Move along. Returns the new room at the moment you step into it.
    pub fn advance(&mut self, camera: &mut Camera, dt: f32) -> Option<Room> {
        self.time += dt;
        if self.time < self.walk {
            *camera = Camera::between(&self.from, &self.door, self.time / self.walk);
        }
        if self.time >= self.walk + FADE {
            return self.to.take();
        }
        None
    }

    /// How dark the picture is, from 0 to 1.
    pub fn darkness(&self) -> f32 {
        (1.0 - (self.time - self.walk - FADE).abs() / FADE).clamp(0.0, 1.0)
    }

    pub fn done(&self) -> bool {
        self.to.is_none() && self.time >= self.walk + 2.0 * FADE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{Entry, Kind, Listing};

    fn room(path: &str, dirs: &[&str]) -> Room {
        Room::new(&Listing {
            path: path.into(),
            entries: dirs
                .iter()
                .map(|name| Entry {
                    name: name.into(),
                    kind: Kind::Dir,
                })
                .collect(),
        })
    }

    #[test]
    fn walking_at_any_door_leads_through_it() {
        let many: Vec<String> = (0..20).map(|i| format!("d{i:02}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        for dirs in [&["a", "b", "c", "d", "e", "f"][..], &many] {
            let room = room("/x", dirs);
            for door in &room.doors {
                let mut camera = before(&door.place);
                camera.at += door.place.normal() * 0.6;
                let mut found = None;
                for _ in 0..60 {
                    camera.walk(&room, 1.0, 0.0, 1.0 / 60.0);
                    found = found.or(room.walked_into(&camera, 1.0, 0.0));
                }
                assert_eq!(found.expect("reached it").to, door.to);
                // Backing away from it, or standing there, does not.
                assert_eq!(room.walked_into(&camera, -1.0, 0.0), None);
                assert_eq!(room.walked_into(&camera, 0.0, 0.0), None);
            }
        }
    }

    #[test]
    fn going_up_you_come_out_of_the_right_door() {
        let up = room("/x", &["a", "b"]);
        let camera = arrive(&up, Path::new("/x/b"));
        let door = up.doors[1].place;
        assert!((camera.at - door.centre).length() < 1.5);
        assert!(camera.forward().dot(door.normal()) > 0.99);
        assert_eq!(up.walked_into(&camera, 1.0, 0.0), None);

        // Going down, and through portals, you come in at the entrance.
        assert_eq!(arrive(&up, Path::new("/")), Camera::entering(&up));
        assert_eq!(arrive(&up, Path::new("/else")), Camera::entering(&up));
    }

    #[test]
    fn a_trip_changes_rooms_in_the_dark() {
        let here = room("/x", &["a"]);
        let mut camera = Camera::entering(&here);
        let mut trip = Trip::new(&camera, &here.doors[0].place, room("/x/a", &[]));
        let mut arrived = 0;
        for _ in 0..600 {
            if trip.advance(&mut camera, 1.0 / 60.0).is_some() {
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
}
