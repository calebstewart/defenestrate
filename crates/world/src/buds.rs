//! The ear buds in their case: how you hold it, and how it lies in the bag.

use crate::{
    camera::Camera,
    carry::Arms,
    hands::{NEARER, basis},
    lens::Pose,
    room::Quad,
};
use glam::{Quat, Vec2, Vec3, vec2, vec3};

/// How wide, high and long the open case is, to all of its ends. Its front is
/// towards you, and its lid stands up at the back.
pub const CASE: Vec3 = vec3(0.12, 0.115, 0.077);
/// The space it takes up when you look down on it.
pub const SHAPE: Vec2 = vec2(0.12, 0.134);
/// How far it leans back in the bag, in radians, so that you see into it.
const LEANS: f32 = 0.8;

impl Pose {
    /// The case in the bag, filling this.
    pub fn case_lying(on: &Quad) -> Pose {
        let out = on.down.cross(on.across).normalize_or(Vec3::Y);
        let right = on.across / SHAPE.x;
        let up = -on.down.normalize_or(Vec3::X);
        let (sin, cos) = LEANS.sin_cos();
        let size = right.length();
        Pose {
            at: on.centre,
            right,
            up: (up * cos + out * sin) * size,
            ahead: (up * sin - out * cos) * size,
        }
    }
}

impl Arms {
    /// Where the case is while you hold it.
    pub fn hold_case(&self, camera: &Camera) -> Pose {
        let sway = self.sway();
        let at = vec3(
            0.15 + 0.012 * sway.side,
            -0.115 - 0.008 * sway.step - 0.003 * sway.swing - 0.36 * sway.lowered,
            0.36 + 0.008 * sway.lead,
        );
        let turn = Quat::from_rotation_y(-0.25 - 0.04 * sway.lead)
            * Quat::from_rotation_x(-0.45 - 0.02 * sway.step);
        let [right, up, ahead] = basis(camera);
        let seen = |v: Vec3| (right * v.x + up * v.y + ahead * v.z) * NEARER;
        Pose {
            at: camera.at + seen(at),
            right: seen(turn * Vec3::X),
            up: seen(turn * Vec3::Y),
            ahead: seen(turn * Vec3::Z),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{BODY, EYE};

    const ENDS: [f32; 2] = [-0.5, 0.5];

    fn corners(pose: &Pose) -> Vec<Vec3> {
        let all = ENDS.map(|x| ENDS.map(|y| ENDS.map(|z| CASE * vec3(x, y, z))));
        all.as_flattened()
            .as_flattened()
            .iter()
            .map(|corner| pose.point(*corner))
            .collect()
    }

    #[test]
    fn held_it_is_in_view_and_clear_of_walls() {
        let view = vec2(1280.0, 800.0);
        for (yaw, pitch) in [(0.0, 0.0), (2.0, 1.4), (4.0, -1.4)] {
            let camera = Camera {
                at: vec3(1.0, EYE, -2.0),
                yaw,
                pitch,
            };
            let seen = |at| camera.view_projection(view).project_point3(at);
            let mut arms = Arms::default();
            let pose = arms.hold_case(&camera);
            for corner in corners(&pose) {
                assert!(corner.distance(camera.at) < BODY);
            }
            let at = seen(pose.at);
            assert!(at.x > 0.3 && at.x < 0.9 && at.y < -0.3, "{at}");
            // Its top is turned towards you, or you could not see into it.
            assert!(pose.up.dot(camera.forward()) < 0.0);
            arms.lower(true, 1.0);
            for corner in corners(&arms.hold_case(&camera)) {
                assert!(seen(corner).y < -1.0, "still in view: {}", seen(corner));
            }
        }
    }

    #[test]
    fn lying_it_fills_its_space_and_shows_what_is_in_it() {
        let on = Quad {
            centre: vec3(1.0, 0.0, 2.0),
            across: Vec3::X * 0.24,
            down: Vec3::Z * 0.268,
        };
        let pose = Pose::case_lying(&on);
        for corner in corners(&pose) {
            let off = (corner - on.centre).abs();
            assert!(off.x <= 0.1201 && off.z <= 0.1375, "{off}");
        }
        assert!(pose.up.y > 0.0 && pose.ahead.y < 0.0);
    }
}
