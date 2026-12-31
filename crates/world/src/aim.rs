//! What is under the crosshair, and where on it.

use crate::{
    camera::Camera,
    room::{Place, Quad},
};
use glam::{Vec2, Vec3, vec2};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// Which of the places was hit.
    pub index: usize,
    /// Where on it, from (0, 0) at the top left to (1, 1).
    pub uv: Vec2,
    pub distance: f32,
}

/// The nearest place the camera looks straight at, seen from its front.
pub fn aim(camera: &Camera, places: impl IntoIterator<Item = Place>) -> Option<Hit> {
    along(camera.at, camera.forward(), places)
}

/// The nearest place a ray meets, seen from its front.
pub fn along(from: Vec3, forward: Vec3, places: impl IntoIterator<Item = Place>) -> Option<Hit> {
    places
        .into_iter()
        .enumerate()
        .filter_map(|(index, place)| {
            let towards = forward.dot(place.normal());
            if towards > -1e-4 {
                return None;
            }
            let distance = (place.centre - from).dot(place.normal()) / towards;
            let offset = from + forward * distance - place.centre;
            let uv = vec2(
                offset.dot(place.right()) / place.size.x + 0.5,
                0.5 - offset.y / place.size.y,
            );
            let inside = uv.cmpge(Vec2::ZERO).all() && uv.cmple(Vec2::ONE).all();
            (distance > 0.0 && inside).then_some(Hit {
                index,
                uv,
                distance,
            })
        })
        .min_by(|a, b| a.distance.total_cmp(&b.distance))
}

/// How far along a ray a box square to the walls is, if the ray meets it.
pub fn meets(low: Vec3, high: Vec3, from: Vec3, way: Vec3) -> Option<f32> {
    let (a, b) = ((low - from) / way, (high - from) / way);
    let enter = a.min(b).max_element();
    let leave = a.max(b).min_element();
    (enter > 0.0 && enter < leave).then_some(enter)
}

/// Where a ray meets a flat thing at any angle, from either side, and how far
/// along it that is.
pub fn onto(from: Vec3, way: Vec3, quad: &Quad) -> Option<(Vec2, f32)> {
    let normal = quad.down.cross(quad.across);
    let distance = (quad.centre - from).dot(normal) / way.dot(normal);
    let offset = from + way * distance - quad.centre;
    let uv = vec2(
        offset.dot(quad.across) / quad.across.length_squared() + 0.5,
        offset.dot(quad.down) / quad.down.length_squared() + 0.5,
    );
    let inside = uv.cmpge(Vec2::ZERO).all() && uv.cmple(Vec2::ONE).all();
    (distance.is_finite() && distance > 0.0 && inside).then_some((uv, distance))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::EYE;
    use glam::vec3;

    fn wall(z: f32) -> Place {
        Place {
            centre: vec3(0.0, EYE, z),
            angle: 0.0,
            size: vec2(2.0, 1.0),
        }
    }

    fn at(at: Vec3, yaw: f32) -> Camera {
        Camera {
            at,
            yaw,
            pitch: 0.0,
        }
    }

    #[test]
    fn hits_the_nearest_in_front() {
        let camera = at(vec3(0.5, EYE, 0.0), 0.0);
        let hit = aim(&camera, [wall(-8.0), wall(-3.0), wall(5.0)]).unwrap();
        assert_eq!(hit.index, 1);
        assert!((hit.uv - vec2(0.75, 0.5)).length() < 1e-4);
        assert!((hit.distance - 3.0).abs() < 1e-4);
    }

    #[test]
    fn meets_things_at_any_angle() {
        let mut camera = at(Vec3::Y * EYE, 0.0);
        camera.pitch = -0.5;
        let floor = Quad {
            centre: vec3(0.5, 0.0, -3.0),
            across: Vec3::X * 2.0,
            down: Vec3::Z * 2.0,
        };
        let (uv, distance) = onto(camera.at, camera.forward(), &floor).unwrap();
        assert!((uv.x - 0.25).abs() < 1e-4);
        assert!((distance - EYE / 0.5f32.sin()).abs() < 1e-3);
        assert!(onto(camera.at, -camera.forward(), &floor).is_none());
        assert!(onto(camera.at, Vec3::X, &floor).is_none());

        let hit = aim(&camera, [wall(-0.8)]).unwrap();
        let (uv, distance) = onto(camera.at, camera.forward(), &wall(-0.8).quad()).unwrap();
        assert!((hit.uv - uv).length() < 1e-4 && (hit.distance - distance).abs() < 1e-4);
    }

    #[test]
    fn misses_beside_behind_and_from_the_back() {
        assert!(aim(&at(vec3(1.5, EYE, 0.0), 0.0), [wall(-3.0)]).is_none());
        assert!(aim(&at(Vec3::Y * EYE, 0.0), [wall(3.0)]).is_none());
        let behind_it = at(vec3(0.0, EYE, -6.0), std::f32::consts::PI);
        assert!(aim(&behind_it, [wall(-3.0)]).is_none());
    }
}
