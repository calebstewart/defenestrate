//! What is outside the home room's window: a lawn a long way down, and the
//! building you are in.

use super::{
    cozy::{self, CREAM, FRAME},
    light::{HOMELY, Light, NIGHT_SKY, star, sun},
    mesh::{Colour, Mesh, rgb},
    roof,
};
use defenestrate_world::{
    jump::{FACADE, GROUND, MATTRESS},
    roof::{self as top, ABOVE},
    room::Place,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

/// How far away the sky is. The camera sees no farther than 400.
const SKY: f32 = 330.0;
const STOREY: f32 = 3.4;
const LAWN: Colour = rgb(0x84bb72);
const ROAD: Colour = rgb(0xe3d3ae);
/// Where the houses stand.
const HOUSES: [(f32, f32); 6] = [
    (58.0, -24.0),
    (60.0, -6.0),
    (55.0, 14.0),
    (72.0, 30.0),
    (78.0, -38.0),
    (36.0, 4.0),
];
/// And those that you see only from the roof.
const OTHER_HOUSES: [(f32, f32); 10] = [
    (-60.0, -10.0),
    (-55.0, 18.0),
    (-75.0, 40.0),
    (-70.0, -40.0),
    (20.0, 60.0),
    (-10.0, 70.0),
    (25.0, -62.0),
    (-15.0, -75.0),
    (60.0, 62.0),
    (-60.0, 75.0),
];
const ROOFS: [Colour; 2] = [rgb(0xc4523a), rgb(0xa63d2f)];

pub fn outdoors(m: &mut Mesh, window: &Place, light: Light) {
    land(m, light);
    building(m, window, light);
}

/// What you see all round from `up` metres above the home room.
pub fn panorama(m: &mut Mesh, light: Light, up: f32) {
    let from = m.vertices.len();
    land(m, light);
    behind(m, light);
    for vertex in &mut m.vertices[from..] {
        vertex.at.y -= up;
    }
}

/// What no window shows: the land on the other three sides of the building.
fn behind(m: &mut Mesh, light: Light) {
    let mut round = |turn: f32, up: f32, wide: f32| {
        let out = vec3(turn.cos(), 0.0, turn.sin());
        let side = vec3(-out.z, 0.0, out.x);
        let corners: Vec<Vec3> = (0..20)
            .map(|i| {
                let p = Vec2::from_angle(i as f32 / 20.0 * TAU) * vec2(1.4, 0.7) * wide;
                out * 215.0 + Vec3::Y * (up + p.y) + side * p.x
            })
            .collect();
        m.polygon(&corners, -out, light.sky(0xffffff, 0x343d6b));
    };
    for (turn, up, size) in [
        (70.0f32, 48.0, 0.9),
        (118.0, 34.0, 1.0),
        (165.0, 52.0, 0.8),
        (214.0, 38.0, 1.1),
        (262.0, 50.0, 0.9),
    ] {
        for (along, lower, wide) in [(0.0, 0.0, 9.0), (-2.7, 3.0, 6.0), (2.7, 2.0, 7.0)] {
            round(
                (turn + along * size).to_radians(),
                up - lower * size,
                wide * size,
            );
        }
    }
    let from = m.vertices.len();
    for (turn, far, wide, high, colour) in [
        (72.0f32, 255.0, 160.0, 44.0, 0x9cc9a0),
        (160.0, 250.0, 170.0, 45.0, 0x9cc9a0),
        (248.0, 255.0, 160.0, 46.0, 0x9cc9a0),
        (114.0, 240.0, 150.0, 50.0, 0x8fc295),
        (205.0, 235.0, 150.0, 52.0, 0x8fc295),
        (290.0, 240.0, 150.0, 50.0, 0x8fc295),
        // Where the sky cuts off those that you see from the window.
        (41.0, 215.0, 95.0, 37.0, 0x74ad74),
        (319.0, 215.0, 95.0, 37.0, 0x74ad74),
    ] {
        let turn = turn.to_radians();
        let out = vec3(turn.cos(), 0.0, turn.sin());
        let side = vec3(-out.z, 0.0, out.x);
        let foot = out * far + Vec3::Y * GROUND;
        let at = |along: f32, up: f32| foot + side * wide * along + Vec3::Y * high * up;
        let ridge = RIDGE.map(|(along, up)| at(along, up));
        m.polygon(&ridge, -out, rgb(colour));
    }
    let road = |x: f32, z: f32| vec3(x, GROUND + 0.03, z);
    let corners = [
        road(-40.0, -160.0),
        road(-35.0, -160.0),
        road(-31.0, 160.0),
        road(-36.0, 160.0),
    ];
    m.polygon(&corners, Vec3::Y, ROAD);
    for (i, (x, z)) in OTHER_HOUSES.into_iter().enumerate() {
        house(m, vec3(x, GROUND, z), ROOFS[i % 2]);
    }
    let mut trees = 0;
    for i in 0..90u32 {
        let share = |by: f32| (i as f32 * by).fract();
        let (turn, far) = (share(0.618_034) * TAU, 26.0 + share(0.754_878) * 85.0);
        let (x, z) = (turn.cos() * far, turn.sin() * far);
        let (house, road) = (
            OTHER_HOUSES
                .iter()
                .any(|(a, b)| (-3.0..9.0).contains(&(x - a)) && (-3.0..11.0).contains(&(z - b))),
            (-43.0..-28.0).contains(&x) || (x > 10.0 && x < 20.0),
        );
        // Those at the front are there already.
        if !(house || road || (x > 20.0 && z.abs() < 86.0)) {
            tree(m, vec3(x, GROUND, z), 5.0 + (i % 4) as f32);
            trees += 1;
        }
    }
    debug_assert!(trees > 30);
    light.darken(m, from);
    if light.night > 0.0 {
        for (x, z) in OTHER_HOUSES {
            lit_windows(m, vec3(x, GROUND, z), light);
        }
    }
}

/// All but the building.
pub fn land(m: &mut Mesh, light: Light) {
    sky(m, light);
    let from = m.vertices.len();
    m.floor_ellipse(vec3(0.0, GROUND, 0.0), Vec2::splat(SKY), LAWN);
    hills(m);
    for (x, slant, y) in [(14.0, 4.0, 0.03), (46.0, -8.0, 0.03)] {
        let at = |x, z| vec3(x, GROUND + y, z);
        let (near, far) = (160.0, -160.0);
        let ends = [at(x, far), at(x + 5.0, far)];
        let other = [at(x + slant + 5.0, near), at(x + slant, near)];
        m.polygon(&[ends[0], ends[1], other[0], other[1]], Vec3::Y, ROAD);
    }
    for (i, (x, z)) in HOUSES.into_iter().enumerate() {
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
    light.darken(m, from);
    if light.night > 0.0 {
        for (x, z) in HOUSES {
            lit_windows(m, vec3(x, GROUND, z), light);
        }
    }
}

fn sky(m: &mut Mesh, light: Light) {
    const SIDES: i32 = 24;
    // Up to how high above the horizon, in radians, and how blue.
    let bands = [
        (-0.12f32, 0xd6eef2),
        (0.05, 0xd6eef2),
        (0.14, 0xc3e5f0),
        (0.28, 0xb0dcee),
        (0.5, 0x9ed2ea),
        // In steps, so that none cuts far into the dome, where the stars are.
        (0.8, 0x8fcdea),
        (1.15, 0x8fcdea),
        (FRAC_PI_2, 0x8fcdea),
    ];
    let by_night = |up: f32, day: u32| {
        let high = (up / 0.9).clamp(0.0, 1.0);
        let [low, top] = NIGHT_SKY.map(rgb);
        light.sky(day, low.towards(top, high).0)
    };
    let at = |side: i32, up: f32| {
        let turn = side as f32 / SIDES as f32 * TAU;
        vec3(turn.cos() * up.cos(), up.sin(), turn.sin() * up.cos()) * SKY
    };
    for band in bands.windows(2) {
        let (from, (to, colour)) = (band[0].0, band[1]);
        for i in 0..SIDES {
            let corners = [at(i, from), at(i + 1, from), at(i + 1, to), at(i, to)];
            m.polygon(&corners, Vec3::Y, by_night(to, colour));
        }
    }
    if light.night > 0.0 {
        for i in 0..160u32 {
            // Scattered evenly, but in no pattern that shows.
            let share = |by: f32| (i as f32 * by).fract();
            let (turn, up) = (share(0.618_034) * TAU, 0.06 + share(0.754_878) * 1.1);
            let out = vec3(turn.cos() * up.cos(), up.sin(), turn.sin() * up.cos());
            let colour = star(by_night(up, 0x9ed2ea), light);
            let side = out.cross(Vec3::Y).normalize_or(Vec3::X);
            let above = side.cross(out);
            let size = SKY * 0.0011 * (1.0 + share(0.569_84));
            let at = out * SKY * 0.96;
            let corners = [
                at - side * size,
                at + above * size,
                at + side * size,
                at - above * size,
            ];
            m.polygon(&corners, Vec3::Y, colour);
        }
    }
    let disc = Place {
        centre: vec3(262.0, 62.0, -62.0),
        angle: -FRAC_PI_2,
        size: Vec2::splat(26.0),
    };
    let behind = by_night(0.22, 0xb0dcee);
    sun(
        m,
        |at| disc.point(at * vec2(0.5, -0.5) + 0.5),
        disc.normal(),
        1.0,
        behind,
        light,
    );
    // Some clouds, facing the building.
    let mut round = |centre: Vec3, size: Vec2, colour| {
        let place = Place {
            centre,
            angle: -FRAC_PI_2,
            size,
        };
        m.ellipse(&place, Vec2::splat(0.5), Vec2::ONE, colour);
    };
    for (x, y, z, size) in [
        (200.0, 44.0, 60.0, 1.0),
        (190.0, 30.0, -110.0, 0.8),
        (220.0, 58.0, -10.0, 0.7),
    ] {
        for (up, along, wide) in [(0.0, 0.0, 9.0), (-3.0, -10.0, 6.0), (-2.0, 10.0, 7.0)] {
            let centre = vec3(x, y + up * size, z + along * size);
            round(
                centre,
                vec2(2.8, 1.4) * wide * size,
                light.sky(0xffffff, 0x343d6b),
            );
        }
    }
}

/// How a hill goes up and down: along it, and up, as shares of its size.
const RIDGE: [(f32, f32); 5] = [
    (-1.0, 0.0),
    (-0.4, 0.75),
    (0.0, 1.0),
    (0.55, 0.6),
    (1.0, 0.0),
];

fn hills(m: &mut Mesh) {
    for (x, z, wide, high, colour) in [
        (255.0, -120.0, 150.0, 46.0, 0x9cc9a0),
        (250.0, 70.0, 170.0, 52.0, 0x8fc295),
        (210.0, -20.0, 110.0, 28.0, 0x74ad74),
    ] {
        let at = |along: f32, up: f32| vec3(x, GROUND + high * up, z + wide * along);
        let ridge = RIDGE.map(|(along, up)| at(along, up));
        m.polygon(&ridge, Vec3::NEG_X, rgb(colour));
    }
}

/// How wide, high and long a house is.
const HOUSE: Vec3 = vec3(6.0, 4.0, 8.0);

/// Its side towards the building.
fn front(at: Vec3) -> Place {
    let (x, angle) = if at.x > 0.0 {
        (-0.05, -FRAC_PI_2)
    } else {
        (HOUSE.x + 0.05, FRAC_PI_2)
    };
    Place {
        centre: at + vec3(x, HOUSE.y / 2.0, HOUSE.z / 2.0),
        angle,
        size: vec2(HOUSE.z, HOUSE.y),
    }
}

/// Either side of its door. By day you do not see them.
fn lit_windows(m: &mut Mesh, at: Vec3, light: Light) {
    let colour = light.sky(0xf0dcb4, HOMELY.0);
    for x in [0.14, 0.68] {
        m.rect(&front(at), vec2(x, 0.4), vec2(x + 0.18, 0.7), colour);
    }
}

fn house(m: &mut Mesh, at: Vec3, roof: Colour) {
    let [wide, high, long] = HOUSE.to_array();
    let top = at + vec3(wide, high, long);
    m.block(at, top, rgb(0xf0dcb4));
    let ridge = |z: f32| vec3(at.x + wide / 2.0, top.y + 3.0, z);
    let (a, b) = (at.z - 0.5, top.z + 0.5);
    for (x, side) in [(at.x - 0.5, -1.0), (top.x + 0.5, 1.0)] {
        let slope = [vec3(x, top.y, a), ridge(a), ridge(b), vec3(x, top.y, b)];
        m.polygon(&slope, vec3(side, 1.0, 0.0).normalize(), roof);
    }
    m.rect(&front(at), vec2(0.42, 0.4), vec2(0.58, 1.0), rgb(0x4f8576));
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

/// The wall outside, with the window you came out of open in it. That is on the top floor,
/// with the roof and its railing over it.
fn building(m: &mut Mesh, window: &Place, light: Light) {
    let from = m.vertices.len();
    let mut homely = Vec::new();
    const WALL: Colour = rgb(0xd9b48c);
    const HALF: f32 = 35.0;
    const TOP: f32 = ABOVE + top::WALL;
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

    for storey in 0.. {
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
            let home = (i * 7 + storey * 3).rem_euclid(5);
            let lit = (i * 7 + storey * 3) % 5 == 0;
            let glass = rgb(if lit { 0xffe3a0 } else { 0x9fcfe4 });
            m.fill(&pane.raised(0.02), glass);
            if home < 2 {
                homely.push((pane.raised(0.022), glass));
            }
            cozy::crossbars(m, &pane);
        }
    }
    roof::railing(m, vec2(FACADE, -HALF), vec2(FACADE, HALF), ABOVE, 42);
    light.darken(m, from);
    if light.night > 0.0 {
        for (pane, glass) in homely {
            m.fill(&pane, glass.towards(HOMELY, light.night));
        }
    }
}
