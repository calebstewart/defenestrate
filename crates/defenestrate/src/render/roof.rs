//! The roof, and the hatch to it in the home room's ceiling.

use super::{
    Sign,
    cozy::{CREAM, FRAME, HIGHLIGHT, INK, Shapes},
    light::{HOMELY, Light},
    mesh::{Colour, Mesh, rgb},
    outdoors,
    text::Text,
};
use defenestrate_world::{
    roof::{
        ABOVE, ABOVE_IT, ANTENNA, CHAIR, CHIMNEY, FAN, FLOOR, HATCH, RAIL, RIM_HIGH, Steps, TANK,
        VENTS, WALL, chair, lid, rim,
    },
    room::{Area, Quad},
};
use glam::{Quat, Vec2, Vec3, vec2, vec3};
use std::f32::consts::TAU;

const YELLOW: Colour = rgb(0xf4c04e);
const BRICK: Colour = rgb(0xc49b72);
const STEEL: Colour = rgb(0x5d6b73);
const PIPE: Colour = rgb(0xa9b3b3);
const WOOD: Colour = rgb(0xc08a55);
const RUNG: Colour = rgb(0xdba970);
/// How wide the striped edge of the hatch is.
const EDGE: f32 = 0.07;
/// Everything that lies on the ceiling is this far below it, and each layer as much again.
const LAYER: f32 = 0.006;

/// All that stays put up there. No lamp reaches any of it, so it is all part of the view.
pub fn roof(light: Light) -> Shapes {
    let mut m = Mesh::default();
    outdoors::panorama(&mut m, light, ABOVE);
    let from = m.vertices.len();
    floor(&mut m);
    wall(&mut m);
    tank(&mut m);
    chimney(&mut m);
    fan(&mut m);
    for (at, high) in VENTS.into_iter().zip([0.75, 0.6]) {
        tube(&mut m, at, 0.11, [0.0, high], PIPE);
        tube(&mut m, at, 0.2, [high, high + 0.1], rgb(0xc8d0d0));
    }
    let Area { from: a, to: b } = rim();
    m.block(vec3(a.x, 0.0, a.y), vec3(b.x, RIM_HIGH, b.y), PIPE);
    lawn_chair(&mut m);
    antenna(&mut m);
    light.darken(&mut m, from);
    bulbs(&mut m, light);
    Shapes {
        view: m,
        ..Shapes::default()
    }
}

/// Tar paper, in strips.
fn floor(m: &mut Mesh) {
    const STRIPS: [u32; 3] = [0x8d8a86, 0x85827f, 0x93908b];
    for i in 0..10 {
        let x = FLOOR.from.x + i as f32;
        let (a, b) = (vec2(x, FLOOR.from.y), vec2(x + 1.0, FLOOR.to.y));
        m.flat(a, b, 0.0, true, rgb(STRIPS[i * 7 % 3]));
    }
}

/// The corners of the railing, in order.
fn corners() -> [Vec2; 4] {
    let (a, b) = (FLOOR.from - 0.12, FLOOR.to + 0.12);
    [vec2(b.x, a.y), b, vec2(a.x, b.y), a]
}

fn wall(m: &mut Mesh) {
    const THICK: f32 = 0.25;
    let (a, b) = (FLOOR.from, FLOOR.to);
    let mut side = |from: Vec2, to: Vec2| {
        m.block(vec3(from.x, 0.0, from.y), vec3(to.x, WALL, to.y), BRICK);
    };
    side(vec2(b.x, a.y), vec2(b.x + THICK, b.y));
    side(vec2(a.x - THICK, a.y), vec2(a.x, b.y));
    side(a - THICK, vec2(b.x + THICK, a.y));
    side(vec2(a.x - THICK, b.y), b + THICK);

    let corners = corners();
    for (i, from) in corners.into_iter().enumerate() {
        railing(m, from, corners[(i + 1) % 4], 0.0, 7);
    }
}

/// Between two points on the wall around a roof `up` there, with this many posts.
pub fn railing(m: &mut Mesh, from: Vec2, to: Vec2, up: f32, posts: usize) {
    let at = |p: Vec2, y: f32| vec3(p.x, up + y, p.y);
    for i in 0..posts {
        let p = from.lerp(to, i as f32 / posts as f32);
        m.bar(at(p, WALL), at(p, RAIL), 0.045, STEEL);
    }
    for y in [(WALL + RAIL) / 2.0 - 0.03, RAIL] {
        m.bar(at(from, y), at(to, y), 0.05, STEEL);
    }
}

/// A string of them hangs on the railing, and is lit by night.
fn bulbs(m: &mut Mesh, light: Light) {
    const EACH: usize = 14;
    let corners = corners();
    let middle = Vec3::ZERO;
    for (i, from) in corners.into_iter().enumerate() {
        let to = corners[(i + 1) % 4];
        for j in 0..EACH {
            let hangs = if j % 2 == 0 { 0.07 } else { 0.1 };
            let p = from.lerp(to, (j as f32 + 0.5) / EACH as f32);
            let at = vec3(p.x, RAIL - hangs, p.y);
            let inwards = (middle - at).with_y(0.0).normalize() * 0.04;
            let colour = light.sky(0xd9d2c0, 0xffe9ae);
            let half = Vec3::splat(0.022);
            m.block(at + inwards - half, at + inwards + half, colour);
        }
    }
}

/// Upright and round, between two heights.
fn tube(m: &mut Mesh, at: Vec2, radius: f32, [low, high]: [f32; 2], colour: Colour) {
    cone(m, at, [radius; 2], [low, high], colour);
}

/// The same, with another radius at the top.
fn cone(m: &mut Mesh, at: Vec2, radii: [f32; 2], [low, high]: [f32; 2], colour: Colour) {
    const SIDES: usize = 14;
    let point = |i: usize, radius: f32, y: f32| {
        let out = Vec2::from_angle(i as f32 / SIDES as f32 * TAU) * radius;
        vec3(at.x + out.x, y, at.y + out.y)
    };
    for i in 0..SIDES {
        let normal = Vec2::from_angle((i as f32 + 0.5) / SIDES as f32 * TAU);
        let normal = vec3(normal.x, (radii[0] - radii[1]) / (high - low), normal.y);
        let corners = [
            point(i, radii[0], low),
            point(i + 1, radii[0], low),
            point(i + 1, radii[1], high),
            point(i, radii[1], high),
        ];
        m.polygon(&corners, normal.normalize(), colour);
    }
    let top: Vec<Vec3> = (0..SIDES).map(|i| point(i, radii[1], high)).collect();
    m.polygon(&top, Vec3::Y, colour);
}

fn tank(m: &mut Mesh) {
    for (x, z) in [(-0.8, -0.8), (-0.8, 0.8), (0.8, -0.8), (0.8, 0.8)] {
        let at = TANK + vec2(x, z);
        m.bar(
            vec3(at.x, 0.0, at.y),
            vec3(at.x, 1.5, at.y),
            0.1,
            rgb(0x6f5440),
        );
    }
    // Its underside.
    let under = TANK - 1.0;
    m.flat(under, TANK + 1.0, 1.49, false, rgb(0x6f5440));
    tube(m, TANK, 1.15, [1.5, 3.5], rgb(0xa0683e));
    for y in [1.7, 2.5, 3.3] {
        tube(m, TANK, 1.165, [y, y + 0.05], rgb(0x6f5440));
    }
    cone(m, TANK, [1.3, 0.05], [3.5, 4.3], rgb(0x6f5440));
}

fn chimney(m: &mut Mesh) {
    let mut block = |half: f32, low: f32, high: f32, colour| {
        let (a, b) = (CHIMNEY - half, CHIMNEY + half);
        m.block(vec3(a.x, low, a.y), vec3(b.x, high, b.y), colour);
    };
    block(0.5, 0.0, 1.9, rgb(0xb5573f));
    block(0.6, 1.9, 2.05, rgb(0xe3d3ae));
    tube(m, CHIMNEY, 0.2, [2.05, 2.5], rgb(0xc4523a));
}

fn fan(m: &mut Mesh) {
    let half = vec2(0.6, 0.55);
    let (a, b) = (FAN - half, FAN + half);
    m.block(vec3(a.x, 0.0, a.y), vec3(b.x, 0.85, b.y), rgb(0xcfd4d2));
    let middle = vec3(FAN.x, 0.86, FAN.y);
    m.floor_ellipse(middle, Vec2::splat(0.4), rgb(0x566270));
    for i in 0..4 {
        let out = Vec2::from_angle(0.3 + i as f32 * TAU / 4.0);
        let side = out.perp() * 0.09;
        let at = |p: Vec2| middle + vec3(p.x, 0.005, p.y);
        let blade = [at(out * 0.06), at(out * 0.35 - side), at(out * 0.35 + side)];
        m.polygon(&blade, Vec3::Y, rgb(0x8f9aa0));
    }
}

/// Webbing on a frame of pipes, facing the front.
fn lawn_chair(m: &mut Mesh) {
    const PIPES: Colour = rgb(0xcfd4d2);
    let at = |x: f32, y: f32, z: f32| vec3(CHAIR.x + x, y, CHAIR.y + z);
    for side in [-0.3, 0.3] {
        m.bar(at(-0.3, 0.0, side), at(0.35, 0.45, side), 0.035, PIPES);
        m.bar(at(0.3, 0.0, side), at(-0.3, 0.42, side), 0.035, PIPES);
        m.bar(at(0.3, 0.42, side), at(0.3, 0.64, side), 0.03, PIPES);
        m.bar(at(-0.28, 0.4, side), at(-0.55, 1.13, side), 0.035, PIPES);
        let arm = side * 1.1;
        m.bar(at(-0.38, 0.64, arm), at(0.32, 0.65, arm), 0.055, FRAME);
    }
    for i in 0..5 {
        let (from, to) = (-0.29 + i as f32 * 0.116, -0.29 + (i + 1) as f32 * 0.116);
        let colour = if i % 2 == 0 { rgb(0x4f8576) } else { CREAM };
        let (foot, head) = ((-0.28, 0.41), (-0.54, 1.12));
        for (a, b, normal) in [
            (foot, (0.35, 0.46), Vec3::Y),
            (foot, head, vec3(0.94, 0.34, 0.0)),
        ] {
            let band = [
                at(a.0, a.1, from),
                at(b.0, b.1, from),
                at(b.0, b.1, to),
                at(a.0, a.1, to),
            ];
            m.polygon(&band, normal, colour);
        }
    }
}

/// On its mast, pointing out at the front.
fn antenna(m: &mut Mesh) {
    const ROD: Colour = rgb(0xdfe5e4);
    const MAST: Colour = rgb(0x8f9aa0);
    let pivot = vec3(ANTENNA.x, 1.45, ANTENNA.y);
    for i in 0..3 {
        let out = Vec2::from_angle(i as f32 * TAU / 3.0) * 0.45;
        let foot = pivot.with_y(0.0) + vec3(out.x, 0.0, out.y);
        m.bar(foot, pivot.with_y(0.55), 0.045, MAST);
    }
    m.bar(pivot.with_y(0.0), pivot, 0.07, MAST);
    let way = vec3(12f32.to_radians().cos(), 12f32.to_radians().sin(), 0.0);
    m.bar(pivot - way * 0.42, pivot + way * 1.58, 0.042, MAST);
    for (along, half) in [
        (1.5, 0.2),
        (1.15, 0.24),
        (0.8, 0.28),
        (0.45, 0.32),
        (0.1, 0.37),
        (-0.28, 0.42),
    ] {
        let (middle, side) = (pivot + way * along, Vec3::Z * half);
        // The one the cable goes to.
        let colour = if along == 0.1 { HIGHLIGHT } else { ROD };
        m.bar(middle - side, middle + side, 0.026, colour);
    }
}

/// The edge of the hatch at home.
pub fn hatch_edge(m: &mut Mesh) {
    const STRIPES: usize = 9;
    let on = lid();
    let at =
        |x: f32, y: f32| on.centre + on.across * (x - 0.5) + on.down * (y - 0.5) - Vec3::Y * LAYER;
    let wide = EDGE / HATCH;
    for i in 0..STRIPES {
        let share = |i: usize| -wide + i as f32 / STRIPES as f32 * (1.0 + 2.0 * wide);
        let (from, to) = (share(i), share(i + 1));
        let colour = if i % 2 == 0 { YELLOW } else { INK };
        for (a, b) in [(-wide, 0.0), (1.0, 1.0 + wide)] {
            let along = [at(from, a), at(to, a), at(to, b), at(from, b)];
            let aside = [at(a, from), at(b, from), at(b, to), at(a, to)];
            m.polygon(&along, Vec3::NEG_Y, colour);
            m.polygon(&aside, Vec3::NEG_Y, colour);
        }
    }
}

/// The lid at home, which swings down as it opens, from 0 to 1, and the sky behind it.
pub fn hatch_below(
    m: &mut Mesh,
    shining: &mut Mesh,
    signs: &mut Vec<Sign>,
    open: f32,
    light: Light,
) {
    let shut = lid();
    let on = swung(&shut, open);
    if open > 0.0 {
        let flat = |quad: &Quad, from: f32, to: f32, off: f32| {
            let at = |x: f32, y: f32| {
                quad.centre + quad.across * (x - 0.5) + quad.down * (y - 0.5) - Vec3::Y * off
            };
            [at(0.0, from), at(1.0, from), at(1.0, to), at(0.0, to)]
        };
        let sky = light.sky(0x9ed2ea, 0x1a2046);
        shining.polygon(&flat(&shut, 0.0, 1.0, LAYER), Vec3::NEG_Y, sky);
        // As thick as the roof is.
        let side = BRICK.lit(0.8);
        m.polygon(&flat(&shut, 0.78, 1.0, 2.0 * LAYER), Vec3::NEG_Y, side);
    }
    let normal = on.down.cross(on.across).normalize();
    let board = |off: f32| {
        let (a, d) = (on.across / 2.0, on.down / 2.0);
        let c = on.centre + normal * off;
        [c - a - d, c + a - d, c + a + d, c - a + d]
    };
    m.polygon(&board(LAYER), normal, CREAM);
    m.polygon(&board(0.0), -normal, CREAM.lit(0.9));
    const DENSITY: f32 = 600.0;
    // As light as the shader makes the board.
    let facing = normal.dot(vec3(-0.35, 0.8, 0.5).normalize());
    signs.push(Sign {
        text: Text {
            lines: vec![("ROOF".into(), 122), ("ACCESS".into(), 88)],
            max_width: (HATCH * DENSITY) as u16,
            ..Text::default()
        },
        centre: on.centre + normal * 2.0 * LAYER,
        before: 0.5,
        right: on.across.normalize() / DENSITY,
        down: on.down.normalize() / DENSITY,
        paper: CREAM.lit(0.96 + 0.07 * facing),
        ink: INK,
        marker: CREAM,
    });
}

/// The lid, having swung down from its far edge.
fn swung(shut: &Quad, open: f32) -> Quad {
    let hinge = shut.centre + shut.down / 2.0;
    let turn = Quat::from_axis_angle(Vec3::X, open * 1.5);
    Quad {
        centre: hinge + turn * (shut.centre - hinge),
        across: shut.across,
        down: turn * shut.down,
    }
}

/// The ladder below it.
pub fn steps(m: &mut Mesh, steps: &Steps) {
    let half = Vec3::X * steps.width / 2.0;
    let long = steps.top.distance(steps.foot);
    for side in [-half, half] {
        m.bar(steps.foot + side, steps.top + side, 0.05, WOOD);
    }
    let up = (steps.top - steps.foot).normalize_or(Vec3::Y);
    let mut along = long - 0.3;
    while along > 0.1 {
        let at = steps.foot + up * along;
        m.bar(at - half, at + half, 0.045, RUNG);
        along -= 0.33;
    }
}

/// The lid up there, `open` from 0 to 1, and what you see below it. No lamp falls on it,
/// but there is light in the room below.
pub fn hatch_above(m: &mut Mesh, open: f32, light: Light) {
    let half = HATCH / 2.0;
    let (a, b) = (ABOVE_IT - half, ABOVE_IT + half);
    if open > 0.0 {
        let room = rgb(0x5b4330).towards(HOMELY, light.night * 0.8);
        m.flat(a, b, RIM_HIGH + 0.004, true, room);
    }
    let from = m.vertices.len();
    // It leans back a little when it is open.
    let way = Vec2::from_angle(open * 1.85);
    let hinge = vec3(a.x, RIM_HIGH + 0.008, ABOVE_IT.y);
    let at = |along: f32, off: f32, z: f32| {
        hinge + vec3(way.x * along - way.y * off, way.y * along + way.x * off, z)
    };
    let normal = vec3(-way.y, way.x, 0.0);
    for (off, normal, inset, colour) in [
        (0.03, normal, 0.0, rgb(0xe9b93f)),
        (0.0, -normal, 0.0, rgb(0xe9b93f)),
        (-0.004, -normal, 0.08, CREAM),
    ] {
        let (low, high, half) = (inset, HATCH - inset, half - inset);
        let corners = [
            at(low, off, -half),
            at(high, off, -half),
            at(high, off, half),
            at(low, off, half),
        ];
        m.polygon(&corners, normal, colour);
    }
    light.darken(m, from);
}

/// A line around something that lies flat, `wide` beside it.
fn line(m: &mut Mesh, around: &Area, y: f32) {
    const WIDE: f32 = 0.035;
    let (a, b) = (around.from - WIDE, around.to + WIDE);
    let mut edge = |from: Vec2, to: Vec2| {
        m.block(
            vec3(from.x, y, from.y),
            vec3(to.x, y + 0.03, to.y),
            HIGHLIGHT,
        );
    };
    edge(a, vec2(a.x + WIDE, b.y));
    edge(vec2(b.x - WIDE, a.y), b);
    edge(a, vec2(b.x, a.y + WIDE));
    edge(vec2(a.x, b.y - WIDE), b);
}

/// Around the hatch: a click would take you through it.
pub fn hatch_outline(m: &mut Mesh, up_there: bool) {
    if up_there {
        line(m, &rim(), RIM_HIGH);
        return;
    }
    let shut = lid();
    let middle = vec2(shut.centre.x, shut.centre.z);
    let half = Vec2::splat(HATCH / 2.0 + EDGE);
    let around = Area {
        from: middle - half,
        to: middle + half,
    };
    line(m, &around, shut.centre.y - 0.04);
}

pub fn chair_outline(m: &mut Mesh) {
    line(m, &chair().0, 0.01);
}

#[cfg(test)]
mod tests {
    use super::*;
    use defenestrate_world::roof::steps as at;

    #[test]
    fn the_lid_hangs_clear_of_the_ladder() {
        for i in 0..=10 {
            let open = i as f32 / 10.0;
            let on = swung(&lid(), open);
            let low = on.centre - on.down / 2.0;
            assert!(low.y <= lid().centre.y + 1e-4, "it is above the ceiling");
        }
        let hung = swung(&lid(), 1.0);
        let ladder = at(1.0);
        let free = hung.centre - hung.down / 2.0;
        // At the height of its lowest edge.
        let t = (ladder.top.y - free.y) / (ladder.top.y - ladder.foot.y);
        let beside = ladder.top.lerp(ladder.foot, t);
        assert!(free.z < beside.z - 0.05, "{free} and {beside}");
    }

    #[test]
    fn nothing_of_the_roof_waits_for_a_lamp() {
        for night in [0.0, 1.0] {
            let shapes = roof(Light {
                night,
                ..Light::DAY
            });
            assert!(shapes.inside.vertices.is_empty() && shapes.shining.vertices.is_empty());
            assert!(!shapes.view.vertices.is_empty());
        }
    }
}
