//! The antenna on the roof, the box on its mast, the balloons and the line to one, and
//! the tag for a password.

use super::{
    Contents, Sign,
    cozy::{CREAM, HIGHLIGHT, INK},
    light::Light,
    mesh::{Colour, Mesh, rgb},
    text::Text,
};
use crate::tuner::Radio;
use defenestrate_world::sky::{Antenna, BOX, Balloon, Kind, PIVOT, level, way};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// How far away the balloons are. Nothing but hills is behind them.
const AWAY: f32 = 150.0;
/// Yours are so many degrees in radius, by how well you hear them, and strangers' so many.
const YOURS: [f32; 4] = [1.5, 1.9, 2.35, 2.8];
const THEIRS: [f32; 4] = [0.85, 1.05, 1.3, 1.6];
const PAINT: [[u32; 2]; 5] = [
    [0xc4523a, 0xfbf0dc],
    [0x4f8576, 0xf4c04e],
    [0x3d6be0, 0xfbf0dc],
    [0xefb52c, 0xc4523a],
    [0x8a4f9e, 0xfbf0dc],
];
const STRANGE: [u32; 2] = [0x93a8b8, 0xa8bac7];
const BRASS: Colour = rgb(0xf4c04e);
const RED: Colour = rgb(0xd2362c);
const GREEN: Colour = rgb(0x5fd684);
/// How high the letters of a name are, in degrees.
const LETTERS: f32 = 1.3;
/// How many of what you typed fit on the tag.
const FITS: usize = 21;
/// The same to be read, in up to two rows. Each letter brings some paper, so they are
/// farther apart.
const ROW: usize = 16;

/// From where, and in what light.
pub struct View {
    pub eye: Vec3,
    pub light: Light,
    /// Seconds that they have bobbed for.
    pub time: f32,
    /// Show no names.
    pub blank: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct State {
    pub aimed: bool,
    pub on: bool,
    /// It wants you to sign in.
    pub page: bool,
}

/// A plane that faces you, with something of this size in its middle.
struct Flat {
    middle: Vec3,
    right: Vec3,
    up: Vec3,
    /// Towards you.
    near: Vec3,
    size: f32,
}

impl Flat {
    /// So many of its sizes to the right and up, and in front of it.
    fn at(&self, x: f32, y: f32, off: f32) -> Vec3 {
        self.middle + (self.right * x + self.up * y + self.near * off) * self.size
    }

    fn shape(&self, m: &mut Mesh, points: &[Vec2], off: f32, colour: Colour) {
        let corners: Vec<_> = points.iter().map(|p| self.at(p.x, p.y, off)).collect();
        m.polygon(&corners, self.near, colour);
    }

    fn rect(&self, m: &mut Mesh, a: Vec2, b: Vec2, off: f32, colour: Colour) {
        self.shape(m, &[a, vec2(b.x, a.y), b, vec2(a.x, b.y)], off, colour);
    }
}

/// Towards a direction, as you see it.
fn flat(view: &View, az: f32, el: f32, size: f32) -> Flat {
    let middle = PIVOT + way(az, el) * AWAY;
    let near = (view.eye - middle).normalize();
    let right = Vec3::Y.cross(near).normalize();
    Flat {
        middle,
        right,
        up: near.cross(right),
        near,
        size,
    }
}

fn radius(balloon: &Balloon) -> f32 {
    let sizes = if balloon.known { YOURS } else { THEIRS };
    let degrees = sizes[usize::from(level(balloon.strength)) - 1];
    degrees.to_radians() * AWAY
}

/// Where it is now, as it bobs up and down.
fn hangs(view: &View, balloon: &Balloon) -> Flat {
    let size = radius(balloon) * balloon.shown.max(0.01);
    let mut flat = flat(view, balloon.az, balloon.el, size);
    flat.middle += Vec3::Y * (view.time / 0.9 + balloon.az).sin() * 0.45 * view.time.min(1.0);
    flat
}

pub fn balloon(contents: &mut Contents, view: &View, balloon: &Balloon, state: State) {
    let on = hangs(view, balloon);
    let m = &mut contents.shining;
    let from = m.vertices.len();
    envelope(m, &on, balloon);
    if state.on {
        on.rect(m, vec2(-0.03, 0.95), vec2(0.03, 1.5), 0.0, INK);
        let flag = [vec2(0.0, 1.06), vec2(0.75, 1.25), vec2(0.0, 1.45)];
        on.shape(m, &flag, 0.02, rgb(0x35a35a));
    }
    if state.page {
        turnstile(m, &on);
    } else if !balloon.known {
        match balloon.net.kind {
            Kind::Open => {}
            Kind::Password => padlock(m, &on),
            Kind::Account => card(m, &on),
        }
    }
    // By night the burner lights yours up, and strangers' only a little.
    let glow = view.light.night * if balloon.known { 0.85 } else { 0.3 };
    for vertex in &mut m.vertices[from..] {
        let [r, g, b, a] = vertex.colour;
        let day = vec3(r, g, b);
        let lit = day.lerp(vec3(1.0, 0.78, 0.43), 0.2);
        let c = view.light.outdoors(day).lerp(lit, glow);
        vertex.colour = [c.x, c.y, c.z, a];
    }
    if state.aimed {
        const DASHES: usize = 14;
        let edge = |i: f32, r: f32| {
            let out = Vec2::from_angle(i / DASHES as f32 * TAU) * r;
            vec2(out.x, out.y - 0.35)
        };
        let thick = 1.7 + (0.16_f32.to_radians() * AWAY / on.size).max(0.09);
        for i in 0..DASHES {
            let (a, b) = (i as f32, i as f32 + 0.62);
            let dash = [edge(a, 1.7), edge(b, 1.7), edge(b, thick), edge(a, thick)];
            on.shape(m, &dash, 0.05, HIGHLIGHT);
        }
    }
    if (balloon.known || state.aimed) && !view.blank && balloon.shown >= 1.0 {
        label(contents, view, &on, balloon, state);
    }
}

/// Six stripes of it face you.
fn envelope(m: &mut Mesh, on: &Flat, balloon: &Balloon) {
    const STRIPES: usize = 6;
    const ROUND: usize = 8;
    let [a, b] = if balloon.known {
        PAINT[balloon.net.look(PAINT.len())]
    } else {
        STRANGE
    };
    let mut edge: Vec<Vec2> = (0..=ROUND)
        .map(|i| Vec2::from_angle(FRAC_PI_2 - i as f32 / ROUND as f32 * 0.62 * PI))
        .collect();
    edge.push(vec2(0.26, -1.28));
    let side = |i: usize| -(i as f32 / STRIPES as f32 * PI).cos();
    for i in 0..STRIPES {
        let (left, right) = (side(i), side(i + 1));
        let colour = rgb(if i % 2 == 0 { a } else { b });
        for pair in edge.windows(2) {
            let (top, foot) = (pair[0], pair[1]);
            let band = [
                vec2(top.x * left, top.y),
                vec2(top.x * right, top.y),
                vec2(foot.x * right, foot.y),
                vec2(foot.x * left, foot.y),
            ];
            on.shape(m, &band, 0.0, colour);
        }
    }
    let rope = rgb(0x6f5440);
    for side in [-1.0, 1.0] {
        let (top, foot) = (0.24 * side, 0.17 * side);
        let rope_at = [
            vec2(top - 0.02, -1.28),
            vec2(top + 0.02, -1.28),
            vec2(foot + 0.02, -1.55),
            vec2(foot - 0.02, -1.55),
        ];
        on.shape(m, &rope_at, 0.0, rope);
    }
    on.rect(m, vec2(-0.2, -1.82), vec2(0.2, -1.55), 0.01, rgb(0x8a5636));
}

/// Below the basket. Small ones get larger than they should be, or you would not see them.
fn hung(on: &Flat) -> Flat {
    let size = (on.size * 0.28).max(0.33_f32.to_radians() * AWAY);
    Flat {
        middle: on.at(0.0, -1.95, 0.02),
        size,
        ..*on
    }
}

fn padlock(m: &mut Mesh, on: &Flat) {
    let on = hung(on);
    for i in 0..6 {
        let at = |i: usize, r: f32| Vec2::from_angle(i as f32 / 6.0 * PI) * r;
        let bow = [at(i, 0.32), at(i, 0.53), at(i + 1, 0.53), at(i + 1, 0.32)];
        on.shape(m, &bow, 0.0, rgb(0x8a6a1d));
    }
    on.rect(m, vec2(-0.62, -1.0), vec2(0.62, 0.0), 0.01, BRASS);
    on.rect(m, vec2(-0.1, -0.7), vec2(0.1, -0.3), 0.02, INK);
}

fn card(m: &mut Mesh, on: &Flat) {
    let on = hung(on);
    on.rect(m, vec2(-0.9, -1.15), vec2(0.9, 0.0), 0.0, CREAM);
    on.rect(
        m,
        vec2(-0.7, -0.92),
        vec2(-0.15, -0.22),
        0.01,
        rgb(0x3f7fb5),
    );
    on.rect(m, vec2(0.0, -0.44), vec2(0.7, -0.3), 0.01, INK);
    on.rect(m, vec2(0.0, -0.74), vec2(0.5, -0.6), 0.01, INK);
}

fn turnstile(m: &mut Mesh, on: &Flat) {
    let on = hung(on);
    on.rect(m, vec2(-0.16, -1.6), vec2(0.16, 0.1), 0.0, rgb(0x566270));
    for turn in [0.5, 2.6, 4.7_f32] {
        let way = Vec2::from_angle(turn);
        let (from, to) = (vec2(0.0, -0.45), vec2(0.0, -0.45) + way);
        let aside = way.perp() * 0.12;
        let arm = [from - aside, to - aside, to + aside, from + aside];
        on.shape(m, &arm, 0.01, rgb(0xcfd4d2));
    }
}

/// Its name, and how well you hear it if you point at it.
fn label(contents: &mut Contents, view: &View, on: &Flat, balloon: &Balloon, state: State) {
    const PIXELS: u16 = 40;
    let high = LETTERS.to_radians() * AWAY;
    let to_pixels = high / (f32::from(PIXELS) * 1.25);
    let below = if state.aimed { 2.25 } else { 1.95 };
    let middle = on.at(0.0, -below, 0.0) - on.up * high / 2.0 + on.near * 3.0;
    let light = |colour: Colour| {
        let c = view.light.outdoors(colour.rgb());
        // They are lit a little too, to be read.
        let c = c.lerp(colour.rgb(), 0.85 * view.light.night) * 255.0;
        rgb((c.x as u32) << 16 | (c.y as u32) << 8 | c.z as u32)
    };
    contents.signs.push(Sign {
        text: Text::line(balloon.net.name(), PIXELS, 640),
        centre: middle,
        before: 0.5,
        right: on.right * to_pixels,
        down: -on.up * to_pixels,
        paper: light(CREAM),
        ink: light(INK),
        marker: light(CREAM),
    });
    if state.aimed {
        let plate = Flat {
            middle: middle - on.up * high * 0.95,
            size: high,
            ..*on
        };
        let m = &mut contents.shining;
        plate.rect(m, vec2(-0.72, -0.45), vec2(0.72, 0.45), 0.0, light(CREAM));
        for i in 0..4 {
            let heard = i < level(balloon.strength);
            let (x, top) = (-0.52 + f32::from(i) * 0.28, -0.08 + f32::from(i) * 0.14);
            let colour = if heard { INK } else { INK.towards(CREAM, 0.72) };
            plate.rect(m, vec2(x, -0.32), vec2(x + 0.2, top), 0.05, light(colour));
        }
    }
}

/// From the antenna to what it talks to.
#[derive(Debug, Clone, Copy)]
pub enum Line {
    Steady,
    /// On its way, for so many seconds.
    Dashes(f32),
    /// It did not hold: how long ago, from 0 to 1.
    Snapped(f32),
}

pub fn line(m: &mut Mesh, view: &View, tip: Vec3, balloon: &Balloon, line: Line) {
    const PARTS: usize = 48;
    let on = hangs(view, balloon);
    let foot = on.at(0.0, -1.82, 0.0);
    // Most of what you see of it is near you.
    let along = |share: f32| (AWAY.powf(share) - 1.0) / (AWAY - 1.0);
    let sag = |share: f32| match line {
        Line::Snapped(t) => {
            // Each end hangs down from where it is tied.
            let loose = if share < 0.5 { share } else { 1.0 - share };
            (loose * 2.0).powi(2) * t.min(1.0) * 0.6
        }
        _ => 0.0,
    };
    let point = |share: f32| {
        let at = tip.lerp(foot, along(share));
        at - Vec3::Y * sag(share) * (at - view.eye).length()
    };
    let (core, halo) = match line {
        Line::Steady => (rgb(0xd8ffe4), Some(GREEN)),
        Line::Dashes(_) => (rgb(0xf4a72c), None),
        Line::Snapped(_) => (RED, None),
    };
    let mut strip = |a: f32, b: f32, wide: f32, colour: Colour| {
        let (from, to) = (point(a), point(b));
        let edge = |at: Vec3| {
            let out = at - view.eye;
            (to - from).cross(out).normalize_or_zero() * wide * out.length()
        };
        let (p, q) = (edge(from), edge(to));
        m.polygon(&[from - p, to - q, to + q, from + p], -view.eye, colour);
    };
    for i in 0..PARTS {
        let (a, b) = (i as f32 / PARTS as f32, (i + 1) as f32 / PARTS as f32);
        match line {
            Line::Steady => {
                if let Some(halo) = halo {
                    strip(a, b, 0.0034, halo);
                }
            }
            Line::Dashes(time) => {
                // They run up to the balloon.
                let phase = (a * 8.0 - time * 1.6).rem_euclid(1.0);
                if phase > 0.5 {
                    continue;
                }
            }
            Line::Snapped(_) if (0.44..0.56).contains(&a) => continue,
            Line::Snapped(_) => {}
        }
        // The core is in front of its glow.
        strip(a, b, 0.0017, core);
    }
}

/// The mast, and what turns on it.
pub fn antenna(m: &mut Mesh, light: Light, points: Antenna, aimed: bool) {
    const ROD: Colour = rgb(0xdfe5e4);
    const MAST: Colour = rgb(0x8f9aa0);
    let from = m.vertices.len();
    for i in 0..3 {
        let out = Vec2::from_angle(i as f32 * TAU / 3.0) * 0.45;
        let foot = PIVOT.with_y(0.0) + vec3(out.x, 0.0, out.y);
        m.bar(foot, PIVOT.with_y(0.55), 0.045, MAST);
    }
    m.bar(PIVOT.with_y(0.0), PIVOT, 0.07, MAST);
    let ahead = points.way();
    let (_, right) = points.face();
    let up = right.cross(ahead);
    let at = |x: f32, y: f32, z: f32| PIVOT + right * x + up * y + ahead * z;
    m.bar(at(0.0, 0.0, -0.42), points.tip(), 0.042, MAST);
    for (along, half) in [
        (1.5, 0.2),
        (1.15, 0.24),
        (0.8, 0.28),
        (0.45, 0.32),
        (0.1, 0.37),
        (-0.28, 0.42),
    ] {
        // The one the cable goes to.
        let colour = if along == 0.1 { HIGHLIGHT } else { ROD };
        m.bar(at(-half, 0.0, along), at(half, 0.0, along), 0.026, colour);
    }
    for side in [-0.24, 0.24] {
        m.bar(at(0.0, -0.05, -0.3), at(side, -0.1, -0.5), 0.035, MAST);
        let grip = if aimed { HIGHLIGHT } else { rgb(0xc4523a) };
        m.bar(at(side, -0.1, -0.48), at(side, -0.1, -0.64), 0.05, grip);
    }
    light.darken(m, from);
}

/// What the box on the mast shows.
pub struct Gauge {
    pub radio: Radio,
    /// How far down the lever is, from 0 to 1.
    pub lever: f32,
    /// Of what you point at, in percent.
    pub strength: u8,
    pub left_out: usize,
    /// The lever is what you aim at.
    pub aimed: bool,
}

/// The box on the mast: a needle, a lever and a light.
pub fn gauge(contents: &mut Contents, points: Antenna, shows: &Gauge) {
    const DEEP: f32 = 0.08;
    // Half its size as it is drawn here.
    const WIDE: f32 = 0.13;
    const HIGH: f32 = 0.17;
    let light = contents.light;
    let (middle, right) = points.face();
    let ahead = way(points.az, 0.0);
    let on = Flat {
        middle,
        right,
        up: Vec3::Y,
        near: -ahead,
        size: BOX.x / WIDE,
    };
    let m = &mut contents.shining;
    let from = m.vertices.len();
    let green = rgb(0x4f8576);
    let (x, y) = (WIDE, HIGH);
    on.rect(m, vec2(-x, -y), vec2(x, y), 0.0, green);
    for (a, b, normal) in [
        (vec2(-x, -y), vec2(-x, y), -right),
        (vec2(x, y), vec2(x, -y), right),
        (vec2(-x, y), vec2(x, y), Vec3::Y),
        (vec2(x, -y), vec2(-x, -y), Vec3::NEG_Y),
    ] {
        let corners = [(a, 0.0), (b, 0.0), (b, -DEEP), (a, -DEEP)];
        let corners = corners.map(|(p, off)| on.at(p.x, p.y, off));
        m.polygon(&corners, normal, green.lit(0.85));
    }

    // The dial, which goes around from the left to the right.
    let hub = vec2(0.0, 0.05);
    let round = |share: f32, r: f32| hub + Vec2::from_angle(PI * (1.0 - share)) * r;
    let dial: Vec<_> = (0..=16).map(|i| round(i as f32 / 16.0, 0.09)).collect();
    on.shape(m, &dial, 0.002, CREAM);
    let hand = |m: &mut Mesh, share: f32, [near, far]: [f32; 2], wide: f32, off, colour| {
        let (a, b) = (round(share, near), round(share, far));
        let aside = (b - a).normalize().perp() * wide;
        on.shape(
            m,
            &[a - aside, b - aside, b + aside, a + aside],
            off,
            colour,
        );
    };
    for i in 0..5 {
        hand(m, 0.1 + 0.2 * i as f32, [0.07, 0.083], 0.0015, 0.004, INK);
    }
    let works = shows.radio == Radio::On;
    let share = 0.08 + 0.84 * f32::from(shows.strength) / 100.0;
    hand(m, share, [0.0, 0.074], 0.0028, 0.006, rgb(0xc4523a));

    let plate = (vec2(-0.023, -0.15), vec2(0.023, -0.025));
    if shows.aimed {
        on.rect(m, plate.0 - 0.006, plate.1 + 0.006, 0.002, HIGHLIGHT);
    }
    on.rect(m, plate.0, plate.1, 0.003, rgb(0x2f3b38));
    // It swings towards you on its way.
    let turn = (1.0 - 2.0 * shows.lever) * 1.1;
    let root = on.at(0.0, -0.0875, 0.0);
    let long = 0.055 * on.size;
    let end = root + Vec3::Y * turn.sin() * long - ahead * turn.cos() * long;
    m.bar(root, end, 0.018, rgb(0xcfd4d2));
    let half = Vec3::splat(0.019);
    m.block(end - half, end + half, RED);
    if shows.radio == Radio::Missing {
        // Its cable leads nowhere.
        let blue = rgb(0x3f7fb5);
        let points = [(0.09, -0.17), (0.085, -0.24), (0.03, -0.25), (-0.01, -0.3)];
        for pair in points.windows(2) {
            let [a, b] = [pair[0], pair[1]].map(|(x, y)| on.at(x, y, -0.02));
            m.bar(a, b, 0.012, blue);
        }
        let end = on.at(-0.01, -0.3, -0.02);
        m.block(end - 0.012, end + 0.012, rgb(0xcfe0e6));
    }
    if shows.radio == Radio::Blocked {
        let tag = [
            (0.0, -0.1),
            (0.118, -0.11),
            (0.114, -0.158),
            (-0.004, -0.148),
        ];
        on.shape(m, &tag.map(|(x, y)| vec2(x, y)), 0.07, RED);
    }
    if matches!(shows.radio, Radio::Silent | Radio::Nested) {
        let paper = [
            (-0.115, 0.0),
            (0.118, 0.016),
            (0.115, -0.052),
            (-0.118, -0.068),
        ];
        on.shape(m, &paper.map(|(x, y)| vec2(x, y)), 0.07, CREAM);
    }
    light.darken(m, from);
    // That shines by itself.
    let lamp: Vec<_> = (0..12)
        .map(|i| vec2(0.07, -0.0875) + Vec2::from_angle(i as f32 / 12.0 * TAU) * 0.012)
        .collect();
    let colour = if works {
        GREEN
    } else {
        light.sky(0x8b8272, 0x2a2b38)
    };
    on.shape(m, &lamp, 0.003, colour);

    let dark = |colour: Colour| {
        let c = light.outdoors(colour.rgb()) * 255.0;
        rgb((c.x as u32) << 16 | (c.y as u32) << 8 | c.z as u32)
    };
    let mut write =
        |words: String, at: Vec2, off: f32, slant: f32, metres: f32, [ink, paper]: [Colour; 2]| {
            const PIXELS: u16 = 40;
            let (sin, cos) = f32::sin_cos(slant);
            let to_pixels = metres * on.size / (f32::from(PIXELS) * 1.25);
            contents.signs.push(Sign {
                text: Text::line(words, PIXELS, 800),
                centre: on.at(at.x, at.y, off),
                before: 0.5,
                right: (on.right * cos + on.up * sin) * to_pixels,
                down: (on.right * sin - on.up * cos) * to_pixels,
                paper: dark(paper),
                ink: dark(ink),
                marker: dark(paper),
            });
        };
    let plain = [CREAM, green];
    write("ON".into(), vec2(-0.065, -0.05), 0.003, 0.0, 0.026, plain);
    write("OFF".into(), vec2(-0.065, -0.125), 0.003, 0.0, 0.026, plain);
    if works && shows.left_out > 0 {
        let verb = if shows.left_out == 1 { "is" } else { "are" };
        let words = format!("{} more {verb} too weak", shows.left_out);
        write(words, vec2(0.0, 0.025), 0.003, 0.0, 0.022, plain);
    }
    match shows.radio {
        Radio::Blocked => {
            let at = vec2(0.057, -0.129);
            write("BLOCKED".into(), at, 0.073, -0.085, 0.028, [CREAM, RED]);
        }
        Radio::Silent | Radio::Nested => {
            let at = vec2(0.0, -0.026);
            write("OUT OF ORDER".into(), at, 0.073, 0.069, 0.036, [INK, CREAM]);
        }
        _ => {}
    }
}

/// What the tag for a password shows, but for what is on it.
pub struct Tag {
    pub name: String,
    pub count: usize,
    pub wrong: bool,
    /// How far it is down, from 0 to 1.
    pub down: f32,
}

/// A luggage tag in front of you. `letters` is what you typed, if it is to be read. They
/// are drawn one by one, so that nowhere in here there is a password in one piece.
pub fn tag(
    contents: &mut Contents,
    view: Vec2,
    tag: &Tag,
    letters: Option<impl Iterator<Item = char>>,
) {
    const TILT: f32 = -0.025;
    let peeks = letters.is_some();
    let k = (view.x / 800.0).min(view.y / 450.0);
    let eased = tag.down * tag.down * (3.0 - 2.0 * tag.down);
    let middle = vec2(view.x / 2.0, view.y * (0.56 * eased - 0.35 * (1.0 - eased)));
    let (wide, high) = (470.0, 190.0);
    let turned = |p: Vec2, by: f32| Vec2::from_angle(by).rotate(p);
    let at = |x: f32, y: f32| (middle + turned(vec2(x, y) * k, TILT)).extend(0.0);
    let m = &mut contents.overlay;
    let mut shape = |points: &[Vec2], colour: Colour| {
        let corners: Vec<_> = points.iter().map(|p| at(p.x, p.y)).collect();
        m.polygon(&corners, Vec3::Z, colour);
    };
    let (l, r, t, b) = (-wide / 2.0, wide / 2.0, -high / 2.0, high / 2.0);
    let string = [
        vec2(l + 22.0, -2.0),
        vec2(l + 22.0, 2.0),
        vec2(-36.0, -460.0),
        vec2(-40.0, -460.0),
    ];
    shape(&string, rgb(0xe3d3ae));
    let paper = rgb(0xe9cf9c);
    let outline = [
        vec2(l + 44.0, t),
        vec2(r, t),
        vec2(r, b),
        vec2(l + 44.0, b),
        vec2(l, b - 50.0),
        vec2(l, t + 50.0),
    ];
    shape(&outline, paper);
    let round = |x: f32, y: f32, r: f32| {
        (0..14)
            .map(|i| vec2(x, y) + Vec2::from_angle(i as f32 / 14.0 * TAU) * r)
            .collect::<Vec<_>>()
    };
    shape(&round(l + 24.0, 0.0, 13.0), rgb(0xc4523a));
    shape(&round(l + 24.0, 0.0, 6.0), rgb(0x7fa9bd));
    let strip = [
        vec2(l + 56.0, -8.0),
        vec2(r - 28.0, -8.0),
        vec2(r - 28.0, 38.0),
        vec2(l + 56.0, 38.0),
    ];
    shape(&strip, CREAM);
    // The end of it, if it is long.
    let skipped = tag.count.saturating_sub(FITS);
    let place = |i: usize| l + 72.0 + i as f32 * 17.5;
    if !peeks {
        for i in 0..tag.count - skipped {
            shape(&round(place(i), 15.0, 5.6), rgb(0x3d2c20));
        }
    }

    let mut write = |words: String, size: f32, x: f32, y: f32, before: f32, slant: f32, colours| {
        let [ink, paper]: [Colour; 2] = colours;
        // Crisp: one pixel of it is one of the picture.
        let height = (size * k).round().max(6.0) as u16;
        contents.captions.push(Sign {
            text: Text::line(words, height, (400.0 * k) as u16),
            centre: at(x, y),
            before,
            right: turned(Vec2::X, slant).extend(0.0),
            down: turned(Vec2::Y, slant).extend(0.0),
            paper,
            ink,
            marker: paper,
        });
    };
    let on_paper = [INK, paper];
    write(tag.name.clone(), 25.0, l + 48.0, -62.0, 0.0, TILT, on_paper);
    write(
        "PASSWORD".into(),
        15.0,
        l + 52.0,
        -27.0,
        0.0,
        TILT,
        on_paper,
    );
    let hint = if tag.wrong && !peeks {
        "Hold Tab to read it, and put it right"
    } else if peeks {
        "Let go of Tab to hide it"
    } else {
        "Hold Tab to read it · Enter to send it up"
    };
    let brown = rgb(0x7a5a3c);
    write(hint.into(), 15.0, l + 52.0, 64.0, 0.0, TILT, [brown, paper]);
    let skipped = tag.count.saturating_sub(2 * ROW);
    let long = tag.count > ROW;
    for (i, letter) in letters.into_iter().flatten().skip(skipped).enumerate() {
        let y = match (long, i < ROW) {
            (false, _) => 15.0,
            (true, true) => 4.0,
            (true, false) => 26.0,
        };
        let x = l + 74.0 + (i % ROW) as f32 * 24.0;
        write(letter.to_string(), 17.0, x, y, 0.5, TILT, [INK, CREAM]);
    }
    if tag.wrong {
        write("WRONG".into(), 33.0, 158.0, 62.0, 0.5, -0.12, [CREAM, RED]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use defenestrate_world::sky::{Heard, Net, Sky};

    fn sky() -> Sky {
        let heard = |name: &str, known| Heard {
            net: Net {
                ssid: name.into(),
                kind: Kind::Password,
            },
            strength: 80,
            known,
        };
        let all = vec![heard("Mine", true), heard("Theirs", false)];
        let mut sky = Sky::default();
        sky.hear(all, &[], None);
        sky.advance(1.0, false, None);
        sky
    }

    fn drawn(blank: bool, aimed: bool) -> Contents {
        let mut contents = Contents::default();
        let view = View {
            eye: Antenna::default().view().at,
            light: Light::DAY,
            time: 0.0,
            blank,
        };
        for one in &sky().balloons {
            let state = State {
                aimed,
                on: false,
                page: false,
            };
            balloon(&mut contents, &view, one, state);
        }
        contents
    }

    fn words(contents: &Contents) -> Vec<&str> {
        let signs = contents.signs.iter().chain(&contents.captions);
        signs.map(|sign| sign.text.lines[0].0.as_str()).collect()
    }

    #[test]
    fn only_yours_have_names_until_you_point_at_one() {
        assert_eq!(words(&drawn(false, false)), ["Mine"]);
        assert_eq!(words(&drawn(false, true)), ["Mine", "Theirs"]);
        assert!(words(&drawn(true, true)).is_empty(), "on a photo");
    }

    #[test]
    fn a_balloon_is_in_sight_where_the_antenna_points() {
        for one in &sky().balloons {
            let points = Antenna {
                az: one.az,
                el: one.el,
            };
            let eye = points.view();
            let view = View {
                eye: eye.at,
                light: Light::DAY,
                time: 0.0,
                blank: false,
            };
            let to = (hangs(&view, one).middle - eye.at).normalize();
            let off = to.dot(eye.forward()).acos().to_degrees();
            assert!(off < 0.5, "{off} degrees off");
        }
    }

    #[test]
    fn what_is_on_the_tag_shows_only_if_it_is_to_be_read() {
        let show = |letters: Option<&str>| {
            let mut contents = Contents::default();
            let shown = Tag {
                name: "Theirs".into(),
                count: 9,
                wrong: false,
                down: 1.0,
            };
            let view = vec2(1280.0, 720.0);
            tag(&mut contents, view, &shown, letters.map(str::chars));
            contents
        };
        let hidden = show(None);
        assert_eq!(words(&hidden).len(), 3);
        let read = show(Some("chewbacca"));
        let letters: Vec<_> = words(&read).split_off(3);
        assert_eq!(letters, ["c", "h", "e", "w", "b", "a", "c", "c", "a"]);
        assert!(read.overlay.vertices.len() < hidden.overlay.vertices.len());
    }
}
