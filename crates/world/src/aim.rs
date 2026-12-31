//! What is under the crosshair, and where on it.

use crate::{camera::Camera, room::Place};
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
    fn misses_beside_behind_and_from_the_back() {
        assert!(aim(&at(vec3(1.5, EYE, 0.0), 0.0), [wall(-3.0)]).is_none());
        assert!(aim(&at(Vec3::Y * EYE, 0.0), [wall(3.0)]).is_none());
        let behind_it = at(vec3(0.0, EYE, -6.0), std::f32::consts::PI);
        assert!(aim(&behind_it, [wall(-3.0)]).is_none());
    }
}
