//! The wind-up alarm clock you see in your sleep.
//!
//! Nothing here depends on what was typed, but for the key that turns and
//! whether the hammer is cocked.

use super::mesh::{Colour, Mesh, rgb};
use crate::doze::DARK;
use glam::{Vec2, Vec3, vec2};
use std::f32::consts::{PI, TAU};

const BRASS: u32 = 0xc98f2a;
const OLD_BRASS: u32 = 0x7b5b1f;
const STEEL: u32 = 0xd9c9a4;
const CASE: u32 = 0x7a2d24;
pub const DIAL: u32 = 0x2b2440;
/// It glows in the dark.
const RADIUM: u32 = 0xa9f0c4;

pub struct Clock {
    /// Since midnight or noon.
    pub hour: f32,
    /// How far its key is turned, in half turns.
    pub turned: f32,
    /// How far the hammer is to the left (-1) or to the right (1).
    pub hammer: f32,
    /// The same for all of it, as it rings.
    pub shaken: f32,
    /// How much of it you see, from 0 to 1.
    pub glow: f32,
}

/// Draws in units of a picture 200 high, from the middle of the clock's dial.
struct Pen<'a> {
    m: &'a mut Mesh,
    middle: Vec2,
    unit: f32,
    glow: f32,
}

impl Pen<'_> {
    fn shape(&mut self, corners: &[Vec2], colour: u32) {
        let seen = Colour(DARK, 1.0).rgb().lerp(rgb(colour).rgb(), self.glow) * 255.0;
        let seen = rgb((seen.x as u32) << 16 | (seen.y as u32) << 8 | seen.z as u32);
        let at = |p: &Vec2| (self.middle + *p * self.unit).extend(0.0);
        let corners: Vec<Vec3> = corners.iter().map(at).collect();
        self.m.polygon(&corners, Vec3::Z, seen);
    }

    /// Part of a circle, from one angle to another, clockwise from the right.
    fn arc(&mut self, centre: Vec2, radius: f32, from: f32, to: f32, colour: u32) {
        const SIDES: usize = 40;
        let at = |i: usize| from + (to - from) * i as f32 / SIDES as f32;
        let corners: Vec<_> = (0..=SIDES)
            .map(|i| centre + Vec2::from_angle(at(i)) * radius)
            .collect();
        self.shape(&corners, colour);
    }

    /// A bar as wide as this, turned clockwise from upright about the point at
    /// `foot`, and reaching from one distance to another.
    fn hand(&mut self, foot: Vec2, turn: f32, [from, to]: [f32; 2], wide: f32, colour: u32) {
        let up = Vec2::from_angle(turn - PI / 2.0);
        let side = up.perp() * wide / 2.0;
        let corners = [
            foot + up * from - side,
            foot + up * to - side,
            foot + up * to + side,
            foot + up * from + side,
        ];
        self.shape(&corners, colour);
    }
}

pub fn clock(m: &mut Mesh, size: Vec2, clock: &Clock) {
    let unit = (size.y / 200.0).min(size.x / 220.0);
    let mut pen = Pen {
        m,
        middle: size / 2.0 + vec2(clock.shaken * 2.5, -2.0) * unit,
        unit,
        glow: clock.glow,
    };
    let middle = Vec2::ZERO;
    pen.arc(middle, 82.0, 0.0, TAU, 0x100c22);
    pen.arc(middle, 64.0, 0.0, TAU, 0x18132e);
    for side in [-1.0, 1.0] {
        let at = |x: f32, y: f32| vec2(x * side, y);
        let foot = [
            at(34.0, 32.0),
            at(24.0, 40.0),
            at(38.0, 54.0),
            at(44.0, 50.0),
        ];
        pen.shape(&foot, OLD_BRASS);
        // A bell on each side, leaning outwards.
        let lean = side * 0.62;
        let bell = Vec2::from_angle(lean - PI / 2.0) * 44.0;
        pen.arc(bell, 18.0, lean - PI, lean, BRASS);
    }
    // The key, seen from its edge: its wings are wide, narrow, and wide again.
    let wing = (clock.turned * PI).cos().abs() * 13.0 + 2.0;
    let block = |x: [f32; 2], y: [f32; 2]| {
        [
            vec2(x[0], y[0]),
            vec2(x[1], y[0]),
            vec2(x[1], y[1]),
            vec2(x[0], y[1]),
        ]
    };
    pen.shape(&block([40.0, 56.0], [-3.0, 1.0]), OLD_BRASS);
    pen.shape(&block([55.0, 64.0], [-1.0 - wing, -1.0 + wing]), BRASS);

    let pivot = vec2(0.0, -44.0);
    let swing = clock.hammer * 0.4;
    pen.hand(pivot, swing, [0.0, 22.0], 2.4, STEEL);
    pen.hand(pivot, swing, [18.0, 26.0], 11.0, STEEL);

    pen.arc(middle, 46.0, 0.0, TAU, CASE);
    pen.arc(middle, 38.0, 0.0, TAU, DIAL);
    for i in 0..12 {
        let long = if i % 3 == 0 { 7.0 } else { 4.0 };
        let turn = i as f32 / 12.0 * TAU;
        pen.hand(middle, turn, [35.0 - long, 35.0], 2.4, RADIUM);
    }
    pen.hand(middle, clock.hour / 12.0 * TAU, [-3.0, 20.0], 4.0, RADIUM);
    pen.hand(middle, clock.hour * TAU, [-3.0, 30.0], 2.6, RADIUM);
    pen.arc(middle, 3.0, 0.0, TAU, RADIUM);
}
