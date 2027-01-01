//! What light there is: night outside, and lamps indoors.

use super::{
    cozy::{CREAM, FRAME},
    mesh::{Colour, Mesh, rgb},
};
use defenestrate_world::{
    lamp::{DROP, KNOB, WIDE},
    room::{HEIGHT, Room},
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

/// What lamplight leaves of red, green and blue: about 4000 K.
const LAMPLIGHT: Vec3 = vec3(1.0, 0.807, 0.651);
/// How much darker a room is by night than what you read in it.
const DIMMER: f32 = 0.15;

/// The night sky, from the horizon up.
pub const NIGHT_SKY: [u32; 2] = [0x2c3566, 0x10142e];
const MOON: Colour = rgb(0xf3f1e4);
const STAR: Colour = rgb(0xf4f2ff);
/// What is behind a window with somebody home.
pub const HOMELY: Colour = rgb(0xffd27a);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    /// How far night has fallen, from 0 to 1.
    pub night: f32,
    /// Whether the lamps give warm light, rather than white.
    pub warm: bool,
}

impl Default for Light {
    fn default() -> Light {
        Light::DAY
    }
}

impl Light {
    pub const DAY: Light = Light {
        night: 0.0,
        warm: true,
    };

    /// What it leaves of the colours of something indoors, which is part of the
    /// room or else there to be read.
    pub fn on(self, room: bool) -> Vec3 {
        if !self.warm {
            return Vec3::ONE;
        }
        let dim = if room { DIMMER * self.night } else { 0.0 };
        Vec3::ONE.lerp(LAMPLIGHT, self.night) * (1.0 - dim)
    }

    /// Something outdoors that has these colours by day and by night.
    pub fn sky(self, day: u32, night: u32) -> Colour {
        rgb(day).towards(rgb(night), self.night)
    }

    /// A lamp that looks like this while it is off.
    pub fn bulb(self, off: Colour) -> Colour {
        let on = if self.warm { 0xffe9ae } else { 0xffffff };
        off.towards(rgb(on), self.night)
    }

    /// What it leaves of this colour outdoors.
    pub fn outdoors(self, day: Vec3) -> Vec3 {
        const LEFT: Vec3 = vec3(0.2, 0.25, 0.42);
        const HAZE: Vec3 = vec3(0.02, 0.025, 0.06);
        day.lerp(day * LEFT + HAZE, self.night)
    }

    /// Night, for all of these shapes from the one with number `from`.
    pub fn darken(self, m: &mut Mesh, from: usize) {
        for vertex in &mut m.vertices[from..] {
            let [r, g, b, a] = vertex.colour;
            let c = self.outdoors(vec3(r, g, b));
            vertex.colour = [c.x, c.y, c.z, a];
        }
    }
}

/// The sun, which gives way to a crescent moon. `at` places a point of the disc,
/// whose radius is 1, and the
/// moon is `off` metres in front of it.
pub fn sun(
    m: &mut Mesh,
    at: impl Fn(Vec2) -> Vec3,
    normal: Vec3,
    off: f32,
    sky: Colour,
    light: Light,
) {
    const SIDES: i32 = 28;
    let disc: Vec<_> = (0..SIDES)
        .map(|i| at(Vec2::from_angle(i as f32 / SIDES as f32 * TAU)))
        .collect();
    let sun = rgb(0xfff6c8);
    m.polygon(&disc, normal, sun.towards(sky, light.night));
    if light.night == 0.0 {
        return;
    }
    // Its outer edge is half of the disc's, and its inner one is flatter.
    let colour = sun.towards(MOON, light.night);
    let tilt = Vec2::from_angle(0.5);
    let edges = |i: i32| {
        let turn = -FRAC_PI_2 + i as f32 / 14.0 * TAU / 2.0;
        let out = Vec2::from_angle(turn);
        [out, out * vec2(0.35, 1.0)].map(|p| at(tilt.rotate(p) * 0.85) + normal * off)
    };
    for i in 0..14 {
        let ([a, b], [d, c]) = (edges(i), edges(i + 1));
        m.polygon(&[a, b, c, d], normal, colour);
    }
}

/// How a star looks, in front of a sky that has this colour.
pub fn star(sky: Colour, light: Light) -> Colour {
    sky.towards(STAR, light.night)
}

/// The lamps, and what they light up most. Their bulbs go to what `shines`.
pub fn lamps(m: &mut Mesh, shines: &mut Mesh, room: &Room, light: Light) {
    const SHADE: Colour = rgb(0xd9694f);
    let cord = room.cord();
    m.bar(cord.top, cord.knob, 0.012, CREAM);
    let half = vec3(KNOB.x, KNOB.y, KNOB.x) / 2.0;
    m.block(cord.knob - half, cord.knob + half, rgb(0xf4c04e));

    // There is less room for it in the foyer.
    for (lamp, reach) in room.lamps().zip([1.0, 0.5]) {
        let level = |down: f32, wide: f32| {
            let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            corners.map(|(x, z)| lamp + vec3(x * wide / 2.0, -down, z * wide / 2.0))
        };
        let stem = vec3(0.025, 0.0, 0.025);
        m.block(lamp - stem - Vec3::Y * 0.2, lamp + stem, FRAME);
        let (top, foot) = (level(0.18, WIDE * 0.5), level(DROP - 0.03, WIDE));
        m.polygon(&top, Vec3::Y, SHADE);
        for (i, side) in [Vec3::NEG_Z, Vec3::X, Vec3::Z, Vec3::NEG_X]
            .into_iter()
            .enumerate()
        {
            let next = (i + 1) % 4;
            let corners = [top[i], top[next], foot[next], foot[i]];
            // One light is too even to tell its sides apart.
            let shade = [1.0, 0.9, 0.95, 0.84][i];
            m.polygon(&corners, side, SHADE.lit(shade));
        }
        let (a, b) = (
            level(DROP, WIDE * 0.9)[0],
            level(DROP - 0.03, WIDE * 0.9)[2],
        );
        shines.block(a, b, light.bulb(rgb(0xf0dcb4)));

        if light.night > 0.0 {
            // See-through, so after all that is below them.
            let glow = |alpha: f32| Colour(0xfff0d0, alpha * light.night);
            for (y, size, alpha) in [
                (0.03, vec2(2.0, 1.7), 0.09),
                (0.034, vec2(1.3, 1.1), 0.09),
                (HEIGHT - 0.004, vec2(1.1, 0.85), 0.3),
            ] {
                m.floor_ellipse(lamp.with_y(y), size * reach, glow(alpha));
            }
        }
    }
}
