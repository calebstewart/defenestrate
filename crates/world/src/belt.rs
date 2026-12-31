//! Your belt: where the things on it are in the picture, whether they peek up from
//! its bottom or are lifted in front of you. Lengths are in dots, which are whole
//! pixels, so that small letters are sharp.

use crate::{
    camera::{Camera, HALF_WIDTH},
    hands::basis,
};
use glam::{Vec2, Vec3, vec2};

/// How far the top of a thing is above the bottom of the picture when you do not
/// see it.
pub const HIDDEN: f32 = -12.0;
/// How far it moves in a second.
const SPEED: f32 = 270.0;
/// Where they begin, beside the corner of the bag, for a picture 1280 wide.
const LEFT: f32 = 285.0;
/// How far away they are: too near to poke into a wall or anything you hold.
const AWAY: f32 = 0.16;
/// How much nearer each layer of one is.
const LAYER: f32 = 0.0006;

/// Something on your belt.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thing {
    pub size: Vec2,
    /// How far along the belt it is.
    pub along: f32,
}

/// Move `level` on towards where it belongs.
pub fn towards(level: f32, to: f32, dt: f32) -> f32 {
    level + (to - level).clamp(-SPEED * dt, SPEED * dt)
}

/// Where a thing is in the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sight {
    camera: Camera,
    view: Vec2,
    size: Vec2,
    /// Its top left, in pixels from that of the picture.
    pub at: Vec2,
    /// Pixels to a dot.
    pub dot: f32,
    turn: f32,
}

impl Sight {
    /// On your belt, this far up, and shaken this far to the side and turned.
    pub fn belt(
        camera: &Camera,
        view: Vec2,
        thing: &Thing,
        level: f32,
        shaken: (f32, f32),
    ) -> Sight {
        let dot = belt_dot(view);
        let left = LEFT * view.x / 1280.0 + (thing.along + shaken.0) * dot;
        Sight {
            camera: *camera,
            view,
            size: thing.size,
            at: vec2(left, view.y - level * dot).round(),
            dot,
            turn: shaken.1,
        }
    }

    /// In front of you, or on its way there: `up` runs from 0 to 1.
    pub fn lifted(camera: &Camera, view: Vec2, thing: &Thing, up: f32) -> Sight {
        let fits = view * vec2(0.62, 0.66) / thing.size;
        let dot = fits.min_element().floor().max(2.0);
        let up = up * up * (3.0 - 2.0 * up);
        let middle = (view - thing.size * dot) / 2.0;
        let below = view.y + 10.0 * dot;
        let at = vec2(middle.x, below + (middle.y - below) * up);
        Sight {
            camera: *camera,
            view,
            size: thing.size,
            at: at.round(),
            dot,
            turn: 0.0,
        }
    }

    /// One of its dots, this many layers out towards you.
    pub fn point(&self, dots: Vec2, layer: f32) -> Vec3 {
        let middle = self.size / 2.0;
        let turned = middle + Vec2::from_angle(self.turn).rotate(dots - middle);
        let at = (self.at + turned * self.dot) / self.view * 2.0 - 1.0;
        let [right, up, ahead] = basis(&self.camera);
        let high = HALF_WIDTH * self.view.y / self.view.x;
        let ray = ahead + right * at.x * HALF_WIDTH - up * at.y * high;
        self.camera.at + ray * (AWAY - LAYER * layer)
    }

    /// The dot at this place in the picture.
    pub fn dot_at(&self, pixel: Vec2) -> Vec2 {
        (pixel - self.at) / self.dot
    }
}

/// Pixels to a dot while a thing is on your belt.
pub fn belt_dot(view: Vec2) -> f32 {
    (view.x / 640.0).round().max(2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{beeper, camera::BODY as ROOM, walkman};
    use glam::vec3;

    #[test]
    fn dots_are_pixels_wherever_you_look() {
        for (x, y) in [
            (1280.0, 800.0),
            (1920.0, 1080.0),
            (801.0, 533.0),
            (3440.0, 1440.0),
        ] {
            let view = vec2(x, y);
            let camera = Camera {
                at: vec3(1.0, 1.65, -2.0),
                yaw: 4.0,
                pitch: 1.2,
            };
            for thing in [beeper::THING, walkman::THING] {
                let belt = Sight::belt(&camera, view, &thing, 30.0, (0.0, 0.0));
                let lifted = Sight::lifted(&camera, view, &thing, 1.0);
                for sight in [belt, lifted] {
                    assert!(sight.dot >= 2.0 && sight.dot.fract() == 0.0);
                    for (dots, layer) in [(vec2(15.0, 23.0), 0.0), (vec2(80.0, 59.0), 9.0)] {
                        let at = sight.point(dots, layer);
                        assert!(at.distance(camera.at) < ROOM);
                        let ndc = camera.view_projection(view).project_point3(at);
                        let pixel = vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0 * view;
                        assert!((pixel - pixel.round()).length() < 0.02, "{pixel}");
                        assert!((sight.dot_at(pixel) - dots).length() < 0.02);
                    }
                }
                let end = lifted.at + thing.size * lifted.dot;
                assert!(lifted.at.cmpgt(Vec2::ZERO).all() && end.cmplt(view).all());
            }
        }
    }

    #[test]
    fn nothing_on_it_hides_anything_else() {
        let (first, second) = (beeper::THING, walkman::THING);
        assert!(first.along + first.size.x < second.along);
    }
}
