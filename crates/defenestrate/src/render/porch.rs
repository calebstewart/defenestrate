//! Outside the front door in the evening, and the key.
//!
//! Nothing here depends on the room or its windows, so that it cannot give them
//! away.

use super::{
    Sign,
    cozy::{CREAM, FRAME, INK},
    home::{RED, fanlight, front_door_leaf},
    mesh::{Colour, Mesh, rgb},
    text::Text,
};
use defenestrate_world::{
    porch::{self, Key, TEETH},
    room::Place,
};
use glam::{Vec2, Vec3, vec2, vec3};

const BRASS: Colour = rgb(0xf4c04e);
const WARM: Colour = rgb(0xffe3a0);
const DUSK: Vec3 = vec3(0.086, 0.071, 0.188);
const DARK: f32 = 0.52;

/// What there is to see besides the wall.
pub struct Porch {
    /// Whether anyone is still signed in.
    pub light: bool,
    /// How far the door is open, in radians.
    pub swing: f32,
    /// The key in your hand, and how many teeth it has.
    pub key: Option<(Key, usize)>,
}

pub fn porch(m: &mut Mesh, signs: &mut Vec<Sign>, porch: &Porch) {
    let door = porch::door();
    wall(m, &door);
    let leaf = {
        let hinge = door.point(vec2(1.0, 0.5));
        let mut leaf = Place {
            angle: -porch.swing,
            ..door
        };
        leaf.centre = hinge - leaf.right() * door.size.x / 2.0;
        leaf.raised(0.04)
    };
    let glass = rgb(if porch.light { 0xffdc8c } else { 0x374059 });
    front_door_leaf(m, &leaf, glass);
    // Knob and lock. Out here they are on the left.
    let brass = leaf.raised(0.006);
    m.rect(&brass, vec2(0.105, 0.5), vec2(0.175, 0.54), BRASS);
    m.rect(&brass, vec2(0.07, 0.57), vec2(0.21, 0.67), BRASS);
    let hole = [
        vec2(0.12, 0.59),
        vec2(0.16, 0.59),
        vec2(0.165, 0.65),
        vec2(0.115, 0.65),
    ];
    m.on(&leaf.raised(0.01), &hole, rgb(0x3b1a13));
    house_number(m, signs, &door);
    plant(m);
    dusk(m);

    // The rest keeps its colour.
    if porch.light {
        // Again, now that all else is dark.
        fanlight(m, &leaf.raised(0.008), glass, darker(RED));
        for (out, size) in [(0.016, vec2(0.95, 0.36)), (0.022, vec2(1.05, 0.42))] {
            m.ellipse(
                &leaf.raised(out),
                vec2(0.5, 0.17),
                size,
                Colour(0xffd27a, 0.08),
            );
        }
        let spill = |x: f32, z: f32| vec3(x, 0.014, z);
        let corners = [
            spill(-0.6, 0.1),
            spill(0.6, 0.1),
            spill(1.0, 1.6),
            spill(-1.0, 1.6),
        ];
        m.polygon(&corners, Vec3::Y, Colour(0xffd27a, 0.16));
    }
    if porch.swing > 0.0 {
        let inside = Place {
            centre: vec3(0.0, 1.0, -1.6),
            angle: 0.0,
            size: vec2(6.0, 5.0),
        };
        m.fill(&inside, WARM);
    }
    if let Some((held, teeth)) = &porch.key {
        key(m, held, 1.0, *teeth);
    }
}

/// Evening, for everything drawn so far.
fn dusk(m: &mut Mesh) {
    for vertex in &mut m.vertices {
        let [r, g, b, a] = vertex.colour;
        let c = vec3(r, g, b).lerp(DUSK, DARK);
        vertex.colour = [c.x, c.y, c.z, a];
    }
}

fn wall(m: &mut Mesh, door: &Place) {
    const WALL: Colour = rgb(0xd9b48c);
    const BOARD: Colour = rgb(0xc49b72);
    const WIDE: f32 = 8.0;
    const TOP: f32 = 7.0;
    let (w, h) = (door.size.x / 2.0, door.size.y);
    let mut part = |x: [f32; 2], y: [f32; 2], out: f32, colour| {
        let place = Place {
            centre: vec3((x[0] + x[1]) / 2.0, (y[0] + y[1]) / 2.0, out),
            angle: 0.0,
            size: vec2(x[1] - x[0], y[1] - y[0]),
        };
        m.fill(&place, colour);
    };
    for (from, to) in [(-WIDE, -w), (w, WIDE)] {
        part([from, to], [0.0, h], 0.0, WALL);
        part([from, to], [0.0, 0.16], 0.02, BOARD);
        for i in 1..5 {
            let y = i as f32 * 0.5;
            part([from, to], [y, y + 0.015], 0.004, BOARD);
        }
    }
    part([-WIDE, WIDE], [h, TOP], 0.0, WALL);
    for i in 5..14 {
        let y = i as f32 * 0.5;
        part([-WIDE, WIDE], [y, y + 0.015], 0.004, BOARD);
    }
    m.frame(door, 0.1, 0.07, CREAM);

    let at = |x: f32, z: f32| vec2(x, z);
    m.flat(at(-WIDE, 0.0), at(WIDE, 6.0), 0.0, true, rgb(0xb9a78f));
    for i in -9..10 {
        let x = i as f32 * 0.8;
        let (a, b) = (at(x - 0.01, 0.0), at(x + 0.01, 6.0));
        m.flat(a, b, 0.003, true, rgb(0x9c8b75));
    }
    m.flat(at(-0.72, 0.25), at(0.72, 1.0), 0.006, true, rgb(0x6b5a3c));
    m.flat(at(-0.64, 0.32), at(0.64, 0.93), 0.01, true, rgb(0x8a764f));
}

/// The same for everyone.
fn house_number(m: &mut Mesh, signs: &mut Vec<Sign>, door: &Place) {
    let plate = Place {
        centre: vec3(door.size.x / 2.0 + 0.5, 1.73, 0.0),
        angle: 0.0,
        size: vec2(0.3, 0.26),
    };
    m.slab(&plate, 0.03, FRAME);
    let paper = plate.raised(0.032);
    m.rect(&paper, vec2(0.07, 0.08), vec2(0.93, 0.92), CREAM);
    let mut sign = Sign::hung(Text::line("~", 120, 200), &plate.raised(0.034), 600.0);
    sign.paper = darker(CREAM);
    sign.marker = sign.paper;
    sign.ink = darker(INK);
    signs.push(sign);
}

fn darker(colour: Colour) -> Colour {
    let c = colour.rgb().lerp(DUSK, DARK) * 255.0;
    rgb((c.x as u32) << 16 | (c.y as u32) << 8 | c.z as u32)
}

fn plant(m: &mut Mesh) {
    let foot = vec3(-1.18, 0.0, 0.35);
    let half = vec3(0.17, 0.0, 0.17);
    m.block(foot - half, foot + half + Vec3::Y * 0.34, rgb(0xb4654a));
    for (i, (x, y, colour)) in [
        (-0.3, 0.9, 0x3f8a55),
        (0.3, 0.88, 0x4c9a5f),
        (-0.12, 1.08, 0x5fac6b),
        (0.12, 1.02, 0x3f8a55),
        (0.0, 1.18, 0x4c9a5f),
    ]
    .into_iter()
    .enumerate()
    {
        let base = foot + vec3(0.0, 0.32, i as f32 * 0.01);
        let middle = base + vec3(x * 0.5, 0.38, 0.0);
        let side = Vec3::X * 0.07;
        let tip = base + vec3(x, y - 0.32, 0.0);
        let leaf = [base, middle - side, tip, middle + side];
        m.polygon(&leaf, Vec3::Z, rgb(colour));
    }
}

/// How far each tooth reaches. By its place, never by what was typed.
const DEPTHS: [f32; TEETH] = [0.1, 0.06, 0.12, 0.08, 0.1, 0.05, 0.11, 0.07, 0.12, 0.06];

/// A big brass key, blank if it has no teeth.
pub fn key(m: &mut Mesh, key: &Key, scale: f32, teeth: usize) {
    let normal = key.tip.cross(key.up);
    let at = |p: Vec2, side: f32| {
        key.bow + (key.tip * p.x + key.up * p.y + normal * side * 0.016) * scale
    };
    // A flat shape with some thickness.
    let mut part = |corners: &[Vec2]| {
        for side in [-1.0, 1.0] {
            let face: Vec<_> = corners.iter().map(|p| at(*p, side)).collect();
            m.polygon(&face, normal * side, BRASS);
        }
        for (i, a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            let edge = [at(*a, -1.0), at(b, -1.0), at(b, 1.0), at(*a, 1.0)];
            m.polygon(&edge, key.up, rgb(0xc98f2a));
        }
    };
    const SIDES: usize = 24;
    let ring =
        |i: usize, r: f32| Vec2::from_angle(i as f32 / SIDES as f32 * std::f32::consts::TAU) * r;
    for i in 0..SIDES {
        part(&[
            ring(i, 0.075),
            ring(i, 0.15),
            ring(i + 1, 0.15),
            ring(i + 1, 0.075),
        ]);
    }
    part(&[
        vec2(0.13, -0.035),
        vec2(0.8, -0.035),
        vec2(0.84, 0.0),
        vec2(0.8, 0.035),
        vec2(0.13, 0.035),
    ]);
    for (i, depth) in DEPTHS.iter().enumerate().take(teeth) {
        let x = 0.24 + i as f32 * 0.054;
        let (top, foot) = (-0.03, -0.035 - depth);
        part(&[
            vec2(x, top),
            vec2(x + 0.04, top),
            vec2(x + 0.04, foot),
            vec2(x, foot),
        ]);
    }
}
