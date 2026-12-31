//! What an empty display looks out on: the lawn, as from the home room's window.

use crate::camera::Camera;
use glam::{Mat4, Vec2, vec3};
use std::f32::consts::FRAC_PI_2;

/// Which way a display looks.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Outlook {
    /// How far to the right of the middle it is, in radians.
    aside: f32,
    /// The row over the first looks at the sky.
    upper: bool,
}

impl Outlook {
    /// For the one with number `index` of `count` in a row.
    pub fn new(index: usize, count: usize, upper: bool) -> Outlook {
        let middle = count.saturating_sub(1) as f32 / 2.0;
        Outlook {
            // There is one sun, and it should not be in two of them.
            aside: (index as f32 - middle) * if upper { 1.2 } else { 0.6 },
            upper,
        }
    }

    /// What it sees, in a picture of this size.
    pub fn view_projection(&self, view: Vec2) -> Mat4 {
        let camera = Camera {
            // Just outside the building, or that would be in the way.
            at: vec3(6.2, 1.75, -2.25),
            yaw: FRAC_PI_2 + self.aside,
            pitch: if self.upper { 0.25 } else { -0.25 },
        };
        camera.projection(view, if view.x < view.y { 0.47 } else { 0.4 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jump::GROUND;
    use glam::{Vec3, vec2};

    #[test]
    fn neighbours_look_further_along() {
        let view = vec2(1920.0, 1080.0);
        // Along the lawn, to the right.
        let house = vec3(60.0, GROUND, 0.0);
        let seen = |outlook: Outlook, at: Vec3| outlook.view_projection(view).project_point3(at);
        let alone = seen(Outlook::new(0, 1, false), house);
        assert!(alone.x.abs() < 0.3 && alone.y.abs() < 1.0, "{alone}");
        let [left, right] = [0, 1].map(|i| seen(Outlook::new(i, 2, false), house));
        assert!(left.x > alone.x && right.x < alone.x);
        assert!(seen(Outlook::new(0, 1, true), house).y < -1.0, "only sky");
    }
}
