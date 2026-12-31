//! What is outside the home room's window: a lawn a long way down, and the
//! building you are in.

use super::{
    cozy::{self, CREAM, FRAME},
    mesh::{Colour, Mesh, rgb},
};
use defenestrate_world::{
    jump::{FACADE, GROUND, MATTRESS},
    room::Place,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

/// How far away the sky is. The camera sees no farther than 400.
const SKY: f32 = 330.0;
const STOREY: f32 = 3.4;
const LAWN: Colour = rgb(0x84bb72);
const ROAD: Colour = rgb(0xe3d3ae);
const ROOFS: [Colour; 2] = [rgb(0xc4523a), rgb(0xa63d2f)];

pub fn outdoors(m: &mut Mesh, window: &Place) {
    land(m);
    building(m, window);
}

/// All but the building.
pub fn land(m: &mut Mesh) {
    sky(m);
    m.floor_ellipse(vec3(0.0, GROUND, 0.0), Vec2::splat(SKY), LAWN);
    hills(m);
    for (x, slant, y) in [(14.0, 4.0, 0.03), (46.0, -8.0, 0.03)] {
        let at = |x, z| vec3(x, GROUND + y, z);
        let (near, far) = (160.0, -160.0);
        let ends = [at(x, far), at(x + 5.0, far)];
        let other = [at(x + slant + 5.0, near), at(x + slant, near)];
        m.polygon(&[ends[0], ends[1], other[0], other[1]], Vec3::Y, ROAD);
    }
    for (i, (x, z)) in [
        (58.0, -24.0),
        (60.0, -6.0),
        (55.0, 14.0),
        (72.0, 30.0),
        (78.0, -38.0),
        (36.0, 4.0),
    ]
    .into_iter()
    .enumerate()
    {
        house(m, vec3(x, GROUND, z), ROOFS[i % 2]);
    }
    for i in 0..26 {
        let at = vec3(
            24.0 + (i * 37 % 90) as f32,
            GROUND,
            -85.0 + (i * 53 % 170) as f32,
        );
        tree(m, at, 5.0 + (i % 4) as f32);
    }
    mattress(m);
}

fn sky(m: &mut Mesh) {
    const SIDES: i32 = 24;
    // Up to how high above the horizon, in radians, and how blue.
    let bands = [
        (-0.12f32, 0xd6eef2),
        (0.05, 0xd6eef2),
        (0.14, 0xc3e5f0),
        (0.28, 0xb0dcee),
        (0.5, 0x9ed2ea),
        (FRAC_PI_2, 0x8fcdea),
    ];
    let at = |side: i32, up: f32| {
        let turn = side as f32 / SIDES as f32 * TAU;
        vec3(turn.cos() * up.cos(), up.sin(), turn.sin() * up.cos()) * SKY
    };
    for band in bands.windows(2) {
        let (from, (to, colour)) = (band[0].0, band[1]);
        for i in 0..SIDES {
            let corners = [at(i, from), at(i + 1, from), at(i + 1, to), at(i, to)];
            m.polygon(&corners, Vec3::Y, rgb(colour));
        }
    }
    // The sun and some clouds, facing the building.
    let mut round = |centre: Vec3, size: Vec2, colour| {
        let place = Place {
            centre,
            angle: -FRAC_PI_2,
            size,
        };
        m.ellipse(&place, Vec2::splat(0.5), Vec2::ONE, rgb(colour));
    };
    round(vec3(262.0, 62.0, -62.0), vec2(26.0, 26.0), 0xfff6c8);
    for (x, y, z, size) in [
        (200.0, 44.0, 60.0, 1.0),
        (190.0, 30.0, -110.0, 0.8),
        (220.0, 58.0, -10.0, 0.7),
    ] {
        for (up, along, wide) in [(0.0, 0.0, 9.0), (-3.0, -10.0, 6.0), (-2.0, 10.0, 7.0)] {
            let centre = vec3(x, y + up * size, z + along * size);
            round(centre, vec2(2.8, 1.4) * wide * size, 0xffffff);
        }
    }
}

fn hills(m: &mut Mesh) {
    for (x, z, wide, high, colour) in [
        (255.0, -120.0, 150.0, 46.0, 0x9cc9a0),
        (250.0, 70.0, 170.0, 52.0, 0x8fc295),
        (210.0, -20.0, 110.0, 28.0, 0x74ad74),
    ] {
        let at = |along: f32, up: f32| vec3(x, GROUND + high * up, z + wide * along);
        let ridge = [
            at(-1.0, 0.0),
            at(-0.4, 0.75),
            at(0.0, 1.0),
            at(0.55, 0.6),
            at(1.0, 0.0),
        ];
        m.polygon(&ridge, Vec3::NEG_X, rgb(colour));
    }
}

fn house(m: &mut Mesh, at: Vec3, roof: Colour) {
    let (wide, high, long) = (6.0, 4.0, 8.0);
    let top = at + vec3(wide, high, long);
    m.block(at, top, rgb(0xf0dcb4));
    let ridge = |z: f32| vec3(at.x + wide / 2.0, top.y + 3.0, z);
    let (a, b) = (at.z - 0.5, top.z + 0.5);
    for (x, side) in [(at.x - 0.5, -1.0), (top.x + 0.5, 1.0)] {
        let slope = [vec3(x, top.y, a), ridge(a), ridge(b), vec3(x, top.y, b)];
        m.polygon(&slope, vec3(side, 1.0, 0.0).normalize(), roof);
    }
    let front = Place {
        centre: vec3(at.x - 0.05, at.y + high / 2.0, at.z + long / 2.0),
        angle: -FRAC_PI_2,
        size: vec2(long, high),
    };
    m.rect(&front, vec2(0.42, 0.4), vec2(0.58, 1.0), rgb(0x4f8576));
}

fn tree(m: &mut Mesh, at: Vec3, high: f32) {
    let round = |i: i32| 0.6 + i as f32 * FRAC_PI_2;
    let foot = |i: i32| at + vec3(round(i).cos() * 2.0, 1.0, round(i).sin() * 2.0);
    for i in 0..4 {
        let way = round(i) + FRAC_PI_2 / 2.0;
        let normal = vec3(way.cos(), 0.5, way.sin()).normalize();
        let colour = [0x4c9a5f, 0x3f8a55][i as usize % 2];
        let tip = at + Vec3::Y * (high + 1.0);
        m.polygon(&[foot(i), foot(i + 1), tip], normal, rgb(colour));
    }
}

/// And around it, what was thrown out before you.
fn mattress(m: &mut Mesh) {
    let half = vec2(2.2, 3.0);
    let low = vec3(MATTRESS.x - half.x, GROUND, MATTRESS.z - half.y);
    let high = vec3(MATTRESS.x + half.x, MATTRESS.y, MATTRESS.z + half.y);
    m.block(low, high, rgb(0xfbf0dc));
    for i in 0..5 {
        let x = low.x + i as f32 * 0.95;
        let (a, b) = (vec2(x, low.z), vec2(x + 0.5, high.z));
        m.flat(a, b, MATTRESS.y + 0.03, true, rgb(0x6f9bc4));
    }
    let pillow = MATTRESS + vec3(-1.3, 0.0, -2.7);
    m.block(pillow, pillow + vec3(2.6, 0.4, 1.0), rgb(0xffffff));

    for (i, (x, z, turn)) in [
        (4.0, 3.2, 0.4f32),
        (3.6, -3.5, 1.2),
        (-2.6, 5.0, 2.0),
        (6.0, 0.6, 0.9),
        (5.0, 6.0, 2.4),
    ]
    .into_iter()
    .enumerate()
    {
        let centre = vec3(MATTRESS.x + x, GROUND + 0.1, MATTRESS.z + z);
        let across = vec3(turn.cos(), 0.1, turn.sin());
        let down = vec3(-turn.sin(), 0.0, turn.cos()) * 0.75;
        let screen = [rgb(0x1f2430), rgb(0xf5f3ec)][i % 2];
        for (up, size, colour) in [(0.0, 1.0, FRAME), (0.04, 0.88, screen)] {
            let (a, d, c) = (across * size, down * size, centre + Vec3::Y * up);
            m.polygon(
                &[c - a - d, c + a - d, c + a + d, c - a + d],
                Vec3::Y,
                colour,
            );
        }
    }
}

/// The wall outside, with the window you came out of open in it.
fn building(m: &mut Mesh, window: &Place) {
    const WALL: Colour = rgb(0xd9b48c);
    const HALF: f32 = 35.0;
    const TOP: f32 = 14.0;
    let facing = |y: f32, z: f32, size| Place {
        centre: vec3(FACADE, y, z),
        angle: FRAC_PI_2,
        size,
    };
    let (y, z) = (window.centre.y, window.centre.z);
    let (w, h) = (window.size.x / 2.0, window.size.y / 2.0);
    let mut part = |y: [f32; 2], z: [f32; 2]| {
        let size = vec2(z[1] - z[0], y[1] - y[0]);
        let middle = facing((y[0] + y[1]) / 2.0, (z[0] + z[1]) / 2.0, size);
        m.fill(&middle, WALL);
    };
    part([GROUND, y - h], [-HALF, HALF]);
    part([y + h, TOP], [-HALF, HALF]);
    part([y - h, y + h], [-HALF, z - w]);
    part([y - h, y + h], [z + w, HALF]);

    for storey in -2.. {
        let level = y - storey as f32 * STOREY;
        if level - 1.75 < GROUND {
            break;
        }
        m.slab(
            &facing(level - 1.68, 0.0, vec2(2.0 * HALF, 0.15)),
            0.08,
            rgb(0xc49b72),
        );
        for i in -6..7i32 {
            let pane = facing(level, z + i as f32 * 4.2, window.size);
            m.frame(&pane, 0.09, 0.06, CREAM);
            if storey == 0 && i == 0 {
                continue;
            }
            let lit = (i * 7 + storey * 3) % 5 == 0;
            let glass = rgb(if lit { 0xffe3a0 } else { 0x9fcfe4 });
            m.fill(&pane.raised(0.02), glass);
            cozy::crossbars(m, &pane);
        }
    }
}
