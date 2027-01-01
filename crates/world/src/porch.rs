//! Outside the front door: where you stand, and how the key and the door move.
//!
//! It is a place of its own, not part of any room. The door is in the wall at
//! z = 0 and you look at it along -z.

use crate::{
    camera::{Camera, EYE},
    home::FRONT_DOOR,
    room::Place,
};
use glam::{Vec3, vec3};
use std::f32::consts::{FRAC_PI_2, PI};

/// Seconds for the key to lock the door behind you. You can turn back until
/// then.
pub const LOCKING: f32 = 2.0;
/// Seconds for it to unlock the door, or to find that it does not.
pub const UNLOCKING: f32 = 0.9;
pub const RATTLING: f32 = 1.3;
/// When it is in, either way. There it waits if the lock has to think.
pub const INSERTED: f32 = 0.3;
/// Seconds for a key to come out of the lock when you turn back.
pub const PULLING: f32 = 0.3;
/// Seconds for the door to open and the light to swallow the picture.
pub const OPENING: f32 = 0.45;

/// How many teeth there is room for on the key.
pub const TEETH: usize = 10;

const HAND: Vec3 = vec3(0.36, 1.22, 0.3);
/// In front of the keyhole, as far as the bow stays out.
const KEYHOLE: Vec3 = vec3(-0.468, 0.913, 0.24);

pub fn view() -> Camera {
    Camera {
        at: vec3(0.0, EYE, 2.5),
        yaw: 0.0,
        pitch: 0.0,
    }
}

/// The front door from outside. Its hinges are on the right.
pub fn door() -> Place {
    Place {
        centre: vec3(0.0, FRONT_DOOR.y / 2.0, 0.0),
        angle: 0.0,
        size: FRONT_DOOR,
    }
}

/// How a key is held.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Key {
    /// The middle of its bow, which is the part you hold.
    pub bow: Vec3,
    /// The way it points, and the way opposite its teeth.
    pub tip: Vec3,
    pub up: Vec3,
}

/// How far the key is from your hand (0) to the lock (1), and how far it is
/// turned, in radians.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pose {
    pub into: f32,
    pub roll: f32,
}

impl Pose {
    pub fn key(self) -> Key {
        let t = self.into.clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        let (sin, cos) = (t * FRAC_PI_2).sin_cos();
        let side = vec3(-sin, 0.0, cos);
        Key {
            bow: HAND.lerp(KEYHOLE, t),
            tip: vec3(-cos, 0.0, -sin),
            up: side * self.roll.sin() + Vec3::Y * self.roll.cos(),
        }
    }

    /// In, two turns, and out.
    pub fn locking(time: f32) -> Pose {
        Pose {
            into: share(time, 0.25, 0.3) - share(time, LOCKING - 0.25, 0.25),
            roll: (share(time, 0.7, 0.3) + share(time, 1.25, 0.3)) * PI,
        }
    }

    /// In, a turn, and out.
    pub fn unlocking(time: f32) -> Pose {
        let out = share(time, UNLOCKING - 0.15, 0.15);
        Pose {
            into: share(time, 0.0, INSERTED) - out,
            roll: share(time, 0.35, 0.3) * FRAC_PI_2 * (1.0 - out),
        }
    }

    /// In, and it will not turn.
    pub fn rattling(time: f32) -> Pose {
        let stuck = share(time, 0.3, 0.05) - share(time, 0.7, 0.05);
        Pose {
            into: share(time, 0.0, INSERTED) - share(time, 0.75, 0.25),
            roll: (time * 45.0).sin() * 0.16 * stuck,
        }
    }

    /// Out again from here, turning back to the nearest half turn first.
    pub fn pulled(self, time: f32) -> Pose {
        let straight = (self.roll / PI).round() * PI;
        Pose {
            into: self.into * (1.0 - share(time, 0.1, PULLING - 0.1)),
            roll: self.roll + (straight - self.roll) * share(time, 0.0, 0.1),
        }
    }
}

/// How far the door has swung, in radians.
pub fn swing(time: f32) -> f32 {
    share(time, 0.0, 0.4) * 1.05
}

/// How much of the picture the light from inside has taken, from 0 to 1.
pub fn flood(time: f32) -> f32 {
    share(time, 0.2, OPENING - 0.2)
}

/// How much of something is over that starts at `from` and lasts `long`.
pub fn share(time: f32, from: f32, long: f32) -> f32 {
    ((time - from) / long).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;

    const FRAME: f32 = 1.0 / 60.0;

    fn times(to: f32) -> impl Iterator<Item = f32> {
        (0..=(to / FRAME) as i32).map(|i| i as f32 * FRAME)
    }

    /// It never jumps from one picture to the next.
    fn smooth(what: &str, long: f32, pose: impl Fn(f32) -> Pose) {
        for time in times(long) {
            let (a, b) = (pose(time).key(), pose(time + FRAME).key());
            assert!((a.bow - b.bow).length() < 0.15, "{what} at {time}");
            assert!(a.tip.dot(b.tip) > 0.95, "{what} at {time}");
            assert!(a.up.dot(b.up) > 0.7, "{what} at {time}");
            assert!(a.tip.dot(a.up).abs() < 1e-5, "{what} at {time}");
        }
    }

    #[test]
    fn the_key_moves_smoothly() {
        smooth("locking", LOCKING, Pose::locking);
        smooth("unlocking", UNLOCKING, Pose::unlocking);
        smooth("rattling", RATTLING, Pose::rattling);
        // Whenever you turn back.
        for from in times(LOCKING) {
            let pose = Pose::locking(from);
            assert_eq!(pose.pulled(0.0), pose);
            smooth("turning back", PULLING, |time| pose.pulled(time));
            assert!(pose.pulled(PULLING).into.abs() < 1e-5);
        }
    }

    #[test]
    fn it_ends_up_where_it_should() {
        for (pose, long) in [
            (Pose::locking as fn(f32) -> Pose, LOCKING),
            (Pose::unlocking, UNLOCKING),
            (Pose::rattling, RATTLING),
        ] {
            assert!(pose(0.0).into.abs() < 1e-5);
            assert!(pose(long).into.abs() < 1e-5, "it stays in the lock");
            assert!(times(long).any(|time| pose(time).into > 0.999));
        }
        assert!((Pose::locking(1.6).roll - 2.0 * PI).abs() < 1e-4);
        assert!((flood(OPENING) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn the_door_and_key_are_in_the_picture() {
        for size in [
            vec2(1280.0, 800.0),
            vec2(1920.0, 1080.0),
            vec2(900.0, 1200.0),
        ] {
            let seen = view().view_projection(size);
            let mut points = vec![door().point(vec2(0.0, 0.0)), door().point(vec2(1.0, 0.0))];
            points.extend(times(LOCKING).map(|time| Pose::locking(time).key().bow));
            for point in points {
                let at = seen.project_point3(point);
                assert!(at.x.abs() < 1.0 && at.y.abs() < 1.0, "{point}: {at}");
            }
        }
    }
}
