//! The thermos, and the mug of coffee with its steam.

use super::mesh::{Colour, Mesh, rgb};
use defenestrate_world::{
    coffee::{MOUTH, MUG, THERMOS},
    lens::Pose,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::TAU;

const ENAMEL: Colour = rgb(0xfbf0dc);
const BAND: Colour = rgb(0xc4523a);
const RIM: Colour = rgb(0x4a5f78);
const INSIDE: Colour = rgb(0xcdbd9f);
const HANDLE: Colour = rgb(0xe6d6b6);
const COFFEE: Colour = rgb(0x4b2a19);
const SHINE: Colour = rgb(0x6b3f27);
const STEAM: Colour = Colour(0xffffff, 0.5);

const GREEN: Colour = rgb(0x4b6a50);
const STRIPE: Colour = rgb(0xe0b98a);
const STEEL: Colour = rgb(0xb9bdbd);
const SHOULDER: Colour = rgb(0x9aa0a0);
const CAP: Colour = rgb(0xc6caca);
const MOUTHED: Colour = rgb(0x2b2320);

const SIDES: usize = 14;
/// How thick the mug is, and how wide its handle.
const THICK: f32 = 0.0035;
const BROAD: f32 = 0.009;
/// The lowest and the highest that the coffee stands, from the middle of the mug. Any
/// lower you would not see it over the rim.
const COLD: f32 = 0.008;
const FULL: f32 = 0.028;

/// Takes the corners of a shape, which way it faces and its colour, all in terms of the
/// thing's own.
type Draw<'a> = &'a mut dyn FnMut(&[Vec3], Vec3, Colour);

fn circle(y: f32, radius: f32) -> [Vec3; SIDES] {
    std::array::from_fn(|i| {
        let way = Vec2::from_angle((i as f32 + 0.5) / SIDES as f32 * TAU) * radius;
        vec3(way.x, y, way.y)
    })
}

/// A round wall from one height and radius to another. `out` is 1 if you look at it from
/// outside, and else -1.
fn wall(draw: Draw, from: [f32; 2], to: [f32; 2], out: f32, colour: Colour) {
    let [low, high] = [from, to].map(|[y, radius]| circle(y, radius));
    for i in 0..SIDES {
        let next = (i + 1) % SIDES;
        let faces = (low[i] + low[next]).with_y(0.0).normalize_or_zero() * out;
        draw(&[low[i], low[next], high[next], high[i]], faces, colour);
    }
}

/// The mug around its own middle, with this much coffee in it.
pub fn mug(draw: Draw, full: Option<f32>) {
    let (wide, narrow, high) = MUG;
    let half = high / 2.0;
    // The outside at some share of the way up.
    let at = |share: f32| [high * share - half, narrow + (wide - narrow) * share];
    wall(draw, at(0.0), at(0.14), 1.0, ENAMEL);
    wall(draw, at(0.14), at(0.3), 1.0, BAND);
    wall(draw, at(0.3), at(1.0), 1.0, ENAMEL);
    draw(&circle(-half, narrow), Vec3::NEG_Y, ENAMEL);
    let inner = |share: f32| {
        let [y, radius] = at(share);
        [y, radius - THICK]
    };
    wall(draw, inner(0.06), inner(1.0), -1.0, INSIDE);
    draw(&circle(inner(0.06)[0], inner(0.06)[1]), Vec3::Y, INSIDE);
    let (a, b) = (circle(half, wide), circle(half, wide - THICK));
    for i in 0..SIDES {
        let next = (i + 1) % SIDES;
        draw(&[a[i], a[next], b[next], b[i]], Vec3::Y, RIM);
    }

    // The handle, on the right.
    let bend = [
        vec2(wide - 0.003, 0.02),
        vec2(wide + 0.017, 0.016),
        vec2(wide + 0.022, 0.0),
        vec2(wide + 0.014, -0.016),
        vec2(narrow + 0.001, -0.021),
    ];
    for ends in bend.windows(2) {
        let (a, b) = (ends[0], ends[1]);
        let out = (b - a).perp().normalize_or_zero();
        let deep = Vec3::Z * BROAD / 2.0;
        let edge = out * BROAD / 3.0;
        let at = |p: Vec2, z: Vec3| p.extend(0.0) + z;
        for side in [-1.0, 1.0] {
            let (a, b) = (a + edge * side, b + edge * side);
            let corners = [at(a, -deep), at(b, -deep), at(b, deep), at(a, deep)];
            draw(&corners, (out * side).extend(0.0), HANDLE);
            let z = deep * side;
            let (c, d) = (a - edge * side * 2.0, b - edge * side * 2.0);
            let corners = [at(a, z), at(b, z), at(d, z), at(c, z)];
            draw(&corners, Vec3::Z * side, HANDLE);
        }
    }

    if let Some(full) = full {
        let y = COLD + (FULL - COLD) * full;
        let radius = inner((y + half) / high)[1];
        draw(&circle(y, radius), Vec3::Y, COFFEE);
        let shine = circle(y + 0.0004, 1.0).map(|at| {
            let small = vec2(at.x * radius * 0.42, at.z * radius * 0.26);
            vec3(small.x - radius * 0.2, at.y, small.y + radius * 0.25)
        });
        draw(&shine, Vec3::Y, SHINE);
    }
}

/// The thermos around its own middle. Open, its cap is off.
fn thermos(draw: Draw, open: bool) {
    let (foot, radius) = (-THERMOS.x / 2.0, THERMOS.y / 2.0);
    draw(&circle(foot, radius), Vec3::NEG_Y, SHOULDER);
    for (from, to, colour) in [
        ([foot, radius], [foot + 0.022, radius], STEEL),
        ([foot + 0.022, radius], [-0.046, radius], GREEN),
        ([-0.046, radius], [-0.032, radius], STRIPE),
        ([-0.032, radius], [0.066, radius], GREEN),
        ([0.066, radius], [0.078, radius], STEEL),
        ([0.078, radius], [0.099, 0.03], SHOULDER),
    ] {
        wall(draw, from, to, 1.0, colour);
    }
    if open {
        wall(draw, [0.099, 0.024], [MOUTH, 0.024], 1.0, CAP);
        draw(&circle(0.099, 0.03), Vec3::Y, SHOULDER);
        draw(&circle(MOUTH, 0.024), Vec3::Y, CAP);
        draw(&circle(MOUTH + 0.0005, 0.019), Vec3::Y, MOUTHED);
    } else {
        let top = THERMOS.x / 2.0;
        wall(draw, [0.099, 0.036], [top, 0.034], 1.0, CAP);
        draw(&circle(0.099, 0.036), Vec3::NEG_Y, CAP);
        draw(&circle(top, 0.034), Vec3::Y, CAP.lit(1.05));
    }
}

/// So near, the room's light is too even to tell its sides apart, so they are shaded
/// here.
fn held<'a>(m: &'a mut Mesh, pose: &'a Pose) -> impl FnMut(&[Vec3], Vec3, Colour) + 'a {
    |corners, faces, colour| {
        let light = 0.86 + 0.2 * faces.dot(vec3(-0.55, 0.6, -0.58));
        let corners: Vec<_> = corners.iter().map(|at| pose.point(*at)).collect();
        m.polygon(&corners, Vec3::Y, colour.lit(light));
    }
}

pub fn held_mug(m: &mut Mesh, pose: &Pose, full: f32) {
    mug(&mut held(m, pose), Some(full));
}

pub fn held_thermos(m: &mut Mesh, pose: &Pose, open: bool) {
    thermos(&mut held(m, pose), open);
}

/// Coffee on its way from the thermos into the mug.
pub fn stream(m: &mut Mesh, thermos: &Pose, mug: &Pose, full: f32) {
    let from = thermos.point(Vec3::Y * (MOUTH - 0.004));
    let to = mug.point(Vec3::Y * (COLD + (FULL - COLD) * full));
    // As far away as the mug, or it would run down behind that.
    let wide = mug.right * 0.005;
    let corners = [from - wide, from + wide, to + wide * 0.7, to - wide * 0.7];
    m.polygon(&corners, Vec3::Y, COFFEE);
    m.polygon(
        &[
            from - wide,
            from - wide * 0.3,
            to - wide * 0.2,
            to - wide * 0.7,
        ],
        Vec3::Y,
        SHINE,
    );
}

/// So many wisps, this tall from 0 to 1. They curl as `time` goes on.
pub fn steam(m: &mut Mesh, mug: &Pose, wisps: usize, tall: f32, time: f32) {
    const STEPS: usize = 10;
    /// How high each gets, and where they rise from.
    const HIGH: [f32; 3] = [0.1, 0.113, 0.088];
    let from: &[f32] = match wisps {
        0 => return,
        1 => &[0.0],
        2 => &[-0.013, 0.013],
        _ => &[-0.021, 0.0, 0.021],
    };
    for (i, x) in from.iter().enumerate() {
        let sides: Vec<[Vec3; 2]> = (0..=STEPS)
            .map(|step| {
                let t = step as f32 / STEPS as f32;
                let curl = (t * 6.5 + i as f32 * 1.7 - time * 1.3).sin();
                let middle = x + curl * (0.002 + 0.008 * t);
                let wide = 0.0055 * (TAU / 2.0 * (0.12 + 0.88 * t)).sin();
                let y = MUG.2 / 2.0 - 0.005 + HIGH[i] * t * tall;
                // Straight up in the picture, however the mug leans.
                [-wide, wide].map(|side| mug.point(vec3(middle + side, y, 0.0)))
            })
            .collect();
        for pair in sides.windows(2) {
            let ([a, b], [c, d]) = (pair[0], pair[1]);
            m.polygon(&[a, b, d, c], Vec3::Y, STEAM);
        }
    }
}
