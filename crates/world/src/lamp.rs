//! The lamps on the ceiling, and the cord that says what light they give.

use crate::{
    aim::meets,
    room::{HEIGHT, Place, Room},
};
use glam::{Vec2, Vec3, vec3};

/// Where a room's own lamp hangs. Between two beams, and a little aside: from the
/// door you see the clock on one side of it, and its cord between two windows.
const SPOT: Vec3 = vec3(0.36, HEIGHT, 1.0);
/// The foyer's, clear of the beam there.
const FOYER: Vec3 = vec3(0.0, HEIGHT, 10.5);

/// How wide a shade is at its foot, and how far that is below the ceiling.
pub const WIDE: f32 = 0.5;
pub const DROP: f32 = 0.42;
/// How far below the ceiling the cord ends, and what hangs there to pull.
const CORD: f32 = 1.1;
pub const KNOB: Vec2 = Vec2::new(0.05, 0.08);
/// How far beside the knob you may aim.
const NEAR: f32 = 0.06;

/// The end of the cord.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cord {
    /// Where it comes out of the lamp.
    pub top: Vec3,
    /// The middle of its knob.
    pub knob: Vec3,
}

impl Cord {
    /// How far along a ray the knob is, if the ray meets it or passes close by.
    pub fn hit(&self, from: Vec3, way: Vec3) -> Option<f32> {
        let half = vec3(KNOB.x, KNOB.y, KNOB.x) / 2.0 + NEAR;
        meets(self.knob - half, self.knob + half, from, way)
    }

    /// The knob as a flat thing turned to someone here, to draw a line around.
    pub fn facing(&self, at: Vec3) -> Place {
        let to = at - self.knob;
        Place {
            centre: self.knob,
            angle: to.x.atan2(to.z),
            size: KNOB + NEAR,
        }
    }
}

/// The server room's, over the lobby. Cool tubes light the rest.
const LOBBY: Vec3 = vec3(1.4, HEIGHT, 3.3);

impl Room {
    fn lamp(&self) -> Vec3 {
        if self.hall.is_some() { LOBBY } else { SPOT }
    }

    /// Where on the ceiling its lamps hang.
    pub fn lamps(&self) -> impl Iterator<Item = Vec3> + use<> {
        [self.lamp()]
            .into_iter()
            .chain(self.home.is_some().then_some(FOYER))
    }

    /// In the same place in every room but the server room. There is none on the roof.
    pub fn cord(&self) -> Cord {
        let lamp = self.lamp();
        Cord {
            top: lamp - Vec3::Y * DROP,
            knob: lamp - Vec3::Y * CORD,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        camera::Camera,
        room::tests::{listing, workspace},
    };
    use glam::vec2;

    fn rooms() -> Vec<Room> {
        let mut home = listing(3, 1);
        home.home = true;
        vec![
            Room::new(&listing(3, 1)),
            Room::new(&listing(9, 4)),
            Room::new(&home),
            workspace(),
        ]
    }

    /// Whether any of a lamp or its cord is in front of this, seen from here.
    fn hides(room: &Room, at: Vec3, place: &Place) -> bool {
        let half = vec3(WIDE, 0.0, WIDE) / 2.0;
        let cord = room.cord();
        let thin = vec3(KNOB.x, 0.0, KNOB.x) / 2.0;
        let boxes = room
            .lamps()
            .map(|lamp| (lamp - half - Vec3::Y * DROP, lamp + half))
            .chain([(cord.knob - thin - Vec3::Y * KNOB.y / 2.0, cord.top + thin)]);
        let points: Vec<_> = (0..=20)
            .flat_map(|x| (0..=20).map(move |y| vec2(x as f32, y as f32) / 20.0))
            .map(|uv| place.point(uv) - at)
            .collect();
        boxes.into_iter().any(|(low, high)| {
            let mut ways = points.iter();
            ways.any(|way| meets(low, high, at, *way).is_some_and(|t| t < 1.0))
        })
    }

    #[test]
    fn hides_nothing_as_you_come_in() {
        for room in rooms() {
            let mut views = vec![Camera::entering(&room).at];
            views.extend(room.home.as_ref().map(|home| home.at_front_door().at));
            for at in views {
                assert!(!hides(&room, at, &room.clock()), "the clock from {at}");
                for slot in room.slots.iter().filter(|s| s.normal().z > 0.9) {
                    assert!(!hides(&room, at, slot), "{slot:?} from {at}");
                }
            }
        }
    }

    #[test]
    fn hides_no_window_you_type_in() {
        for room in rooms() {
            for slot in &room.slots {
                for view in [vec2(1920.0, 1080.0), vec2(1080.0, 1920.0)] {
                    let camera = Camera::facing(&room, slot, vec2(1280.0, 720.0), view);
                    assert!(!hides(&room, camera.at, slot), "{slot:?} in {view}");
                }
            }
        }
    }

    #[test]
    fn the_cord_can_be_aimed_at() {
        for room in rooms() {
            let cord = room.cord();
            let at = Camera::entering(&room).at;
            let way = (cord.knob - at).normalize();
            assert!(cord.hit(at, way).is_some());
            assert!(cord.hit(at, -way).is_none());
            // It is above your head, wherever you stand.
            assert!(cord.knob.y - KNOB.y > at.y + 0.3);
            assert!(cord.facing(at).normal().dot(way) < 0.0);
        }
    }
}
