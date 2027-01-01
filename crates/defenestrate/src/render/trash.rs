//! The trash can, wherever it is and however full, and the papers out of it:
//! crumpled ones, and the one smoothed out in front of you.

use super::{
    cozy::{CREAM, FADED, HIGHLIGHT, INK},
    folder::{PENCIL, TERRACOTTA},
    mesh::{Colour, Mesh, rgb},
    rolodex::{Canvas, letters},
    text::Writer,
};
use defenestrate_world::trash::{Ball, FOLDER, HIGH, PAPER, Pose};
use glam::{Quat, Vec2, Vec3, vec2, vec3};
use resvg::tiny_skia::Pixmap;
use std::f32::consts::TAU;

/// What a paper stands for, which shows in its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    File,
    Folder,
    Link,
    /// Nobody knows where it was.
    Lost,
}

impl Kind {
    fn colour(self) -> Colour {
        rgb(match self {
            Kind::File => 0xfffaee,
            Kind::Folder => 0xe2c583,
            Kind::Link => 0x7ccfc0,
            Kind::Lost => 0xa9a9ab,
        })
    }
}

/// From 0 to 1, always the same for the same number.
pub fn random(seed: u32) -> f32 {
    let mixed = seed.wrapping_mul(0x9e37_79b1) ^ 0x5bd1_e995;
    let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x85eb_ca77);
    (mixed ^ (mixed >> 13)) as f32 / u32::MAX as f32
}

/// The corners and sides of an icosahedron.
const CORNERS: [[f32; 3]; 12] = {
    const A: f32 = 0.525_731_1;
    const B: f32 = 0.850_650_8;
    [
        [-A, B, 0.0],
        [A, B, 0.0],
        [-A, -B, 0.0],
        [A, -B, 0.0],
        [0.0, -A, B],
        [0.0, A, B],
        [0.0, -A, -B],
        [0.0, A, -B],
        [B, 0.0, -A],
        [B, 0.0, A],
        [-B, 0.0, -A],
        [-B, 0.0, A],
    ]
};
const SIDES: [[usize; 3]; 20] = [
    [0, 11, 5],
    [0, 5, 1],
    [0, 1, 7],
    [0, 7, 10],
    [0, 10, 11],
    [1, 5, 9],
    [5, 11, 4],
    [11, 10, 2],
    [10, 7, 6],
    [7, 1, 8],
    [3, 9, 4],
    [3, 4, 2],
    [3, 2, 6],
    [3, 6, 8],
    [3, 8, 9],
    [4, 9, 5],
    [2, 4, 11],
    [6, 2, 10],
    [8, 6, 7],
    [9, 8, 1],
];

/// A crumpled paper. No two look the same.
pub fn paper(m: &mut Mesh, ball: &Ball, kind: Kind, picked: bool) {
    crumpled(m, ball, kind.colour(), picked);
}

fn crumpled(m: &mut Mesh, ball: &Ball, colour: Colour, picked: bool) {
    let turn = Quat::from_rotation_z(ball.turn) * Quat::from_rotation_y(ball.turn * 0.7);
    let dent = |i: usize| 0.78 + 0.34 * random(ball.id.wrapping_mul(31).wrapping_add(i as u32));
    let corners: [Vec3; 12] = std::array::from_fn(|i| {
        let own = turn * Vec3::from(CORNERS[i]) * dent(i) * ball.size;
        ball.at + own * vec3(ball.depth, 0.9, 1.0)
    });
    for (i, side) in SIDES.iter().enumerate() {
        let [a, b, c] = side.map(|corner| corners[corner]);
        let out = (b - a).cross(c - a).normalize_or(Vec3::Y);
        let out = out * (out.dot((a + b + c) / 3.0 - ball.at)).signum();
        // Every side catches the light differently.
        let light = 0.87 + 0.12 * out.y - 0.06 * out.z - 0.04 * out.x;
        let light = light + 0.07 * random(ball.id.wrapping_mul(77) + i as u32);
        let light = if picked { light + 0.08 } else { light };
        m.polygon(&[a, b, c], Vec3::Y, colour.lit(light.min(1.03)));
    }
}

const SHADE: Colour = Colour(0x3c1e0f, 0.2);
/// Just over the rug.
const FLOOR: f32 = 0.016;

/// What it throws on the floor, if it is near that.
pub fn shadow(m: &mut Mesh, ball: &Ball) {
    if ball.at.y < ball.size * 1.6 {
        let at = vec3(ball.at.x, FLOOR, ball.at.z);
        m.floor_ellipse(at, Vec2::splat(ball.size * 1.15), SHADE);
    }
}

/// Where papers show in a can with this much in it: across, up and across.
fn heap(count: usize) -> Vec<Vec3> {
    let mut papers = Vec::new();
    if count < 4 {
        for i in 0..count {
            let i = i as f32;
            let aside = (i - (count as f32 - 1.0) / 2.0) * 0.07;
            papers.push(vec3(aside, 0.09 + 0.02 * i, (i % 2.0) * 0.07 - 0.035));
        }
        return papers;
    }
    let top = match count {
        0..=20 => 0.4,
        21..=100 => 0.49,
        _ => 0.6,
    };
    for i in 0..7 {
        let (sin, cos) = (i as f32 * 2.4).sin_cos();
        let up = top - 0.05 + 0.03 * random(i);
        papers.push(vec3(cos * 0.085, up, sin * 0.085));
    }
    let heaped = count > 100;
    papers.push(vec3(0.01, top + if heaped { 0.08 } else { 0.02 }, 0.01));
    if heaped {
        papers.push(vec3(-0.12, top + 0.05, -0.06));
        papers.push(vec3(0.1, top + 0.06, 0.08));
    }
    papers
}

/// What fire does to a can. All of it from 0 to 1.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Burnt {
    /// How black it is, and how black what is in it.
    pub soot: f32,
    pub charred: f32,
    /// How much the inside glows.
    pub hot: f32,
}

const SOOT: Colour = rgb(0x2b2320);

/// A tin can with this many papers in it, though not all of them show.
pub fn can(m: &mut Mesh, pose: &Pose, count: usize, burnt: Burnt) {
    const ROUND: usize = 20;
    const RIM: Colour = rgb(0x86b3a5);
    const LOW: f32 = 0.145;
    const WIDE: f32 = 0.189;
    let axis = pose.axis;
    let across = axis.cross(Vec3::Z).normalize_or(Vec3::X);
    let other = across.cross(axis);
    // Around it, and up from its bottom.
    let own = |v: Vec3| pose.base + (across * v.x + axis * v.y + other * v.z) * pose.scale;
    let at = |i: usize, r: f32, y: f32| {
        let (sin, cos) = (i as f32 / ROUND as f32 * TAU).sin_cos();
        own(vec3(cos * r, y, sin * r))
    };
    if axis.y < 0.5 && pose.scale == 1.0 && pose.base.y < 0.4 {
        let middle = pose.point(0.5);
        let at = vec3(middle.x, FLOOR, middle.z);
        m.floor_ellipse(at, vec2(0.34, 0.21), SHADE);
    }
    let ring = |r, y| (0..ROUND).map(|i| at(i, r, y)).collect::<Vec<_>>();
    m.polygon(&ring(LOW, 0.02), axis, rgb(0x2c4a43));
    m.polygon(&ring(LOW, 0.0), -axis, rgb(0x3a665a));
    for i in 0..ROUND {
        let next = i + 1;
        let out = (at(i, 1.0, 0.0) - pose.base).normalize_or(axis);
        let colour = if i % 2 == 0 { 0x4f8576 } else { 0x467a6c };
        let band = |a: (f32, f32), b: (f32, f32)| {
            [
                at(i, a.0, a.1),
                at(next, a.0, a.1),
                at(next, b.0, b.1),
                at(i, b.0, b.1),
            ]
        };
        let (colour, seed) = (rgb(colour), i as u32);
        let wall = |low: f32, high: f32| {
            let at = |y: f32| (LOW + (WIDE - LOW) * y / HIGH, y);
            band(at(low), at(high))
        };
        if burnt.soot > 0.0 {
            // Tongues of soot down from the rim, no two as long.
            let deep = (0.16 + 0.24 * random(seed * 3 + 1)) * burnt.soot;
            let (edge, black) = (HIGH - deep, HIGH - deep * 0.55);
            m.polygon(&wall(0.0, edge), out, colour);
            for (low, high, much) in [(edge, black, 0.45), (black, HIGH, 0.82)] {
                let colour = colour.towards(SOOT, much * burnt.soot);
                m.polygon(&wall(low, high), out, colour);
            }
        } else {
            m.polygon(&wall(0.0, HIGH), out, colour);
        }
        // A little lighter where you look in.
        let inside = band((LOW - 0.004, 0.02), (WIDE - 0.004, HIGH));
        let lining = rgb(0x35594f).towards(SOOT, 0.8 * burnt.soot);
        m.polygon(&inside, -out, lining.towards(rgb(0xff8a3a), burnt.hot));
        let rim = WIDE + 0.016;
        let edge = RIM.towards(SOOT, burnt.soot * (0.55 + 0.35 * random(seed + 40)));
        m.polygon(&band((rim, HIGH - 0.04), (rim, HIGH)), out, edge);
        let top = band((rim, HIGH), (WIDE - 0.012, HIGH));
        m.polygon(&top, axis, edge.lit(1.1));
    }
    for (i, place) in heap(count).into_iter().enumerate() {
        let large = i == 2 && count > 8;
        let ball = Ball {
            id: i as u32 + 3,
            at: own(place),
            size: if large { FOLDER * 0.75 } else { PAPER * 0.88 } * pose.scale,
            turn: i as f32,
            depth: 1.0,
        };
        let kind = if large { Kind::Folder } else { Kind::File };
        crumpled(m, &ball, kind.colour().towards(SOOT, burnt.charred), false);
    }
}

/// How long the moth is there, in seconds.
pub const MOTH: f32 = 2.4;

/// All there was in an empty can.
pub fn moth(m: &mut Mesh, time: f32) {
    let up = 0.3 + time * 0.45 + (time * 9.0).sin() * 0.05;
    let at = vec3(3.9 - time * 0.5, up, -1.4 - (time * 5.0).sin() * 0.2);
    let wing = 0.05 + 0.03 * (time * 40.0).sin();
    for side in [-1.0, 1.0] {
        let corners = [
            at,
            at + vec3(0.0, 0.06, side * wing),
            at + vec3(0.0, -0.03, side * wing * 0.8),
        ];
        m.polygon(&corners, Vec3::Y, rgb(0xa08a70));
    }
}

/// What you can do with a paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Dismiss,
    Restore,
    Delete,
}

/// A paper smoothed out, with what there is to know.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Sheet {
    pub name: String,
    pub kind: Kind,
    pub rows: Vec<(&'static str, String)>,
    /// Why it was not restored.
    pub says: Option<String>,
    /// The button under the mouse.
    pub hot: Option<Button>,
    /// The buttons do something.
    pub ready: bool,
}

/// It is as large as an open folder.
const SIZE: Vec2 = vec2(750.0, 450.0);
/// Where each button starts, how large it is, and what it says.
const BUTTONS: [(Button, Vec2, Vec2, &str); 3] = [
    (
        Button::Dismiss,
        vec2(40.0, 375.0),
        vec2(150.0, 46.0),
        "Dismiss",
    ),
    (
        Button::Restore,
        vec2(206.0, 375.0),
        vec2(150.0, 46.0),
        "Restore",
    ),
    (
        Button::Delete,
        vec2(500.0, 375.0),
        vec2(210.0, 46.0),
        "Delete forever",
    ),
];

/// The button at this point of the sheet, (0, 0) being its top left and (1, 1) its
/// bottom right.
pub fn button_at(uv: Vec2) -> Option<Button> {
    let at = uv * SIZE;
    let on = |from: Vec2, size: Vec2| at.cmpge(from).all() && at.cmple(from + size).all();
    let mut all = BUTTONS.into_iter();
    all.find(|(_, from, size, _)| on(*from, *size))
        .map(|(button, ..)| button)
}

pub fn sheet(writer: &mut Writer, sheet: &Sheet) -> Pixmap {
    let paper = match sheet.kind {
        Kind::File => rgb(0xfffaee),
        Kind::Folder => rgb(0xf3dfb0),
        Kind::Link => rgb(0xd9f1ea),
        Kind::Lost => rgb(0xd2d2d2),
    };
    let mut c = Canvas::new(SIZE);
    c.round(Vec2::ZERO, SIZE, 6.0, paper.lit(0.86));
    c.round(Vec2::splat(3.0), SIZE - 6.0, 5.0, paper);
    // It has been a ball, and still shows it.
    for (i, ends) in CREASES.iter().enumerate() {
        let light = [0.95, 0.965, 0.975][i % 3];
        c.triangle(ends.map(Vec2::from), paper.lit(light));
    }
    let left = |high: f32| 40.0 - high * 0.4;
    let line = letters(writer, &sheet.name, 38.0, 670.0, None);
    c.write(&line, vec2(left(38.0), 50.0), 0.0, INK, paper);
    c.rect(vec2(40.0, 80.0), vec2(670.0, 2.5), TERRACOTTA);
    let step = (232.0 / sheet.rows.len().max(1) as f32).min(46.0);
    for (i, (what, value)) in sheet.rows.iter().enumerate() {
        let y = 112.0 + step * i as f32;
        let line = letters(writer, what, 20.0, 125.0, None);
        c.write(&line, vec2(left(20.0), y + 1.0), 0.0, PENCIL, paper);
        let line = letters(writer, value, 25.0, 556.0, None);
        c.write(&line, vec2(left(25.0) + 125.0, y), 0.0, INK, paper);
    }
    if let Some(says) = &sheet.says {
        let line = letters(writer, says, 21.0, 680.0, None);
        c.write(&line, vec2(left(21.0), 349.0), 0.0, TERRACOTTA, paper);
    }
    for (button, from, size, says) in BUTTONS {
        let off = button == Button::Restore && sheet.kind == Kind::Lost;
        let (fill, ink) = match button {
            _ if off => (rgb(0xbdbdbd), FADED),
            Button::Dismiss => (rgb(0xe5d3b3), INK),
            Button::Restore => (rgb(0x3f7264), CREAM),
            Button::Delete => (rgb(0xb8321f), CREAM),
        };
        let hot = sheet.ready && sheet.hot == Some(button) && !off;
        if hot {
            c.round(from - 4.0, size + 8.0, 12.0, HIGHLIGHT);
        }
        let fill = if sheet.ready { fill } else { fill.pale(paper) };
        c.round(from, size, 9.0, fill);
        let line = letters(writer, says, 24.0, size.x + 10.0, None);
        c.write(&line, from + size / 2.0, 0.5, ink, fill);
    }
    c.pixels
}

const CREASES: [[[f32; 2]; 3]; 7] = [
    [[3.0, 60.0], [310.0, 3.0], [205.0, 190.0]],
    [[310.0, 3.0], [560.0, 150.0], [205.0, 190.0]],
    [[747.0, 90.0], [560.0, 150.0], [640.0, 3.0]],
    [[205.0, 190.0], [420.0, 300.0], [90.0, 447.0]],
    [[560.0, 150.0], [747.0, 330.0], [420.0, 300.0]],
    [[420.0, 300.0], [747.0, 330.0], [600.0, 447.0]],
    [[3.0, 250.0], [205.0, 190.0], [90.0, 447.0]],
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_are_where_they_are_drawn() {
        for (button, from, size, _) in BUTTONS {
            assert_eq!(button_at((from + size / 2.0) / SIZE), Some(button));
            assert!((from + size).cmplt(SIZE).all());
        }
        assert_eq!(button_at(vec2(0.5, 0.5)), None);
        // Nobody deletes for good while reaching for another.
        assert_eq!(button_at(vec2(430.0, 398.0) / SIZE), None);
    }

    #[test]
    fn a_can_shows_how_full_it_is() {
        let heights = [0, 1, 4, 40, 340].map(|count| {
            let tops = heap(count).into_iter().map(|at| at.y);
            tops.fold(0.0, f32::max)
        });
        assert!(heights.is_sorted_by(|a, b| a < b), "{heights:?}");
        assert!(heights[3] < HIGH && heights[4] > HIGH);
        assert_eq!([1, 2, 3].map(|n| heap(n).len()), [1, 2, 3]);
    }
}
