//! The bag at your side, and how things have ended up in the bottom of it.

use crate::{
    aim::onto,
    buds,
    cabinet::FOLDER,
    camera::{Camera, HALF_WIDTH},
    clipboard, coffee,
    gun::Gun,
    hands::{Item, basis},
    lens::{Lens, Pose},
    map,
    matches::BOX,
    room::Quad,
};
use glam::{Quat, Vec2, Vec3, vec2, vec3};
use std::f32::consts::TAU;

/// How far to the left you look to see into it, and how far down, in radians.
const ASIDE: f32 = -0.75;
const DOWN: f32 = 1.22;
/// How far away its bottom is, and how wide, high and deep it is inside. All
/// of it as it looks: it is really this much smaller and nearer, so that it
/// never pokes through a wall you stand at.
const AWAY: f32 = 1.0;
pub const SIZE: Vec3 = vec3(0.92, 0.24, 0.66);
const NEARER: f32 = 0.36;
/// How far what you point at comes up.
const LIFTED: f32 = 0.05;

/// The lowest and the highest that flat things lie.
const FLAT: [f32; 2] = [0.02, 0.085];
/// Seconds for everything to land after a jiggle, and how high it flies.
const JIGGLE: f32 = 0.52;
const HOP: f32 = 0.13;
/// Seconds for something to fall in, and from how high.
const FALL: f32 = 0.4;
const ABOVE: f32 = 0.5;

/// Something lying in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thing {
    pub item: Item,
    size: Vec2,
    lies: Lies,
    /// Where it was before the last jiggle.
    lay: Lies,
    /// Seconds since it came in while you were looking.
    fell: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Lies {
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
    dice: Dice,
    /// Seconds since the last jiggle.
    jiggled: f32,
}

/// Dice that roll the same for everyone.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Dice(pub(crate) u64);

impl Dice {
    /// From -1 to 1.
    pub(crate) fn roll(&mut self) -> f32 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
}

/// How big something is in there, and how high it lies if it is chunky. Those
/// stay on top of what is flat.
fn lying(item: Item, window: Vec2) -> (Vec2, Option<f32>) {
    match item {
        Item::Window(_) => (window * (0.42 / window.x).min(0.28 / window.y), None),
        Item::File(_) => (FOLDER * 0.264, None),
        Item::Keepsake(_) => (window * 0.24 / window.x, None),
        Item::Tablet => (vec2(0.37, 0.2355), None),
        Item::Gun(Gun::Home) => (vec2(0.36, 0.2455), Some(0.14)),
        // Smaller, or all of them would bury everything.
        Item::Gun(Gun::Workspace(workspace)) => {
            let height = 0.15 + 0.014 * (workspace.number() % 6) as f32;
            (vec2(0.26, 0.1773), Some(height))
        }
        Item::Rolodex => (vec2(0.25, 0.21), Some(0.18)),
        Item::Buds => (buds::SHAPE * 1.3, Some(0.13)),
        Item::Thermos => (coffee::THERMOS, Some(0.12)),
        // Thick enough to stay on top of windows.
        Item::Map => (map::BOOKLET * (0.14 / map::BOOKLET.x), Some(0.1)),
        // Lower than anything else that is thick.
        Item::Clipboard => (clipboard::SIZE * (0.19 / clipboard::SIZE.x), Some(0.094)),
        Item::Lens(lens) => {
            let (wide, height) = match lens {
                Lens::Camera => (0.2, 0.16),
                Lens::Camcorder => (0.27, 0.2),
            };
            let shape = Pose::shape(lens);
            (shape * wide / shape.x, Some(height))
        }
        Item::Matches => (vec2(BOX.x, BOX.z) * 1.1, Some(0.11)),
    }
}

impl Bag {
    /// Open it, standing there. Everything lies differently each time, but the
    /// same for the same `toss`. Windows come with their shape. Things may well
    /// be buried, but the `newest` is on top of everything flat.
    pub fn open(
        camera: &Camera,
        items: impl IntoIterator<Item = (Item, Vec2)>,
        newest: Option<Item>,
        toss: u64,
    ) -> Bag {
        let mut bag = Bag {
            // You land before you look, if you were in the middle of a hop.
            eye: camera.landed().at,
            yaw: camera.yaw,
            behind: 0.0,
            things: Vec::new(),
            dice: Dice(toss),
            jiggled: JIGGLE,
        };
        for (item, window) in items {
            let thing = bag.thing(item, window);
            bag.things.push(thing);
        }
        bag.scatter(newest);
        for thing in &mut bag.things {
            thing.lay = thing.lies;
        }
        bag
    }

    fn thing(&mut self, item: Item, window: Vec2) -> Thing {
        let (size, chunky) = lying(item, window);
        let lies = self.land(size, chunky.unwrap_or(FLAT[1]));
        Thing {
            item,
            size,
            lies,
            lay: lies,
            fell: FALL,
        }
    }

    /// Somewhere at this height where it does not stick out.
    fn land(&mut self, size: Vec2, height: f32) -> Lies {
        let mut lies = Lies {
            at: Vec3::Y * height,
            turn: 0.0,
            tilt: 0.0,
        };
        for _ in 0..200 {
            let dice = &mut self.dice;
            let tossed = Lies {
                at: vec3(
                    dice.roll() * SIZE.x / 2.0,
                    height,
                    dice.roll() * SIZE.z / 2.0,
                ),
                turn: dice.roll() * TAU / 2.0,
                tilt: dice.roll() * 0.07,
            };
            let limit = vec2(SIZE.x, SIZE.z) / 2.0 - 0.015;
            if corners(&tossed.flat(size)).all(|c| vec2(c.x, c.z).abs().cmple(limit).all()) {
                lies = tossed;
                break;
            }
        }
        lies
    }

    /// Everything lands somewhere else, flat things in any order.
    fn scatter(&mut self, newest: Option<Item>) {
        let flat = |thing: &Thing| lying(thing.item, Vec2::ONE).1.is_none();
        let mut order: Vec<(f32, usize)> = Vec::new();
        for i in 0..self.things.len() {
            if flat(&self.things[i]) {
                let first = Some(self.things[i].item) == newest;
                let roll = if first { 2.0 } else { self.dice.roll() };
                order.push((roll, i));
            }
        }
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let step = (FLAT[1] - FLAT[0]) / (order.len().max(2) - 1) as f32;
        for i in 0..self.things.len() {
            let Thing { item, size, .. } = self.things[i];
            let rank = order.iter().position(|(_, thing)| *thing == i);
            let height = match lying(item, Vec2::ONE).1 {
                Some(height) => height,
                // On its own it lies on the bottom, near enough.
                None => FLAT[0] + step * rank.unwrap_or(0) as f32,
            };
            let mut lies = self.land(size, height);
            if rank.is_some() {
                // Or they would stick through each other.
                lies.tilt = lies.tilt.clamp(-step * 1.5, step * 1.5);
            }
            self.things[i].lies = lies;
        }
    }

    /// Shake it, so that everything ends up somewhere else.
    pub fn jiggle(&mut self) {
        for thing in &mut self.things {
            thing.lay = thing.lies;
        }
        self.scatter(None);
        self.jiggled = 0.0;
    }

    /// Something falls in while you look, and lands on top.
    pub fn add(&mut self, item: Item, window: Vec2) {
        let mut thing = self.thing(item, window);
        // A little higher than any before.
        let flat = |t: &&Thing| lying(t.item, Vec2::ONE).1.is_none();
        let highest = self.things.iter().filter(flat).map(|t| t.lies.at.y);
        thing.lies.at.y = highest.fold(FLAT[1], f32::max) + 0.004;
        thing.lies.tilt = 0.0;
        thing.lay = thing.lies;
        thing.fell = 0.0;
        self.things.push(thing);
    }

    /// Move it all on by `dt` seconds.
    pub fn advance(&mut self, dt: f32) {
        self.jiggled = (self.jiggled + dt).min(JIGGLE);
        for thing in &mut self.things {
            thing.fell = (thing.fell + dt).min(FALL);
        }
    }

    pub fn jiggling(&self) -> bool {
        self.jiggled < JIGGLE
    }

    /// Whether anything in it is on the move.
    pub fn moving(&self) -> bool {
        self.jiggling() || self.things.iter().any(|thing| thing.fell < FALL)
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
        let left = 1.0 - self.jiggled / JIGGLE;
        let shake = vec3((left * 38.0).sin(), 0.0, (left * 31.0).sin()) * 0.03 * left;
        let own = own + shake - Vec3::Z * self.behind;
        self.eye + (view.forward() * AWAY + self.turned(own)) * NEARER
    }

    fn turned(&self, own: Vec3) -> Vec3 {
        let (sin, cos) = (self.yaw + ASIDE).sin_cos();
        vec3(cos, 0.0, sin) * own.x + Vec3::Y * own.y + vec3(sin, 0.0, -cos) * own.z
    }

    /// Where a thing lies. The one that is `picked` comes up a little.
    pub fn quad(&self, index: usize, picked: Option<usize>) -> Quad {
        let thing = &self.things[index];
        let t = self.jiggled / JIGGLE;
        let mut flat = thing.lay.towards(&thing.lies, t).flat(thing.size);
        // Not all as high as each other.
        flat.centre.y += HOP * (t * TAU / 2.0).sin() * (0.4 + (index * 7 % 5) as f32 / 5.0);
        let falling = 1.0 - thing.fell / FALL;
        flat.centre.y += ABOVE * falling * falling;
        if picked == Some(index) {
            flat.centre.y += LIFTED;
        }
        Quad {
            centre: self.point(flat.centre),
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

impl Lies {
    /// In the bag's own terms.
    fn flat(&self, size: Vec2) -> Quad {
        let turn = Quat::from_rotation_y(self.turn) * Quat::from_rotation_x(self.tilt);
        Quad {
            centre: self.at,
            across: turn * Vec3::X * size.x,
            // Its top is away from you before it is turned.
            down: turn * Vec3::NEG_Z * size.y,
        }
    }

    fn towards(&self, to: &Lies, t: f32) -> Lies {
        let t = t * t * (3.0 - 2.0 * t);
        Lies {
            at: self.at.lerp(to.at, t),
            turn: self.turn + (to.turn - self.turn) * t,
            tilt: self.tilt + (to.tilt - self.tilt) * t,
        }
    }
}

fn corners(quad: &Quad) -> impl Iterator<Item = Vec3> {
    let quad = *quad;
    let all = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)];
    all.into_iter()
        .map(move |(x, y)| quad.centre + quad.across * x + quad.down * y)
}

/// The bag as you see it when you do not look down: its top, in the bottom left
/// corner of the picture, with windows and files sticking out.
///
/// It is laid out as if the picture were 1280 wide: to the right of its left
/// edge, and up from its bottom.
pub struct Corner {
    camera: Camera,
    /// Half the picture's height at a distance of one.
    half_height: f32,
    /// How far up its top edge is.
    pub level: f32,
}

/// How many windows and files stick out at most.
pub const STICKING_OUT: usize = 5;
/// How wide it is, how far up its top edge is at rest, and while something
/// falls in.
pub const WIDE: f32 = 258.0;
pub const REST: f32 = 58.0;
pub const RAISED: f32 = 132.0;
/// How much further up windows reach.
pub const TIPS: f32 = 52.0;
/// Seconds for a window to fall into it, and for all that it takes.
pub const DROP: f32 = 0.78;
pub const ARRIVAL: f32 = 1.3;
/// How far away its front is, what sticks out, and its back.
const FRONT: f32 = 0.17;
const INSIDE: f32 = 0.18;
const BACK: f32 = 0.2;

impl Corner {
    pub fn new(camera: &Camera, view: Vec2, level: f32) -> Corner {
        Corner {
            camera: *camera,
            half_height: HALF_WIDTH * view.y / view.x,
            level,
        }
    }

    fn seen(&self, at: Vec2, away: f32) -> Vec3 {
        let [right, up, ahead] = basis(&self.camera);
        let unit = HALF_WIDTH / 640.0;
        let (x, y) = (at.x * unit - HALF_WIDTH, at.y * unit - self.half_height);
        self.camera.at + (ahead + right * x + up * y) * away
    }

    /// A point on its front, up from its top edge, and on its back.
    pub fn front(&self, x: f32, y: f32) -> Vec3 {
        self.seen(vec2(x, self.level + y), FRONT)
    }

    pub fn back(&self, x: f32, y: f32) -> Vec3 {
        self.seen(vec2(x, self.level + y), BACK)
    }

    /// Something flat of this shape, no larger than `wide` and two thirds of
    /// that high, turned to the right.
    fn flat(&self, middle: Vec2, shape: Vec2, wide: f32, turn: f32, away: f32) -> Quad {
        let size = shape * (wide / shape.x).min(wide * 0.66 / shape.y);
        let (sin, cos) = turn.sin_cos();
        let [right, up, _] = basis(&self.camera);
        let unit = HALF_WIDTH / 640.0 * away;
        Quad {
            centre: self.seen(middle, away),
            across: (right * cos - up * sin) * size.x * unit,
            down: (right * -sin - up * cos) * size.y * unit,
        }
    }

    /// One of `count` windows that stick out, the last being the newest.
    pub fn sticking(&self, index: usize, count: usize, shape: Vec2) -> Quad {
        const TURNS: [f32; STICKING_OUT] = [-0.32, 0.2, -0.12, 0.34, 0.08];
        let apart = 150.0 / (count.max(3) - 1) as f32;
        let up = if index.is_multiple_of(2) { -8.0 } else { 2.0 };
        let middle = vec2(48.0 + apart * index as f32, self.level + up);
        let away = INSIDE - 0.0015 * index as f32;
        self.flat(middle, shape, 96.0, TURNS[index % STICKING_OUT], away)
    }

    /// One that falls in, `time` seconds after it arrived. `None` once it is
    /// in there.
    pub fn falling(&self, time: f32, shape: Vec2) -> Option<Quad> {
        let t = (time / DROP).max(0.0);
        // From above the picture.
        let from = self.half_height / HALF_WIDTH * 1280.0 + 130.0;
        let to = self.level - 70.0;
        let middle = vec2(128.0 + 30.0 * (1.0 - t), from + (to - from) * t * t);
        let turn = 0.9 - 1.1 * t;
        (t < 1.0).then(|| self.flat(middle, shape, 185.0, turn, INSIDE - 0.008))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{camera::BODY, hands::items};

    fn camera() -> Camera {
        Camera {
            at: vec3(1.0, 1.65, -2.0),
            yaw: 5.8,
            pitch: 0.3,
        }
    }

    /// With this many windows, of all shapes.
    fn open(windows: u32, toss: u64) -> Bag {
        let shapes = [vec2(3.3, 2.1), vec2(1.0, 2.0), vec2(4.0, 0.8)];
        let ids: Vec<u32> = (0..windows).collect();
        let shape = |item| match item {
            Item::Window(id) => shapes[id as usize % 3],
            _ => Vec2::ONE,
        };
        let windows: Vec<_> = ids.iter().map(|id| Item::Window(*id)).collect();
        let items = items(&[], &[], false, &windows)
            .into_iter()
            .map(|item| (item, shape(item)));
        Bag::open(
            &camera(),
            items,
            ids.last().map(|id| Item::Window(*id)),
            toss,
        )
    }

    fn nothing_sticks_out(bag: &Bag) {
        let limit = vec2(SIZE.x, SIZE.z) / 2.0;
        for thing in &bag.things {
            for c in corners(&thing.lies.flat(thing.size)) {
                assert!(vec2(c.x, c.z).abs().cmple(limit).all(), "{c}");
            }
        }
    }

    #[test]
    fn everything_is_in_there_with_the_newest_on_top() {
        for toss in 0..300 {
            let windows = toss as u32 % 13;
            let mut bag = open(windows, toss);
            let order: Vec<_> = bag.things.iter().map(|t| t.item).collect();
            assert_eq!(order.len(), 7 + windows as usize);
            nothing_sticks_out(&bag);
            if let Some(newest) = bag.things[7..].last() {
                let height = |t: &Thing| t.lies.at.y;
                let mut flat = bag.things[7..].iter().chain([&bag.things[1]]);
                assert!(flat.all(|t| height(t) <= height(newest)));
            }

            let before = bag.clone();
            bag.jiggle();
            assert!(bag.jiggling());
            // It starts from where everything was.
            for (new, old) in bag.things.iter().zip(&before.things) {
                assert_eq!((new.item, new.lay), (old.item, old.lies));
                assert_ne!(new.lies, old.lies);
            }
            nothing_sticks_out(&bag);
            bag.advance(1.0);
            assert!(!bag.moving());
        }
    }

    #[test]
    fn a_jiggle_can_uncover_anything() {
        let mut bag = open(8, 3);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..60 {
            bag.jiggle();
            bag.advance(1.0);
            for i in 0..bag.things.len() {
                let way = bag.quad(i, None).centre - bag.eye;
                seen.extend(bag.pointed(way, None));
            }
        }
        assert_eq!(seen.len(), 15);
    }

    #[test]
    fn what_falls_in_lands_on_top_and_moves_nothing() {
        let mut bag = open(3, 7);
        let before = bag.things.clone();
        bag.add(Item::Window(9), vec2(3.3, 2.1));
        assert!(bag.moving());
        assert_eq!(bag.things[..10], before);
        let high = bag.quad(10, None).centre.y;
        bag.advance(1.0);
        assert!(bag.quad(10, None).centre.y < high - 0.1);
        let top = bag.things[10].lies.at.y;
        assert!(
            before
                .iter()
                .filter(|t| !matches!(t.item, Item::Gun(_)))
                .all(|t| {
                    matches!(
                        t.item,
                        Item::Rolodex | Item::Buds | Item::Thermos | Item::Map | Item::Clipboard
                    ) || t.lies.at.y < top
                })
        );
        nothing_sticks_out(&bag);
    }

    #[test]
    fn it_falls_differently_each_time() {
        assert_ne!(open(0, 1), open(0, 2));
        assert_eq!(open(0, 1), open(0, 1));
    }

    #[test]
    fn you_see_all_of_it_and_no_wall_is_in_the_way() {
        let bag = open(1, 7);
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
    fn it_hangs_at_your_left_hand() {
        let camera = Camera {
            pitch: 0.0,
            ..camera()
        };
        let bag = Bag::open(&camera, [], None, 7);
        let to = bag.point(Vec3::ZERO) - camera.at;
        let right = vec3(camera.yaw.cos(), 0.0, camera.yaw.sin());
        assert!(to.dot(right) < -0.05 && to.y < -0.2);
        // Looking ahead you do not see it.
        let ndc = camera
            .view_projection(vec2(1280.0, 800.0))
            .project_point3(bag.point(Vec3::Y * SIZE.y));
        assert!(ndc.y < -1.0);
    }

    #[test]
    fn opened_in_mid_air_it_is_where_you_land() {
        let mut camera = camera();
        let standing = Bag::open(&camera, [], None, 7);
        camera.at.y += 0.3;
        let hopping = Bag::open(&camera, [], None, 7);
        assert_eq!(hopping.view(), standing.view());
        assert_eq!(hopping.point(Vec3::ZERO), standing.point(Vec3::ZERO));
    }

    #[test]
    fn its_corner_is_at_the_bottom_left_of_any_picture() {
        for size in [
            vec2(1280.0, 800.0),
            vec2(1920.0, 1080.0),
            vec2(900.0, 900.0),
        ] {
            let camera = camera();
            let corner = Corner::new(&camera, size, REST);
            let pixel = |at: Vec3| {
                let ndc = camera.view_projection(size).project_point3(at);
                assert!(ndc.z > -1.0 && at.distance(camera.at) < BODY);
                (vec2(ndc.x, ndc.y) + 1.0) / 2.0 * size * (1280.0 / size.x)
            };
            let near = |a: Vec2, b: Vec2| assert!(a.distance(b) < 0.5, "{a} {b}");
            near(pixel(corner.front(0.0, 0.0)), vec2(0.0, REST));
            near(pixel(corner.back(WIDE, -REST)), vec2(WIDE, 0.0));
            for i in 0..STICKING_OUT {
                let quad = corner.sticking(i, STICKING_OUT, vec2(3.3, 2.1));
                for c in corners(&quad) {
                    let c = pixel(c);
                    assert!(c.x < WIDE && c.y < REST + TIPS, "{i}: {c}");
                }
                assert!(corners(&quad).any(|c| pixel(c).y > REST + 15.0));
            }
            // From out of the picture to behind the front.
            let falling = |time| corner.falling(time, vec2(3.3, 2.1));
            let height = 1280.0 * size.y / size.x;
            assert!(corners(&falling(0.0).unwrap()).all(|c| pixel(c).y > height));
            let last = falling(DROP - 0.001).unwrap();
            assert!(corners(&last).all(|c| pixel(c).y < REST + 15.0));
            assert!(falling(DROP).is_none());
        }
    }
}
