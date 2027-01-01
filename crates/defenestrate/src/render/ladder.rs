//! The step ladder, your glove, and the cable of the clock on the wall.

use super::{
    cozy::{CREAM, HIGHLIGHT, INK, OUT},
    mesh::{Colour, Mesh, rgb},
};
use defenestrate_world::{
    camera::Camera,
    ladder::{CABLE, Ladder, SOCKET, SOCKET_SIZE, TRAY, plug_tip},
    room::Place,
};
use glam::{Vec2, Vec3, vec2};
use std::f32::consts::TAU;

const WOOD: Colour = rgb(0xc08a55);
const RUNG: Colour = rgb(0xdba970);
const GLOVE: Colour = rgb(0x4f8576);
const CORD: Colour = rgb(0x3f7fb5);
const SLEEVE: Colour = rgb(0x2f638f);
/// The plug's clear plastic, and its clip.
const CLEAR: Colour = rgb(0xcfe0e6);
const CLIP: Colour = rgb(0xa9c3cc);
const LIT: Colour = rgb(0x5fd684);
const UNLIT: Colour = rgb(0x8b8272);

/// A rectangle on the wall, from its middle, in metres from the clock's.
fn patch(clock: &Place, at: Vec2, size: Vec2) -> Place {
    Place {
        centre: clock.centre + clock.right() * at.x + Vec3::Y * at.y,
        size,
        ..*clock
    }
}

/// The cable, whose plug is `out` from 0 to 1, and the socket, with its light `on`.
pub fn cable(m: &mut Mesh, shining: &mut Mesh, clock: &Place, out: f32, on: bool) {
    let socket = patch(
        clock,
        vec2(SOCKET + SOCKET_SIZE / 2.0, 0.0),
        Vec2::splat(SOCKET_SIZE),
    );
    m.slab(&socket, 0.012, CREAM);
    let face = socket.raised(0.013);
    m.rect(&face, vec2(0.04, 0.3), vec2(0.5, 0.7), INK);
    let light = if on { &mut *shining } else { &mut *m };
    light.ellipse(
        &face,
        vec2(0.77, 0.25),
        Vec2::splat(0.17),
        if on { LIT } else { UNLIT },
    );

    let tip = plug_tip(out);
    let sleeve = vec2(tip.x - 0.055, tip.y);
    let at = |p: Vec2| clock.centre + clock.right() * p.x + Vec3::Y * p.y + clock.normal() * 0.02;
    // Slack enough for a curve, which is deeper the nearer its ends are.
    let ends = [vec2(CABLE, 0.0), sleeve];
    let bends = [ends[0] + vec2(0.05, 0.05), ends[1] + vec2(-0.075, -0.045)];
    let curve = |t: f32| {
        let (a, b) = (ends[0].lerp(bends[0], t), bends[0].lerp(bends[1], t));
        let c = bends[1].lerp(ends[1], t);
        a.lerp(b, t).lerp(b.lerp(c, t), t)
    };
    const PARTS: i32 = 14;
    for i in 0..PARTS {
        let t = |i: i32| i as f32 / PARTS as f32;
        // Each a little into the next, or the bends would gape.
        let (from, to) = (curve(t(i)), curve(t(i + 1)));
        m.bar(at(from), at(to + (to - from) * 0.1), 0.014, CORD);
    }
    m.slab(
        &patch(clock, vec2(CABLE + 0.004, 0.0), vec2(0.022, 0.028)),
        0.034,
        INK,
    );
    let part = |from: f32, to: f32, low: f32, high: f32| {
        let middle = tip + vec2(from + to, low + high) / 2.0;
        patch(clock, middle, vec2(to - from, high - low)).raised(0.008)
    };
    m.slab(&part(-0.06, -0.025, -0.012, 0.012), 0.024, SLEEVE);
    // In as far as it goes.
    m.slab(&part(-0.028, 0.012, -0.012, 0.012), 0.022, CLEAR);
    m.slab(&part(-0.022, 0.004, 0.012, 0.018), 0.014, CLIP);
}

/// A ring of dashes around the clock that you aim at.
pub fn ring(m: &mut Mesh, clock: &Place) {
    const DASHES: usize = 18;
    let place = clock.raised(0.03);
    let at = |turn: f32, by: f32| Vec2::splat(0.5) + Vec2::from_angle(turn * TAU) * by / 2.0;
    for i in 0..DASHES {
        let (from, to) = (i as f32 / DASHES as f32, (i as f32 + 0.62) / DASHES as f32);
        let corners = [at(from, 1.05), at(to, 1.05), at(to, 1.14), at(from, 1.14)];
        m.on(&place, &corners, HIGHLIGHT);
    }
}

pub fn ladder(m: &mut Mesh, ladder: &Ladder) {
    /// Half as wide at the top and at the foot.
    const TOP: f32 = 0.19;
    const FOOT: f32 = 0.29;
    let half = |y: f32| FOOT + (TOP - FOOT) * y / TRAY;
    for side in [-1.0, 1.0] {
        for (front, colour) in [(-1.0, WOOD.lit(0.8)), (1.0, WOOD)] {
            let (low, high) = (
                ladder.point(side * half(0.0), 0.0, front),
                ladder.point(side * half(TRAY), TRAY, front),
            );
            m.bar(low, high, 0.04, colour);
        }
    }
    let mut y = 0.33;
    while y < TRAY - 0.2 {
        let at = |x: f32, off: f32| ladder.point(x, y, 1.0) + ladder.out * off;
        let x = half(y);
        // Deep enough to stand on.
        for (off, colour) in [(-0.035, RUNG.lit(0.9)), (0.0, RUNG), (0.03, RUNG)] {
            m.bar(at(-x, off), at(x, off), 0.034, colour);
        }
        y += 0.33;
    }
    let tray = Place {
        centre: ladder.foot + Vec3::Y * TRAY,
        angle: ladder.out.x.atan2(ladder.out.z),
        size: vec2(2.0 * TOP + 0.08, 0.03),
    };
    m.cuboid(&tray, 0.17, RUNG);
}

/// Your hand in a work glove, its fingertips at this point of the clock. It either points,
/// or `holds` what is there.
pub fn glove(m: &mut Mesh, clock: &Place, camera: &Camera, at: Vec2, holds: bool) {
    let off = if holds { 0.045 } else { 0.06 };
    let tip = clock.centre + clock.right() * at.x + Vec3::Y * at.y + clock.normal() * off;
    // From somewhere below the right of the picture.
    let right = camera.forward().cross(Vec3::Y).normalize_or(Vec3::X);
    let elbow = camera.at + camera.forward() * 0.2 + right * 0.55 - Vec3::Y * 0.55;
    let back = (elbow - tip).normalize_or(Vec3::Z);
    // You always see the back of it.
    let side = back.cross(camera.at - tip).normalize_or(Vec3::X);
    let top = side.cross(back);
    // `held_block` has its front at -z: here the back of the hand, which you see.
    let point = |p: Vec3| tip + side * p.x + back * p.y - top * p.z;
    let mut block = |from: [f32; 3], to: [f32; 3], colour: Colour| {
        m.held_block(&point, Vec3::from(from), Vec3::from(to), colour);
    };
    let dark = GLOVE.lit(0.82);
    block([-0.030, 0.062, -0.016], [0.030, 0.125, 0.012], GLOVE);
    if holds {
        // Two fingers on one side and the thumb on the other.
        block([-0.026, 0.000, -0.012], [-0.009, 0.066, 0.008], GLOVE);
        block(
            [-0.007, 0.004, -0.012],
            [0.008, 0.066, 0.008],
            GLOVE.lit(0.92),
        );
        block([0.012, 0.002, -0.002], [0.030, 0.085, 0.016], dark);
    } else {
        block([-0.009, 0.000, -0.012], [0.008, 0.066, 0.006], GLOVE);
        for x in [-0.029, 0.011] {
            block([x, 0.040, -0.008], [x + 0.017, 0.068, 0.016], dark);
        }
        block([0.030, 0.060, -0.004], [0.046, 0.108, 0.012], dark);
    }
    block([-0.036, 0.122, -0.021], [0.036, 0.146, 0.018], CREAM);
    m.bar(tip + back * 0.144, elbow + back * 0.2, 0.058, OUT);
}

#[cfg(test)]
mod tests {
    use super::*;
    use defenestrate_world::ladder::{taken, top};
    use glam::vec3;

    #[test]
    fn the_cable_stays_above_the_windows() {
        let clock = Place {
            centre: vec3(0.0, 3.02, -5.0),
            angle: 0.0,
            size: Vec2::splat(0.32),
        };
        let most = taken(&clock);
        for out in [0.0, 0.5, 1.0] {
            let (mut m, mut shining) = (Mesh::default(), Mesh::default());
            cable(&mut m, &mut shining, &clock, out, out == 0.0);
            assert_eq!(shining.vertices.is_empty(), out > 0.0);
            for vertex in m.vertices.iter().chain(&shining.vertices) {
                let off = (vertex.at - most.centre).abs();
                assert!(off.y <= most.size.y / 2.0 && off.x <= most.size.x / 2.0 + 1e-3);
            }
        }
    }

    #[test]
    fn your_arm_is_never_in_the_wall() {
        let clock = Place {
            centre: vec3(0.0, 3.02, -5.0),
            angle: 0.0,
            size: Vec2::splat(0.32),
        };
        for at in [vec2(0.0, 0.0), vec2(-0.14, 0.05), vec2(0.45, 0.0)] {
            for holds in [false, true] {
                let mut m = Mesh::default();
                glove(&mut m, &clock, &top(&clock), at, holds);
                assert!(m.vertices.iter().all(|v| v.at.z > -5.0), "{at}");
            }
        }
    }
}
