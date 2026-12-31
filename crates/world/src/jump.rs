//! Out of the home room's window: up to it, and down to a mattress on the lawn.

use crate::{camera::Camera, room::Place};
use glam::{Vec3, vec3};
use std::f32::consts::{FRAC_PI_2, PI};

/// The lawn, seen from the home room's floor.
pub const GROUND: f32 = -32.0;
/// The middle of the mattress' top.
pub const MATTRESS: Vec3 = vec3(8.6, GROUND + 0.9, -2.25);
/// The outside of the building.
pub const FACADE: f32 = 5.12;

/// Seconds until you would land. The picture has gone black before that.
pub const FALL: f32 = 2.3;
/// When it starts to close, and how long that takes.
const CLOSING: f32 = 1.65;
const CLOSE: f32 = 0.5;

/// Up on the steps, looking down at what is below the window.
pub fn on_sill(window: &Place) -> Camera {
    Camera {
        at: window.centre + window.normal() * 0.9 + Vec3::Y * 0.05,
        yaw: FRAC_PI_2,
        pitch: -0.5,
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Your view, `time` seconds after jumping. You turn to see the building go by.
pub fn falling(window: &Place, time: f32) -> Camera {
    let from = on_sill(window);
    let t = (time / FALL).clamp(0.0, 1.0);
    // A hop over the sill first.
    let hop = 0.4 * (t / 0.25).min(1.0);
    let hop = hop * (PI * (t / 0.25).min(1.0)).sin();
    let dropped = ((t - 0.2) / 0.8).max(0.0).powi(2);
    let height = from.at.y - MATTRESS.y - 2.0;
    let out = ease(t / 0.55);
    Camera {
        at: vec3(
            from.at.x + (MATTRESS.x - from.at.x) * out,
            from.at.y + hop - height * dropped,
            from.at.z + (MATTRESS.z - from.at.z) * out,
        ),
        yaw: from.yaw + (2.75 - from.yaw) * ease(t * 2.2),
        pitch: from.pitch + (-1.45 - from.pitch) * ease(t * 1.15),
    }
}

/// How far the circle around what you see is open, from 1 to 0.
pub fn iris(time: f32) -> f32 {
    1.0 - ease((time - CLOSING) / CLOSE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::{Room, tests::listing};
    use glam::vec2;

    const STEPS: i32 = 400;

    fn fall() -> impl Iterator<Item = (f32, Camera)> {
        let window = Room::new(&listing(0, 0)).outside;
        (0..=STEPS).map(move |i| {
            let time = FALL * i as f32 / STEPS as f32;
            (time, falling(&window, time))
        })
    }

    #[test]
    fn you_go_through_the_opening() {
        let window = Room::new(&listing(0, 0)).outside;
        let mut last = on_sill(&window);
        assert_eq!(falling(&window, 0.0), last);
        for (_, camera) in fall() {
            assert!((camera.at - last.at).length() < 0.6, "a jolt");
            // Anywhere in the wall, with room for your head.
            if (4.9..FACADE + 0.1).contains(&camera.at.x) {
                let off = (camera.at - window.centre).abs();
                assert!(off.y < window.size.y / 2.0 - 0.15, "{}", camera.at);
                assert!(off.z < window.size.x / 2.0 - 0.3, "{}", camera.at);
            }
            last = camera;
        }
        assert!(last.at.x > FACADE + 1.0);
    }

    #[test]
    fn it_is_black_before_you_land() {
        for (time, camera) in fall() {
            assert!(camera.at.y > MATTRESS.y + 1.0);
            if camera.at.y < MATTRESS.y + 3.0 {
                assert_eq!(iris(time), 0.0, "at {time}");
            }
        }
        assert_eq!(iris(0.0), 1.0);
    }

    #[test]
    fn the_mattress_is_in_the_middle_as_the_picture_closes() {
        for (time, camera) in fall() {
            if (0.05..0.5).contains(&iris(time)) {
                let view = camera.view_projection(vec2(1280.0, 800.0));
                let at = view.project_point3(MATTRESS);
                assert!(at.x.abs() < 0.4 && at.y.abs() < 0.4, "{at} at {time}");
            }
        }
    }
}
