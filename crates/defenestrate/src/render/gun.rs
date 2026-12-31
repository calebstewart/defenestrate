//! The portal gun, its shot, and the portal it opens.

use super::mesh::{Colour, Mesh, rgb};
use defenestrate_world::{
    gun::{Grip, Gun},
    room::Quad,
    workspace::Workspace,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

/// The colours of a gun and of the portal it opens, from dark to light.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: Colour,
    pub deep: Colour,
    pub middle: Colour,
    pub light: Colour,
    pub pale: Colour,
}

impl Palette {
    pub const HOME: Palette = Palette {
        dark: rgb(0x4a1477),
        deep: rgb(0x7d1fa0),
        middle: rgb(0xc3269f),
        light: rgb(0xff5fc4),
        pale: rgb(0xffd6f2),
    };

    pub fn for_gun(gun: Gun) -> Palette {
        match gun {
            Gun::Home => Palette::HOME,
            Gun::Workspace(workspace) => Palette::of(workspace),
        }
    }

    pub fn of(workspace: Workspace) -> Palette {
        const SHADE: u32 = 0x101018;
        let colour = workspace.colour();
        Palette {
            dark: mixed(colour, SHADE, 0.68),
            deep: mixed(colour, SHADE, 0.38),
            middle: rgb(colour),
            light: mixed(colour, 0xffffff, 0.32),
            pale: mixed(colour, 0xffffff, 0.86),
        }
    }
}

fn mixed(from: u32, to: u32, share: f32) -> Colour {
    let part = |shift: u32| {
        let of = |colour: u32| (colour >> shift & 0xff) as f32;
        ((of(from) + (of(to) - of(from)) * share).round() as u32) << shift
    };
    rgb(part(16) | part(8) | part(0))
}

/// Between the layers of a portal, and from the wall to the first. That one
/// must clear the skirting board.
const LAYER: f32 = 0.004;
const OFF_WALL: f32 = 0.026;

/// In your hand, on its side or on the rack.
pub fn gun(m: &mut Mesh, grip: &Grip, which: Gun, just_fired: bool) {
    let palette = Palette::for_gun(which);
    let muzzle = if just_fired {
        palette.pale
    } else {
        palette.light
    };
    let point = |own| grip.point(own);
    let (wood, cream) = (rgb(0x8a5636), rgb(0xfbf0dc));
    m.held_block(
        &point,
        vec3(-0.013, -0.075, -0.01),
        vec3(0.013, -0.012, 0.022),
        wood,
    );
    let barrel = rgb(0x5a4632);
    m.held_block(
        &point,
        vec3(-0.016, -0.009, 0.07),
        vec3(0.016, 0.023, 0.155),
        barrel,
    );
    let mut block = |from: [f32; 3], to: [f32; 3], colour| {
        m.held_block(&point, from.into(), to.into(), colour);
    };
    match which {
        Gun::Home => {
            block([-0.027, -0.02, -0.02], [0.027, 0.03, 0.08], cream);
            block([-0.029, -0.004, 0.0], [0.029, 0.006, 0.06], rgb(0xc4523a));
            block([-0.014, 0.03, 0.005], [0.014, 0.052, 0.055], palette.middle);
            block([-0.008, 0.052, 0.013], [0.008, 0.058, 0.035], palette.pale);
        }
        Gun::Workspace(workspace) => {
            block([-0.027, -0.02, -0.02], [0.027, 0.03, 0.08], palette.middle);
            block([-0.0285, -0.017, -0.012], [0.0285, -0.009, 0.072], cream);
            block([-0.008, 0.03, 0.03], [0.008, 0.042, 0.07], palette.deep);
            // Its plate faces you.
            block([-0.021, 0.03, 0.0], [0.021, 0.072, 0.008], cream);
            let quad = |centre: Vec3, across: Vec3, down: Vec3| Quad {
                centre: grip.point(centre),
                across: grip.point(centre + across) - grip.point(centre),
                down: grip.point(centre + down) - grip.point(centre),
            };
            let plate = quad(vec3(0.0, 0.051, -0.0006), Vec3::X * 0.03, Vec3::Y * -0.03);
            number(m, &plate, workspace.number(), rgb(0x4a3324));
            for side in [-1.0, 1.0] {
                let centre = vec3(0.0276 * side, 0.011, 0.03);
                let on = quad(centre, Vec3::Z * 0.03 * side, Vec3::Y * -0.03);
                number(m, &on, workspace.number(), cream);
            }
        }
    }
    let (from, to) = (vec3(-0.011, -0.004, 0.15), vec3(0.011, 0.018, 0.175));
    m.held_block(&point, from, to, muzzle);
}

/// On its way to the wall, seen from `eye`.
pub fn bolt(m: &mut Mesh, at: Vec3, eye: Vec3, palette: &Palette) {
    let way = (eye - at).normalize_or(Vec3::Z);
    let across = way.cross(Vec3::Y).normalize_or(Vec3::X);
    let up = across.cross(way);
    // A dot from afar would be too small to follow.
    let size = 0.035 + 0.008 * at.distance(eye);
    let layers = [
        (1.0, Colour(palette.light.0, 0.4)),
        (0.6, palette.light),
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

/// What there is to see in the middle of a portal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eye {
    /// It leads home.
    House,
    /// It leads to the workspace with this number.
    Number(u32),
    /// It leads back where you came from.
    Back,
}

/// The portal, open by `grown` from 0 to 1, `time` seconds into its swirling.
pub fn portal(m: &mut Mesh, on: &Quad, eye: Eye, palette: &Palette, grown: f32, time: f32) {
    if grown <= 0.0 {
        return;
    }
    let Palette {
        dark,
        deep,
        middle,
        light,
        pale,
    } = *palette;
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
    let glow = Colour(light.0, 0.35);
    oval(m, &layer(0), normal, 1.09, 0.05, time * 1.5, glow);
    oval(m, &layer(1), normal, 1.0, 0.045, time, light);
    oval(m, &layer(2), normal, 0.88, 0.03, -time, middle);
    oval(m, &layer(3), normal, 0.74, 0.03, time * 1.3, deep);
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
        let colour = if arm % 2 == 0 { dark } else { middle };
        for i in 0..STEPS {
            let ([a, b], [d, c]) = (edges(i), edges(i + 1));
            shape(4, &[a, b, c, d], colour);
        }
    }

    // As tall as it is wide, whatever shape the portal is.
    let square = on.across.length() / on.down.length();
    let at = |x: f32, y: f32| vec2(0.5 + x, 0.5 + y * square);
    let pupil: Vec<Vec2> = (0..28)
        .map(|i| i as f32 / 28.0 * TAU)
        .map(|a| at(a.cos() * 0.18, a.sin() * 0.25))
        .collect();
    shape(5, &pupil, dark);
    match eye {
        Eye::House => {
            shape(
                6,
                &[at(0.0, -0.13), at(0.12, -0.01), at(-0.12, -0.01)],
                pale,
            );
            let walls = [
                at(-0.09, -0.012),
                at(0.09, -0.012),
                at(0.09, 0.13),
                at(-0.09, 0.13),
            ];
            shape(6, &walls, pale);
            let door = [
                at(-0.025, 0.04),
                at(0.025, 0.04),
                at(0.025, 0.13),
                at(-0.025, 0.13),
            ];
            shape(7, &door, deep);
        }
        Eye::Number(what) => {
            let quad = layer(6);
            let share = 0.34;
            let on = Quad {
                down: quad.down * share * square,
                across: quad.across * share,
                ..quad
            };
            number(m, &on, what, pale);
        }
        Eye::Back => {
            shape(6, &[at(-0.15, 0.0), at(0.0, -0.13), at(0.0, 0.13)], pale);
            let shaft = [
                at(-0.002, -0.05),
                at(0.14, -0.05),
                at(0.14, 0.05),
                at(-0.002, 0.05),
            ];
            shape(6, &shaft, pale);
        }
    }
}

fn point(quad: &Quad, uv: Vec2) -> Vec3 {
    quad.centre + quad.across * (uv.x - 0.5) + quad.down * (uv.y - 0.5)
}

/// How wide a digit is for its height, and its strokes.
const DIGIT: f32 = 0.62;
const STROKE: f32 = 0.19;

/// Large, upright digits, as high as the quad and in its middle.
pub fn number(m: &mut Mesh, on: &Quad, number: u32, colour: Colour) {
    let text = number.to_string();
    // Metres for each unit of height, however wide the quad is.
    let high = on.down.length();
    let (across, down) = (on.across.normalize_or(Vec3::X) * high, on.down);
    let start = -(text.len() as f32 * DIGIT) / 2.0;
    let normal = on.down.cross(on.across).normalize_or(Vec3::Y);
    for (i, digit) in text.bytes().enumerate() {
        let corner = on.centre + across * (start + i as f32 * DIGIT) - down * 0.5;
        let at = |p: Vec2| corner + across * p.x + down * p.y;
        for line in strokes(digit - b'0') {
            for ends in line.windows(2) {
                let along = (ends[1] - ends[0]).normalize_or(Vec2::X);
                let side = along.perp() * STROKE / 2.0;
                let corners = [
                    ends[0] - side,
                    ends[1] - side,
                    ends[1] + side,
                    ends[0] + side,
                ];
                m.polygon(&corners.map(at), normal, colour);
            }
            // Round off where two of them meet.
            for joint in &line[1..line.len() - 1] {
                let round = (0..10).map(|i| {
                    let angle = i as f32 / 10.0 * TAU;
                    at(*joint + vec2(angle.cos(), angle.sin()) * STROKE / 2.0)
                });
                m.polygon(&round.collect::<Vec<_>>(), normal, colour);
            }
        }
    }
}

/// The middles of a digit's strokes, from its top left. It is one high.
fn strokes(digit: u8) -> Vec<Vec<Vec2>> {
    // In degrees, clockwise from the right.
    let arc = |x: f32, y: f32, wide: f32, high: f32, from: f32, to: f32| -> Vec<Vec2> {
        let steps = 14;
        (0..=steps)
            .map(|i| (from + (to - from) * i as f32 / steps as f32).to_radians())
            .map(|a| vec2(x + a.cos() * wide, y + a.sin() * high))
            .collect()
    };
    let line = |points: &[(f32, f32)]| points.iter().map(|p| vec2(p.0, p.1)).collect::<Vec<_>>();
    match digit {
        1 => vec![line(&[(0.14, 0.26), (0.36, 0.1), (0.36, 1.0)])],
        2 => {
            let mut all = arc(0.31, 0.31, 0.2, 0.21, 190.0, 395.0);
            all.extend(line(&[(0.13, 0.9), (0.6, 0.9)]));
            vec![all]
        }
        3 => vec![
            arc(0.29, 0.3, 0.19, 0.2, 205.0, 450.0),
            arc(0.29, 0.7, 0.22, 0.2, 270.0, 515.0),
        ],
        4 => vec![line(&[
            (0.43, 1.0),
            (0.43, 0.12),
            (0.1, 0.68),
            (0.62, 0.68),
        ])],
        5 => {
            let mut all = line(&[(0.55, 0.1), (0.17, 0.1), (0.14, 0.45)]);
            all.extend(arc(0.29, 0.66, 0.22, 0.24, 235.0, 500.0));
            vec![all]
        }
        6 => vec![
            arc(0.31, 0.67, 0.2, 0.23, 0.0, 360.0),
            line(&[(0.46, 0.05), (0.2, 0.42), (0.11, 0.67)]),
        ],
        7 => vec![line(&[(0.05, 0.1), (0.51, 0.1), (0.22, 1.0)])],
        8 => vec![
            arc(0.31, 0.29, 0.17, 0.19, 0.0, 360.0),
            arc(0.31, 0.7, 0.21, 0.2, 0.0, 360.0),
        ],
        9 => vec![
            arc(0.31, 0.33, 0.2, 0.23, 0.0, 360.0),
            line(&[(0.51, 0.33), (0.42, 0.58), (0.16, 0.95)]),
        ],
        _ => vec![arc(0.31, 0.5, 0.2, 0.4, 0.0, 360.0)],
    }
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
