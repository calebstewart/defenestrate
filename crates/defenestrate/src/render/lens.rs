//! The camera and the camcorder, what you see through them, and the photos and
//! tapes that come out.

use super::{
    cozy::{CREAM, INK},
    dots,
    home::RED,
    mesh::{Colour, Mesh, rgb},
    rolodex::{Canvas, letters},
    text::Writer,
};
use defenestrate_world::{
    lens::{Lens, PHOTO, Pose, TAPE},
    room::Quad,
};
use glam::{Vec2, Vec3, vec2, vec3};
use resvg::tiny_skia::Pixmap;

const BLACK: Colour = rgb(0x1b1a1e);
const PLASTIC: Colour = rgb(0x33302c);
const TRIM: Colour = rgb(0x4c4844);
const GLASS: Colour = rgb(0x5f8296);
const PAPER: Colour = rgb(0xfdf8ec);
const LAMP: Colour = rgb(0xff3b2f);
const WHITE: Colour = rgb(0xffffff);
/// Inside the eyepiece.
const RUBBER: Colour = rgb(0x100d0b);

/// Either of them, its middle at the pose's. `runs` lights the camcorder's lamp.
pub fn lens(m: &mut Mesh, pose: &Pose, which: Lens, runs: bool) {
    match which {
        Lens::Camera => camera(m, pose),
        Lens::Camcorder => camcorder(m, pose, runs),
    }
}

/// One that takes instant pictures.
fn camera(m: &mut Mesh, pose: &Pose) {
    let point = |own| pose.point(own);
    let mut block = |from: [f32; 3], to: [f32; 3], colour| {
        m.held_block(&point, from.into(), to.into(), colour);
    };
    // Its foot, where the picture comes out, and the body on that.
    block(
        [-0.085, -0.082, -0.06],
        [0.085, -0.045, 0.062],
        rgb(0xd8cbb2),
    );
    block([-0.07, -0.07, 0.06], [0.07, -0.06, 0.0635], INK);
    block([-0.085, -0.045, -0.06], [0.085, 0.04, 0.045], CREAM);
    block([-0.078, 0.04, -0.055], [0.078, 0.052, 0.035], rgb(0xfffaf0));
    // The finder, seen from the front and from the back.
    block([0.018, 0.052, -0.05], [0.07, 0.082, 0.03], PLASTIC);
    block([0.026, 0.058, 0.028], [0.062, 0.076, 0.033], rgb(0xcfeaf5));
    block([0.03, 0.059, -0.053], [0.058, 0.075, -0.048], GLASS);
    block(
        [-0.066, 0.052, -0.01],
        [-0.044, 0.063, 0.012],
        rgb(0xd8402c),
    );
    for (i, stripe) in [0xc4523a, 0xf4c04e, 0x3f7264].into_iter().enumerate() {
        let x = -0.056 - 0.008 * i as f32;
        block([x - 0.008, -0.045, 0.043], [x, 0.04, 0.0465], rgb(stripe));
    }
    tube(m, pose, vec2(0.012, -0.004), 0.034, [0.04, 0.06], PLASTIC);
    tube(m, pose, vec2(0.012, -0.004), 0.023, [0.055, 0.067], BLACK);
    disc(m, pose, vec2(0.012, -0.004), 0.016, 0.0675, rgb(0x2b3d4a));
    disc(m, pose, vec2(0.018, 0.003), 0.005, 0.068, rgb(0x8fb4c8));
}

/// One that you hold beside your head.
fn camcorder(m: &mut Mesh, pose: &Pose, runs: bool) {
    let point = |own| pose.point(own);
    let mut block = |from: [f32; 3], to: [f32; 3], colour| {
        m.held_block(&point, from.into(), to.into(), colour);
    };
    block([-0.035, -0.082, -0.105], [0.035, 0.018, 0.075], PLASTIC);
    block([-0.028, 0.018, -0.095], [0.028, 0.028, 0.065], TRIM);
    // Its battery, and the door the tape goes in by, with a label.
    block([-0.03, -0.068, -0.13], [0.03, 0.0, -0.105], TRIM);
    for side in [-1.0, 1.0] {
        let slab = |x: [f32; 2], from: [f32; 2], to: [f32; 2]| {
            let (a, b) = (x[0] * side, x[1] * side);
            ([a.min(b), from[1], from[0]], [a.max(b), to[1], to[0]])
        };
        let (a, b) = slab([0.034, 0.038], [-0.075, -0.062], [0.035, 0.002]);
        block(a, b, TRIM);
        let (a, b) = slab([0.037, 0.04], [-0.06, -0.034], [0.02, -0.02]);
        block(a, b, CREAM);
    }
    // The handle.
    block([-0.008, 0.028, -0.06], [0.008, 0.05, -0.048], BLACK);
    block([-0.008, 0.028, 0.03], [0.008, 0.05, 0.042], BLACK);
    block([-0.009, 0.046, -0.065], [0.009, 0.058, 0.047], BLACK);
    // The finder sticks out at the back, on the left.
    block([-0.055, 0.03, -0.12], [-0.025, 0.055, -0.01], BLACK);
    block([-0.055, 0.02, -0.012], [-0.025, 0.055, 0.0], PLASTIC);
    block([-0.052, 0.033, -0.1215], [-0.028, 0.052, -0.119], GLASS);
    // The lamp in front, and one for whoever holds it.
    let lamp = if runs { LAMP } else { rgb(0x5a1f1a) };
    block([0.017, -0.004, 0.073], [0.029, 0.008, 0.077], lamp);
    block([0.014, 0.004, -0.108], [0.028, 0.012, -0.104], lamp);
    let middle = vec2(0.0, -0.034);
    tube(m, pose, middle, 0.03, [0.075, 0.13], BLACK);
    tube(m, pose, middle, 0.036, [0.128, 0.145], rgb(0x25211f));
    disc(m, pose, middle, 0.027, 0.1455, GLASS);
    disc(
        m,
        pose,
        middle + vec2(0.009, 0.01),
        0.007,
        0.146,
        rgb(0xb9d3df),
    );
}

const SIDES: i32 = 16;

fn round(pose: &Pose, middle: Vec2, radius: f32, z: f32) -> Vec<Vec3> {
    let turns = (0..SIDES).map(|i| i as f32 / SIDES as f32 * std::f32::consts::TAU);
    let edge = turns.map(|turn| middle + Vec2::from_angle(turn) * radius);
    edge.map(|p| pose.point(p.extend(z))).collect()
}

fn disc(m: &mut Mesh, pose: &Pose, middle: Vec2, radius: f32, z: f32, colour: Colour) {
    m.polygon(&round(pose, middle, radius, z), Vec3::Y, colour);
}

/// Along the way it looks, closed at the front.
fn tube(m: &mut Mesh, pose: &Pose, middle: Vec2, radius: f32, z: [f32; 2], colour: Colour) {
    let [back, front] = z.map(|z| round(pose, middle, radius, z));
    for i in 0..SIDES as usize {
        let next = (i + 1) % SIDES as usize;
        let up = (i as f32 + 0.5) / SIDES as f32 * std::f32::consts::TAU;
        let side = [back[i], back[next], front[next], front[i]];
        m.polygon(&side, Vec3::Y, colour.lit(0.95 + 0.25 * up.sin()));
    }
    m.polygon(&front, Vec3::Y, colour.lit(1.2));
}

/// The picture on a photo, just in front of its paper.
pub fn on_photo(paper: &Quad) -> Quad {
    let normal = paper.down.cross(paper.across).normalize_or_zero();
    let (across, down) = (0.9, 0.73);
    Quad {
        centre: paper.centre - paper.down * 0.075 + normal * paper.across.length() * 0.004,
        across: paper.across * across,
        down: paper.down * down,
    }
}

/// What the picture's shape has to be to fill that.
pub const PICTURE: Vec2 = vec2(PHOTO.x * 0.9, PHOTO.y * 0.73);

/// The part of that which a picture of another shape takes up.
pub fn fitted(on: &Quad, shape: Vec2) -> Quad {
    let size = shape * (PICTURE / shape).min_element() / PICTURE;
    Quad {
        across: on.across * size.x,
        down: on.down * size.y,
        ..*on
    }
}

/// A photo's paper, with room for the picture.
pub fn photo(writer: &mut Writer, place: &str, date: &str) -> Pixmap {
    let size = PHOTO * 100.0;
    let mut c = Canvas::new(size);
    c.rect(Vec2::ZERO, size, PAPER.lit(0.9));
    c.rect(Vec2::splat(1.5), size - 3.0, PAPER);
    c.rect(
        size * vec2(0.05, 0.06),
        size * vec2(0.9, 0.73),
        rgb(0x24261f),
    );
    let line = letters(writer, date, 15.0, 110.0, None);
    let wide = line.width as f32 / Canvas::DENSITY;
    c.write(&line, vec2(size.x - 10.0, 212.0), 1.0, rgb(0x8f6a4a), PAPER);
    let line = letters(writer, place, 21.0, size.x - wide - 25.0, None);
    c.write(&line, vec2(8.0, 211.0), 0.0, INK, PAPER);
    c.pixels
}

/// A tape with its label.
pub fn tape(writer: &mut Writer, place: &str, date: &str, length: &str) -> Pixmap {
    let size = TAPE * 100.0;
    let mut c = Canvas::new(size);
    c.rect(Vec2::ZERO, size, BLACK);
    c.rect(Vec2::splat(2.0), size - 4.0, PLASTIC);
    c.round(vec2(18.0, 12.0), vec2(264.0, 82.0), 4.0, CREAM);
    c.rect(vec2(18.0, 20.0), vec2(264.0, 7.0), RED);
    let line = letters(writer, place, 24.0, 250.0, None);
    c.write(&line, vec2(20.0, 46.0), 0.0, INK, CREAM);
    let line = letters(writer, &format!("{date}, {length}"), 18.0, 250.0, None);
    c.write(&line, vec2(22.0, 75.0), 0.0, INK, CREAM);
    c.round(vec2(70.0, 104.0), vec2(160.0, 48.0), 6.0, BLACK);
    for x in [102.0, 198.0] {
        c.round(vec2(x - 17.0, 111.0), Vec2::splat(34.0), 17.0, WHITE);
        c.round(vec2(x - 7.0, 121.0), Vec2::splat(14.0), 7.0, PLASTIC);
    }
    c.pixels
}

/// What an old camcorder writes over its picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lettering {
    /// Seconds of tape so far, or none if it only stands by.
    pub runs: Option<u64>,
    /// The red dot blinks.
    pub lit: bool,
    /// Bars left in the battery, or none if there is only a pretend one.
    pub bars: Option<u8>,
    pub time: String,
    pub date: String,
}

/// Hours, minutes and seconds.
pub fn counter(seconds: u64) -> String {
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    format!("{hours}:{minutes:02}:{:02}", seconds % 60)
}

/// Bars left in a pretend battery: one less every half hour, but never none.
fn bars(seconds: u64) -> u8 {
    3 - (seconds / 1800).min(2) as u8
}

/// Flat shapes in the pixels of a picture.
struct Screen<'a> {
    m: &'a mut Mesh,
}

impl Screen<'_> {
    fn rect(&mut self, from: Vec2, size: Vec2, colour: Colour) {
        let to = from + size;
        let corners = [from, vec2(to.x, from.y), to, vec2(from.x, to.y)];
        let corners = corners.map(|at| at.extend(0.0));
        self.m.polygon(&corners, Vec3::Z, colour);
    }

    /// Bright ones, with a dark edge that keeps them readable on anything.
    fn rects(&mut self, rects: &[(Vec2, Vec2)], edge: f32, colour: Colour) {
        for (from, size) in rects {
            self.rect(*from - edge, *size + 2.0 * edge, Colour(BLACK.0, 0.85));
        }
        for (from, size) in rects {
            self.rect(*from, *size, colour);
        }
    }

    fn round(&mut self, middle: Vec2, radius: f32, colour: Colour) {
        let turns = (0..24).map(|i| i as f32 / 24.0 * std::f32::consts::TAU);
        let edge = turns.map(|turn| (middle + Vec2::from_angle(turn) * radius).extend(0.0));
        self.m.polygon(&edge.collect::<Vec<_>>(), Vec3::Z, colour);
    }

    /// Letters made of dots this large, from the top left. Says how wide they are.
    fn write(&mut self, text: &str, at: Vec2, dot: f32, colour: Colour) {
        let dots = dots::plain(text);
        let dots = dots.map(|(x, y)| (at + vec2(x as f32, y as f32) * dot, Vec2::splat(dot)));
        self.rects(&dots.collect::<Vec<_>>(), (dot * 0.4).max(1.0), colour);
    }
}

fn wide(text: &str, dot: f32) -> f32 {
    (text.chars().count() * dots::ACROSS - 1) as f32 * dot
}

/// How large the dots of the lettering are in a picture of this size.
fn dot(size: Vec2) -> f32 {
    (size.min_element() / 200.0).round().max(1.0)
}

/// All of it, over a picture of this size.
pub fn lettering(m: &mut Mesh, size: Vec2, says: &Lettering) {
    let dot = dot(size);
    let mut s = Screen { m };
    let margin = (size * 0.075).round();
    let (line, long) = (dot, dot * 12.0);
    let mut corners = Vec::new();
    for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let at = margin * 0.8 + vec2(x, y) * (size - margin * 1.6);
        let back = vec2(x, y);
        corners.push((at - vec2(long, line) * back, vec2(long, line)));
        corners.push((at - vec2(line, long) * back, vec2(line, long)));
    }
    s.rects(&corners, dot * 0.4, WHITE);

    let high = 7.0 * dot;
    let (left, right) = (margin.x + 2.0 * dot, size.x - margin.x - 2.0 * dot);
    let top = margin.y + 2.0 * dot;
    if says.runs.is_some() {
        let middle = vec2(left + high / 2.0, top + high / 2.0);
        if says.lit {
            s.round(middle, high * 0.56, BLACK);
            s.round(middle, high * 0.44, LAMP);
        }
        s.write("REC", vec2(left + high + 4.0 * dot, top), dot, WHITE);
    } else {
        s.write("STBY", vec2(left, top), dot, WHITE);
    }
    let middle = ((size.x - wide("SP", dot)) / 2.0).round();
    s.write("SP", vec2(middle, top), dot, WHITE);

    let seconds = says.runs.unwrap_or(0);
    let battery = vec2(right - 17.0 * dot, top - dot);
    let (w, h) = (15.0 * dot, 9.0 * dot);
    let case = [
        (battery, vec2(w, dot)),
        (battery + vec2(0.0, h - dot), vec2(w, dot)),
        (battery, vec2(dot, h)),
        (battery + vec2(w - dot, 0.0), vec2(dot, h)),
        (battery + vec2(w, 3.0 * dot), vec2(dot, 3.0 * dot)),
    ];
    let charge = says.bars.unwrap_or_else(|| bars(seconds));
    // An empty one blinks along with the dot.
    let shown = charge > 0 || says.runs.is_none() || says.lit;
    let bars = (0..charge).map(|i| {
        let at = battery + vec2(2.0 + 4.0 * i as f32, 2.0) * dot;
        (at, vec2(3.0, 5.0) * dot)
    });
    s.rects(
        &(case.into_iter().filter(|_| shown))
            .chain(bars)
            .collect::<Vec<_>>(),
        dot * 0.4,
        WHITE,
    );
    let count = counter(seconds);
    let at = vec2(battery.x - 5.0 * dot - wide(&count, dot), top);
    s.write(&count, at, dot, WHITE);

    let bottom = size.y - margin.y - 2.0 * dot - high;
    s.write(&says.date, vec2(left, bottom), dot, WHITE);
    s.write(&says.time, vec2(left, bottom - 10.0 * dot), dot, WHITE);
}

/// The lines in the camera's finder.
pub fn frame_lines(m: &mut Mesh, size: Vec2) {
    let mut s = Screen { m };
    let line = (size.min_element() / 220.0).round().max(1.0);
    let bright = Colour(0xfff6df, 0.9);
    let inset = (size * vec2(0.1, 0.13)).round();
    let long = (size.min_element() * 0.08).round();
    for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let back = vec2(x, y);
        let at = inset + back * (size - 2.0 * inset);
        s.rect(at - vec2(long, line) * back, vec2(long, line), bright);
        s.rect(at - vec2(line, long) * back, vec2(line, long), bright);
    }
    let radius = size.min_element() * 0.035;
    ring(s.m, size / 2.0, radius, radius + line, bright);
}

fn ring(m: &mut Mesh, middle: Vec2, inner: f32, outer: f32, colour: Colour) {
    const SIDES: i32 = 40;
    let at = |i: i32, r: f32| {
        let turn = i as f32 / SIDES as f32 * std::f32::consts::TAU;
        (middle + Vec2::from_angle(turn) * r).extend(0.0)
    };
    for i in 0..SIDES {
        let part = [
            at(i, inner),
            at(i, outer),
            at(i + 1, outer),
            at(i + 1, inner),
        ];
        m.polygon(&part, Vec3::Z, colour);
    }
}

/// The dark around the eyepiece. It closes in as you raise it: `near` runs from
/// 0 to 1.
pub fn eyepiece(m: &mut Mesh, size: Vec2, near: f32) {
    if near <= 0.0 {
        return;
    }
    let open = 1.0 + 1.2 * (1.0 - near) * (1.0 - near);
    let half = (size / 2.0 - size.min_element() * 0.035) * open;
    let radius = size.min_element() * 0.09 * open;
    let mut edge = Vec::new();
    for (i, (x, y)) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
        .into_iter()
        .enumerate()
    {
        let centre = (half - radius) * vec2(x, y);
        edge.extend((0..=10).map(|step| {
            let turn = (i as f32 + step as f32 / 10.0) * std::f32::consts::FRAC_PI_2;
            centre + Vec2::from_angle(turn) * radius
        }));
    }
    let at = |p: Vec2| (size / 2.0 + p).extend(0.0);
    for i in 0..edge.len() {
        let (a, b) = (edge[i], edge[(i + 1) % edge.len()]);
        let ring = [at(a), at(a * 4.0), at(b * 4.0), at(b)];
        m.polygon(&ring, Vec3::Z, RUBBER);
    }
}

/// The shutter, for a moment.
pub fn dark(m: &mut Mesh, size: Vec2) {
    Screen { m }.rect(Vec2::ZERO, size, RUBBER);
}

/// That a tape runs, at the top left of the screen.
pub fn running(m: &mut Mesh, size: Vec2, seconds: u64, lit: bool) {
    let dot = (size.min_element() / 260.0).round().max(1.0);
    let count = counter(seconds);
    let from = Vec2::splat(6.0 * dot);
    let mut s = Screen { m };
    let paper = vec2(wide(&count, dot) + 21.0 * dot, 15.0 * dot);
    s.rect(from, paper, INK);
    let lamp = if lit { LAMP } else { rgb(0x7a2f22) };
    s.round(from + vec2(8.0, 7.5) * dot, 3.6 * dot, lamp);
    let at = from + vec2(16.0, 4.0) * dot;
    for (x, y) in dots::plain(&count) {
        s.rect(at + vec2(x as f32, y as f32) * dot, Vec2::splat(dot), CREAM);
    }
}

/// The dresser's empty place for one, seen when you aim at it.
pub fn shadow(m: &mut Mesh, low: Vec3, high: Vec3) {
    let y = low.y + 0.002;
    let corners = [
        vec3(low.x, y, low.z),
        vec3(high.x, y, low.z),
        vec3(high.x, y, high.z),
        vec3(low.x, y, high.z),
    ];
    m.polygon(&corners, Vec3::Y, Colour(0x3c1e0f, 0.22));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_counts_like_an_old_camcorder() {
        assert_eq!(counter(87), "0:01:27");
        assert_eq!(counter(3 * 3600 + 5), "3:00:05");
        let left = [0, 1799, 1800, 3600, 100_000].map(bars);
        assert_eq!(left, [3, 3, 2, 1, 1]);
    }

    #[test]
    fn an_empty_battery_blinks_while_a_tape_runs() {
        let shapes = |bars, runs, lit| {
            let mut m = Mesh::default();
            let says = Lettering {
                runs,
                lit,
                bars,
                time: String::new(),
                date: String::new(),
            };
            lettering(&mut m, vec2(320.0, 200.0), &says);
            m.vertices.len()
        };
        let still = |bars| shapes(Some(bars), None, false);
        assert!(still(0) < still(1) && still(2) < still(3));
        assert_eq!(still(3), shapes(None, None, false));
        // The dot is all that blinks otherwise.
        let blinks = |bars| shapes(Some(bars), Some(5), true) - shapes(Some(bars), Some(5), false);
        assert!(blinks(0) > blinks(1));
        assert_eq!(blinks(1), blinks(3));
    }

    #[test]
    fn the_lettering_fits_any_picture() {
        let says = Lettering {
            runs: Some(36_000),
            lit: true,
            bars: None,
            time: "PM 12:17".into(),
            date: "DEC. 31 2026".into(),
        };
        for size in [
            vec2(320.0, 200.0),
            vec2(1920.0, 1080.0),
            vec2(600.0, 1080.0),
        ] {
            let mut m = Mesh::default();
            lettering(&mut m, size, &says);
            for vertex in &m.vertices {
                let at = vertex.at.truncate();
                assert!(at.cmpge(Vec2::ZERO).all() && at.cmple(size).all(), "{at}");
            }
        }
    }
}
