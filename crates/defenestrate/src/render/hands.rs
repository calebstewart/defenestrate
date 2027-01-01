//! What you hold, and the bag you keep it in.

use super::{
    cozy::{CREAM, FRAME, HIGHLIGHT},
    mesh::{Colour, Mesh, rgb},
};
use defenestrate_world::{
    bag::{Bag, Corner, SIZE, WIDE},
    room::Quad,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::FRAC_PI_2;

const TERRACOTTA: Colour = rgb(0xc4523a);
const BEZEL: Colour = rgb(0x33302c);
/// The screen before there is anything on it.
const DARK: Colour = rgb(0x1b1a1e);
/// How far the tablet's case sticks out around its screen, and how thick it is,
/// if that is this wide.
const BROAD: f32 = 660.0;
const CASE: f32 = 24.0;
const THICK: f32 = 26.0;

const LEATHER: Colour = rgb(0x8a5636);
const LINING: Colour = rgb(0x6b4630);
const STITCHES: Colour = rgb(0xe0b98a);

/// A screen, and the plane it is in.
struct Slate {
    centre: Vec3,
    /// As long as one part in `BROAD` of its width.
    right: Vec3,
    down: Vec3,
    out: Vec3,
    half: Vec2,
}

impl Slate {
    fn new(screen: &Quad, pixels: Vec2) -> Slate {
        let pixels = pixels * (BROAD / pixels.x);
        let right = screen.across / pixels.x;
        let normal = screen.down.cross(screen.across).normalize_or(Vec3::Y);
        Slate {
            centre: screen.centre,
            right,
            down: screen.down / pixels.y,
            out: normal * right.length(),
            half: pixels / 2.0,
        }
    }

    fn at(&self, p: Vec2, out: f32) -> Vec3 {
        self.centre + self.right * p.x + self.down * p.y + self.out * out
    }

    /// A rectangle with round corners.
    fn round(&self, middle: Vec2, half: Vec2, radius: f32, out: f32) -> Vec<Vec3> {
        const STEPS: i32 = 6;
        let corners = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
        let corners = corners.into_iter().enumerate();
        corners
            .flat_map(|(i, (x, y))| {
                let centre = middle + (half - radius) * vec2(x, y);
                (0..=STEPS).map(move |step| {
                    let angle = (i as f32 + step as f32 / STEPS as f32) * FRAC_PI_2;
                    centre + Vec2::from_angle(angle) * radius
                })
            })
            .map(|p| self.at(p, out))
            .collect()
    }
}

/// The tablet around its screen, which is `dark` if there is nothing on it.
pub fn tablet(m: &mut Mesh, screen: &Quad, pixels: Vec2, dark: bool) {
    let slate = Slate::new(screen, pixels);
    let case = slate.half + CASE;
    let front = slate.round(Vec2::ZERO, case, CASE, -3.0);
    let back = slate.round(Vec2::ZERO, case, CASE, -3.0 - THICK);
    for i in 0..front.len() {
        let next = (i + 1) % front.len();
        let side = [front[i], front[next], back[next], back[i]];
        m.polygon(&side, Vec3::Y, CREAM.lit(0.8));
    }
    m.polygon(&back, Vec3::Y, CREAM.lit(0.7));
    m.polygon(&front, Vec3::Y, CREAM);
    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        const BUMPER: f32 = 28.0;
        let middle = (case - BUMPER) * vec2(x, y);
        let bumper = slate.round(middle, Vec2::splat(BUMPER), CASE, -2.0);
        m.polygon(&bumper, Vec3::Y, TERRACOTTA);
    }
    let bezel = slate.round(Vec2::ZERO, slate.half + CASE / 2.0, 10.0, -1.0);
    m.polygon(&bezel, Vec3::Y, BEZEL);
    if dark {
        let glass = slate.round(Vec2::ZERO, slate.half, 0.0, 0.0);
        m.polygon(&glass, Vec3::Y, DARK);
    }
}

/// A line around the tablet that says it has the keyboard.
pub fn typing(m: &mut Mesh, screen: &Quad, pixels: Vec2) {
    const LINE: f32 = 4.0;
    let slate = Slate::new(screen, pixels);
    let half = slate.half + CASE + LINE;
    // Behind the front of the case, so that only its edge shows.
    let line = slate.round(Vec2::ZERO, half, CASE + LINE, -4.0);
    m.polygon(&line, Vec3::Y, HIGHLIGHT);
}

/// The same around a window you hold up, which has a frame this wide.
pub fn typing_in(m: &mut Mesh, window: &Quad, edge: f32) {
    let line = edge * 1.45;
    let normal = window.down.cross(window.across).normalize_or(Vec3::Y);
    let across = window.across / 2.0 + window.across.normalize_or_zero() * line;
    let down = window.down / 2.0 + window.down.normalize_or_zero() * line;
    // Behind the frame, so that only its edge shows.
    let c = window.centre - normal * edge * 0.2;
    let corners = [
        c - across - down,
        c + across - down,
        c + across + down,
        c - across + down,
    ];
    m.polygon(&corners, Vec3::Y, HIGHLIGHT);
}

/// Around what you point at.
pub fn outline(m: &mut Mesh, around: &Quad) {
    let normal = around.down.cross(around.across).normalize_or(Vec3::Y);
    let long = around.across.length();
    let (edge, line) = (long * 0.09, long * 0.022);
    let (x, y) = (around.across.normalize(), around.down.normalize());
    let half = vec2(long, around.down.length()) / 2.0 + edge;
    let at = |p: Vec2| around.centre + normal * long * 0.06 + x * p.x + y * p.y;
    for (along, across, length, away) in [
        (Vec2::X, Vec2::Y, half.x, half.y),
        (Vec2::Y, Vec2::X, half.y, half.x),
    ] {
        for side in [-away, away] {
            let (a, b) = (
                along * -(length + line / 2.0),
                along * (length + line / 2.0),
            );
            let (near, far) = (across * (side - line / 2.0), across * (side + line / 2.0));
            let bar = [at(a + near), at(b + near), at(b + far), at(a + far)];
            m.polygon(&bar, Vec3::Y, HIGHLIGHT);
        }
    }
}

/// An open leather bag, its flap thrown back.
pub fn bag(m: &mut Mesh, bag: &Bag) {
    let (x, z, top) = (SIZE.x / 2.0, SIZE.z / 2.0, SIZE.y);
    const WALL: f32 = 0.03;
    // It bulges towards the top.
    const BULGE: f32 = 0.03;
    let mut face = |corners: [Vec3; 4], colour: Colour| {
        m.polygon(&corners.map(|c| bag.point(c)), Vec3::Y, colour);
    };
    let ring = |y: f32, by: f32| {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(a, b)| vec3(a * (x + by), y, b * (z + by)))
    };
    face(ring(0.0, 0.0), LINING.lit(0.8));
    let inner = [ring(0.0, 0.0), ring(top, BULGE)];
    let outer = [ring(-0.02, WALL), ring(top, BULGE + WALL)];
    // Towards you, to the right, away and to the left.
    for (i, light) in [1.1, 0.8, 1.0, 0.92].into_iter().enumerate() {
        let next = (i + 1) % 4;
        let wall = |[low, high]: [[Vec3; 4]; 2]| [low[i], low[next], high[next], high[i]];
        face(wall(inner), LINING.lit(light));
        face(wall(outer), LEATHER.lit(light));
        face(wall([inner[1], outer[1]]), LEATHER.lit(1.25));
        // Stitches just inside the rim.
        let (from, to) = (inner[1][i], inner[1][next]);
        let along = (to - from).normalize();
        let inwards = -vec3((from + to).x, 0.0, (from + to).z).normalize_or_zero() * 0.004;
        let mut at = 0.03;
        while at < from.distance(to) - 0.03 {
            let a = from + along * at + inwards - Vec3::Y * 0.028;
            let (long, high) = (along * 0.028, Vec3::Y * 0.008);
            face([a, a + long, a + long + high, a + high], STITCHES);
            at += 0.05;
        }
    }
    let back = z + BULGE + WALL;
    face(
        [
            vec3(-x, top, back - WALL),
            vec3(x, top, back - WALL),
            vec3(x - 0.05, top - 0.1, back + 0.13),
            vec3(-x + 0.05, top - 0.1, back + 0.13),
        ],
        FRAME.lit(1.15),
    );
    // The strap goes up to your shoulder on either side.
    for side in [-1.0, 1.0] {
        let foot = vec3(side * (x + BULGE), top - 0.06, 0.0);
        let end = foot + vec3(side * 0.4, 0.2, -0.5);
        let wide = Vec3::Z * 0.045;
        face(
            [foot - wide, foot + wide, end + wide, end - wide],
            LEATHER.lit(0.75),
        );
    }
}

/// The top of the bag in the corner of the picture, for windows to stick out
/// of.
pub fn corner(m: &mut Mesh, corner: &Corner) {
    let mut face = |corners: [Vec3; 4], colour: Colour| m.polygon(&corners, Vec3::Y, colour);
    let (front, back) = (|x, y| corner.front(x, y), |x, y| corner.back(x, y));
    // Far below the picture, however high it is raised.
    const DEEP: f32 = -400.0;
    let strap = [
        back(-20.0, 0.0),
        back(14.0, 62.0),
        back(42.0, 62.0),
        back(34.0, 0.0),
    ];
    face(strap, LEATHER.lit(0.75));
    let inside = [
        back(-20.0, 8.0),
        back(WIDE - 14.0, 8.0),
        back(WIDE - 14.0, DEEP),
        back(-20.0, DEEP),
    ];
    face(inside, LINING.lit(0.7));
    let side = [
        front(-20.0, -4.0),
        front(WIDE - 4.0, -4.0),
        front(WIDE - 30.0, DEEP),
        front(-20.0, DEEP),
    ];
    face(side, LEATHER);
    let near = |x, y| front(x, y) + (front(0.0, 0.0) - back(0.0, 0.0)) * 0.03;
    let rim = [
        near(-20.0, 0.0),
        near(WIDE, 0.0),
        near(WIDE - 2.0, -12.0),
        near(-20.0, -12.0),
    ];
    face(rim, LEATHER.lit(1.25));
    let mut x = 4.0;
    while x < WIDE - 20.0 {
        face(
            [
                near(x, -20.0),
                near(x + 13.0, -20.0),
                near(x + 13.0, -23.0),
                near(x, -23.0),
            ],
            STITCHES,
        );
        x += 23.0;
    }
}
