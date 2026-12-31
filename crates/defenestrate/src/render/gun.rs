//! The portal gun, its shot, and the portal it opens.

use super::mesh::{Colour, Mesh, rgb};
use defenestrate_world::{gun::Grip, room::Quad};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

const DARK: Colour = rgb(0x4a1477);
const PURPLE: Colour = rgb(0x7d1fa0);
const MAGENTA: Colour = rgb(0xc3269f);
const PINK: Colour = rgb(0xff5fc4);
const PALE: Colour = rgb(0xffd6f2);
/// Between the layers of a portal, and from the wall to the first. That one
/// must clear the skirting board.
const LAYER: f32 = 0.004;
const OFF_WALL: f32 = 0.026;

/// In your hand.
pub fn gun(m: &mut Mesh, grip: &Grip, just_fired: bool) {
    let muzzle = if just_fired { PALE } else { PINK };
    for (from, to, colour) in [
        ([-0.013, -0.075, -0.01], [0.013, -0.012, 0.022], 0x8a5636),
        ([-0.027, -0.02, -0.02], [0.027, 0.03, 0.08], 0xfbf0dc),
        ([-0.029, -0.004, 0.0], [0.029, 0.006, 0.06], 0xc4523a),
        ([-0.014, 0.03, 0.005], [0.014, 0.052, 0.055], 0xc3269f),
        ([-0.008, 0.052, 0.013], [0.008, 0.058, 0.035], 0xffd6f2),
        ([-0.016, -0.009, 0.07], [0.016, 0.023, 0.155], 0x5a4632),
    ] {
        block(m, grip, from.into(), to.into(), rgb(colour));
    }
    let (from, to) = (vec3(-0.011, -0.004, 0.15), vec3(0.011, 0.018, 0.175));
    block(m, grip, from, to, muzzle);
}

/// A box in the gun's own terms. So near, the room's light is too even to tell
/// its sides apart, so they are shaded here.
fn block(m: &mut Mesh, grip: &Grip, a: Vec3, b: Vec3, colour: Colour) {
    let middle = (a + b) / 2.0;
    let half = (b - a) / 2.0;
    for (out, u, v, light) in [
        (Vec3::NEG_Z, Vec3::X, Vec3::Y, 1.0),
        (Vec3::Z, Vec3::X, Vec3::Y, 0.8),
        (Vec3::NEG_X, Vec3::Z, Vec3::Y, 0.84),
        (Vec3::X, Vec3::Z, Vec3::Y, 0.95),
        (Vec3::Y, Vec3::X, Vec3::Z, 1.08),
        (Vec3::NEG_Y, Vec3::X, Vec3::Z, 0.7),
    ] {
        let corner = |x: f32, y: f32| grip.point(middle + (out + u * x + v * y) * half);
        let corners = [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ];
        m.polygon(&corners, Vec3::Y, colour.lit(light));
    }
}

/// On its way to the wall, seen from `eye`.
pub fn bolt(m: &mut Mesh, at: Vec3, eye: Vec3) {
    let way = (eye - at).normalize_or(Vec3::Z);
    let across = way.cross(Vec3::Y).normalize_or(Vec3::X);
    let up = across.cross(way);
    // A dot from afar would be too small to follow.
    let size = 0.035 + 0.008 * at.distance(eye);
    let layers = [
        (1.0, Colour(PINK.0, 0.4)),
        (0.6, PINK),
        (0.3, rgb(0xffffff)),
    ];
    for (i, (share, colour)) in layers.into_iter().enumerate() {
        let quad = Quad {
            centre: at + way * i as f32 * 0.002,
            across: across * size * share * 2.0,
            down: -up * size * share * 2.0,
        };
        oval(m, &quad, way, 1.0, 0.0, 0.0, colour);
    }
}

/// Which end of the portal you are at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// It leads home.
    Out,
    /// At home. It leads back.
    Home,
}

/// The portal, open by `grown` from 0 to 1, `time` seconds into its swirling.
pub fn portal(m: &mut Mesh, on: &Quad, end: End, grown: f32, time: f32) {
    if grown <= 0.0 {
        return;
    }
    let normal = on.down.cross(on.across).normalize_or(Vec3::Y);
    let on = Quad {
        centre: on.centre,
        across: on.across * grown,
        down: on.down * grown,
    };
    let layer = |i: i32| Quad {
        centre: on.centre + normal * (OFF_WALL + LAYER * i as f32),
        ..on
    };
    let glow = Colour(PINK.0, 0.35);
    oval(m, &layer(0), normal, 1.09, 0.05, time * 1.5, glow);
    oval(m, &layer(1), normal, 1.0, 0.045, time, PINK);
    oval(m, &layer(2), normal, 0.88, 0.03, -time, MAGENTA);
    oval(m, &layer(3), normal, 0.74, 0.03, time * 1.3, PURPLE);
    let mut shape = |i: i32, corners: &[Vec2], colour| {
        let quad = layer(i);
        let corners: Vec<_> = corners.iter().map(|uv| point(&quad, *uv)).collect();
        m.polygon(&corners, normal, colour);
    };

    // Four arms winding in.
    const STEPS: i32 = 10;
    for arm in 0..4 {
        let edges = |i: i32| {
            let radius = 0.42 - i as f32 * 0.03;
            let angle = arm as f32 * FRAC_PI_2 - time * 1.1 + i as f32 * 0.28;
            let wide = 0.5 * (1.0 - i as f32 / 11.0);
            [angle, angle + wide].map(|a| 0.5 + vec2(a.cos(), a.sin()) * radius)
        };
        let colour = if arm % 2 == 0 { DARK } else { MAGENTA };
        for i in 0..STEPS {
            let ([a, b], [d, c]) = (edges(i), edges(i + 1));
            shape(4, &[a, b, c, d], colour);
        }
    }

    // As tall as it is wide, whatever shape the portal is.
    let square = on.across.length() / on.down.length();
    let at = |x: f32, y: f32| vec2(0.5 + x, 0.5 + y * square);
    let eye: Vec<Vec2> = (0..28)
        .map(|i| i as f32 / 28.0 * TAU)
        .map(|a| at(a.cos() * 0.18, a.sin() * 0.25))
        .collect();
    shape(5, &eye, DARK);
    match end {
        End::Out => {
            shape(
                6,
                &[at(0.0, -0.13), at(0.12, -0.01), at(-0.12, -0.01)],
                PALE,
            );
            let walls = [
                at(-0.09, -0.012),
                at(0.09, -0.012),
                at(0.09, 0.13),
                at(-0.09, 0.13),
            ];
            shape(6, &walls, PALE);
            let door = [
                at(-0.025, 0.04),
                at(0.025, 0.04),
                at(0.025, 0.13),
                at(-0.025, 0.13),
            ];
            shape(7, &door, PURPLE);
        }
        End::Home => {
            shape(6, &[at(-0.15, 0.0), at(0.0, -0.13), at(0.0, 0.13)], PALE);
            let shaft = [
                at(-0.002, -0.05),
                at(0.14, -0.05),
                at(0.14, 0.05),
                at(-0.002, 0.05),
            ];
            shape(6, &shaft, PALE);
        }
    }
}

fn point(quad: &Quad, uv: Vec2) -> Vec3 {
    quad.centre + quad.across * (uv.x - 0.5) + quad.down * (uv.y - 0.5)
}

/// An oval over `share` of a quad, its edge ragged by `rag`.
fn oval(m: &mut Mesh, quad: &Quad, normal: Vec3, share: f32, rag: f32, turn: f32, colour: Colour) {
    const POINTS: i32 = 48;
    let edge = |i: i32| {
        let angle = (i % POINTS) as f32 / POINTS as f32 * TAU;
        let wave = (5.0 * angle + turn).sin() * 0.6 + (11.0 * angle - turn * 1.7).sin() * 0.4;
        let radius = share / 2.0 * (1.0 + rag * wave);
        point(quad, 0.5 + vec2(angle.cos(), angle.sin()) * radius)
    };
    for i in 0..POINTS {
        m.polygon(&[quad.centre, edge(i), edge(i + 1)], normal, colour);
    }
}
