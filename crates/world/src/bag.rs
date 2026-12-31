//! The bag at your side, and how things have ended up in the bottom of it.

use crate::{aim::onto, camera::Camera, hands::Item, room::Quad};
use glam::{Quat, Vec2, Vec3, vec2, vec3};
use std::f32::consts::TAU;

/// How far to the right you look to see into it, and how far down, in radians.
const ASIDE: f32 = 0.75;
const DOWN: f32 = 1.22;
/// How far away its bottom is, and how wide, high and deep it is inside. All
/// of it as it looks: it is really this much smaller and nearer, so that it
/// never pokes through a wall you stand at.
const AWAY: f32 = 1.0;
pub const SIZE: Vec3 = vec3(0.92, 0.24, 0.66);
const NEARER: f32 = 0.36;
/// How much of everything must show from under the rest.
const SHOWS: f32 = 0.5;
/// How far what you point at comes up.
const LIFTED: f32 = 0.05;

/// Something lying in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thing {
    pub item: Item,
    size: Vec2,
    /// Where on the bottom, and how high above it.
    at: Vec3,
    turn: f32,
    /// It leans on what is under it.
    tilt: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bag {
    eye: Vec3,
    yaw: f32,
    /// How far it is still behind you, from 1 to 0.
    pub behind: f32,
    /// In the order of the wheel.
    pub things: Vec<Thing>,
}

/// Dice that roll the same for everyone.
struct Dice(u64);

impl Dice {
    /// From -1 to 1.
    fn roll(&mut self) -> f32 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
}

/// How big something is in there, and how high it lies: big things sink.
fn lying(item: Item, window: Vec2) -> (Vec2, f32) {
    match item {
        Item::Window => (window * (0.42 / window.x).min(0.28 / window.y), 0.025),
        Item::Tablet => (vec2(0.37, 0.2355), 0.07),
        Item::Gun => (vec2(0.36, 0.2455), 0.14),
        Item::Rolodex => (vec2(0.25, 0.21), 0.18),
        Item::Key => (vec2(0.34, 0.103), 0.22),
    }
}

impl Bag {
    /// Open it, standing there. Everything lies differently each time, but the
    /// same for the same `toss`. `window` is the shape of the one you carry.
    pub fn open(camera: &Camera, items: &[Item], window: Vec2, toss: u64) -> Bag {
        let mut dice = Dice(toss);
        let mut bag = Bag {
            eye: camera.at,
            yaw: camera.yaw,
            behind: 0.0,
            things: Vec::new(),
        };
        // Big things first. Each is dropped until it neither sticks out nor
        // buries another.
        let mut order: Vec<Item> = items.to_vec();
        order.sort_by(|a, b| lying(*a, window).1.total_cmp(&lying(*b, window).1));
        // Rarely the first few leave no room for the last. Then start over.
        for _ in 0..20 {
            bag.things.clear();
            for item in &order {
                bag.drop(*item, window, &mut dice);
            }
            if bag.things.len() == items.len() {
                break;
            }
        }
        let place = |thing: &Thing| items.iter().position(|item| *item == thing.item);
        bag.things.sort_by_key(place);
        bag
    }

    fn drop(&mut self, item: Item, window: Vec2, dice: &mut Dice) {
        let (size, height) = lying(item, window);
        for _ in 0..200 {
            self.things.push(Thing {
                item,
                size,
                at: vec3(
                    dice.roll() * SIZE.x / 2.0,
                    height,
                    dice.roll() * SIZE.z / 2.0,
                ),
                turn: dice.roll() * TAU / 2.0,
                tilt: dice.roll() * 0.07,
            });
            if self.is_fine() {
                return;
            }
            self.things.pop();
        }
    }

    fn is_fine(&self) -> bool {
        let inside = |thing: &Thing| {
            let limit = vec2(SIZE.x, SIZE.z) / 2.0 - 0.015;
            corners(&thing.flat()).all(|c| vec2(c.x, c.z).abs().cmple(limit).all())
        };
        self.things.iter().all(inside) && (0..self.things.len()).all(|i| self.showing(i) >= SHOWS)
    }

    /// What share of a thing you can see, and so point at.
    fn showing(&self, index: usize) -> f32 {
        const STEPS: i32 = 8;
        let quad = self.quad(index, None);
        let seen = (0..STEPS * STEPS).filter(|i| {
            let uv = (vec2((i % STEPS) as f32, (i / STEPS) as f32) + 0.5) / STEPS as f32 - 0.5;
            let at = quad.centre + quad.across * uv.x + quad.down * uv.y;
            self.pointed(at - self.eye, None) == Some(index)
        });
        seen.count() as f32 / (STEPS * STEPS) as f32
    }

    /// Looking into it.
    pub fn view(&self) -> Camera {
        Camera {
            at: self.eye,
            yaw: self.yaw + ASIDE,
            pitch: -DOWN,
        }
    }

    /// A point in it, from the middle of its bottom: to the right, up, and
    /// away from you.
    pub fn point(&self, own: Vec3) -> Vec3 {
        let view = self.view();
        let own = own - Vec3::Z * self.behind;
        self.eye + (view.forward() * AWAY + self.turned(own)) * NEARER
    }

    fn turned(&self, own: Vec3) -> Vec3 {
        let (sin, cos) = (self.yaw + ASIDE).sin_cos();
        vec3(cos, 0.0, sin) * own.x + Vec3::Y * own.y + vec3(sin, 0.0, -cos) * own.z
    }

    /// Where a thing lies. The one that is `picked` comes up a little.
    pub fn quad(&self, index: usize, picked: Option<usize>) -> Quad {
        let flat = self.things[index].flat();
        let up = if picked == Some(index) { LIFTED } else { 0.0 };
        Quad {
            centre: self.point(flat.centre + Vec3::Y * up),
            across: self.turned(flat.across) * NEARER,
            down: self.turned(flat.down) * NEARER,
        }
    }

    /// The topmost thing in this direction.
    pub fn pointed(&self, way: Vec3, picked: Option<usize>) -> Option<usize> {
        (0..self.things.len())
            .filter_map(|i| Some((i, onto(self.eye, way, &self.quad(i, picked))?.1)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
}

impl Thing {
    /// In the bag's own terms.
    fn flat(&self) -> Quad {
        let turn = Quat::from_rotation_y(self.turn) * Quat::from_rotation_x(self.tilt);
        Quad {
            centre: self.at,
            across: turn * Vec3::X * self.size.x,
            // Its top is away from you before it is turned.
            down: turn * Vec3::NEG_Z * self.size.y,
        }
    }
}

fn corners(quad: &Quad) -> impl Iterator<Item = Vec3> {
    let quad = *quad;
    let all = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)];
    all.into_iter()
        .map(move |(x, y)| quad.centre + quad.across * x + quad.down * y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{camera::BODY, hands::items};

    const SHAPE: Vec2 = vec2(3.3, 2.1);

    fn camera() -> Camera {
        Camera {
            at: vec3(1.0, 1.65, -2.0),
            yaw: 5.8,
            pitch: 0.3,
        }
    }

    #[test]
    fn nothing_is_buried_however_it_falls() {
        for toss in 0..300 {
            for shape in [SHAPE, vec2(1.0, 2.0), vec2(4.0, 0.8)] {
                let bag = Bag::open(&camera(), items(true), shape, toss);
                assert_eq!(bag.things.len(), 5, "toss {toss}: something is missing");
                assert!(bag.is_fine(), "toss {toss}");
            }
        }
    }

    #[test]
    fn it_falls_differently_each_time() {
        let open = |toss| Bag::open(&camera(), items(false), SHAPE, toss);
        assert_ne!(open(1), open(2));
        assert_eq!(open(1), open(1));
    }

    #[test]
    fn you_see_all_of_it_and_no_wall_is_in_the_way() {
        let bag = Bag::open(&camera(), items(true), SHAPE, 7);
        for size in [vec2(1280.0, 800.0), vec2(1920.0, 1080.0)] {
            let view = bag.view().view_projection(size);
            let ends = [-0.5, 0.5];
            for (x, y, z) in ends
                .into_iter()
                .flat_map(|x| [(x, 0.0), (x, 1.0)].map(|(x, y)| (x, y)))
                .flat_map(|(x, y)| ends.map(|z| (x, y, z)))
            {
                let at = bag.point(SIZE * vec3(x, y, z));
                let beside = at - bag.eye;
                assert!(vec2(beside.x, beside.z).length() < BODY);
                let ndc = view.project_point3(at);
                assert!(ndc.x.abs() < 1.0 && ndc.y.abs() < 1.1, "{ndc}");
                assert!(ndc.z > -1.0, "nearer than you can see");
            }
        }
    }

    #[test]
    fn it_hangs_at_your_right_hand() {
        let camera = Camera {
            pitch: 0.0,
            ..camera()
        };
        let bag = Bag::open(&camera, items(false), SHAPE, 7);
        let to = bag.point(Vec3::ZERO) - camera.at;
        let right = vec3(camera.yaw.cos(), 0.0, camera.yaw.sin());
        assert!(to.dot(right) > 0.05 && to.y < -0.2);
        // Looking ahead you do not see it.
        let ndc = camera
            .view_projection(vec2(1280.0, 800.0))
            .project_point3(bag.point(Vec3::Y * SIZE.y));
        assert!(ndc.y < -1.0);
    }
}
