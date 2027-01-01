//! What flies out of the real window, and the two halves of that.

use super::{
    Print, coffee,
    cozy::{CREAM, FRAME},
    light::Light,
    mesh::{Colour, Mesh, rgb},
    rolodex::Face,
};
use defenestrate_world::{
    carry::{Make, Solid},
    coffee::MUG,
    room::{Place, Quad},
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::TAU;

const PLYWOOD: Colour = rgb(0xc99a68);
const BATTEN: Colour = rgb(0xa5734a);
const WIRE: Colour = rgb(0x4f4f55);
const BRASS: Colour = rgb(0xf4c04e);
const PAPER: Colour = rgb(0xf3ead6);
const BLACK: Colour = rgb(0x3a3f46);
const PLASTIC: Colour = rgb(0x3a3230);
const LID: Colour = rgb(0x4a403d);
const HUB: Colour = rgb(0xf3e6c8);
const PANE: Colour = Colour(0xcfeaf5, 0.28);

/// Something in the air, and what is on its front.
#[derive(Debug, PartialEq)]
pub struct Flyer {
    pub solid: Solid,
    pub front: Front,
}

#[derive(Debug, PartialEq)]
pub enum Front {
    Window(Option<glow::Texture>),
    Face(Face),
    Keepsake(Face, Option<Print>),
    /// It has nothing but sides.
    Mug,
}

impl Front {
    pub fn face(&self) -> Option<&Face> {
        match self {
            Front::Window(_) | Front::Mug => None,
            Front::Face(face) | Front::Keepsake(face, _) => Some(face),
        }
    }

    /// What the light leaves of its colours. A window shines by itself, out in the
    /// dark too.
    pub fn light(&self, light: Light, outdoors: f32) -> Vec3 {
        let inside = light.on(false);
        match self {
            Front::Window(_) | Front::Face(_) | Front::Mug => inside,
            Front::Keepsake(..) => inside.lerp(light.outdoors(Vec3::ONE), outdoors),
        }
    }
}

/// Shapes in terms of a thing's own: right, up and out of its front, from the middle
/// of that.
struct Shaper<'a> {
    m: &'a mut Mesh,
    at: Vec3,
    axes: [Vec3; 3],
    light: Light,
    /// How much its sides differ, from 0 as on a wall to 1. So near to each other, the
    /// room's light is too even to tell them apart.
    contrast: f32,
    outdoors: f32,
}

impl Shaper<'_> {
    fn point(&self, at: Vec3) -> Vec3 {
        let [x, y, z] = self.axes;
        self.at + x * at.x + y * at.y + z * at.z
    }

    fn polygon(&mut self, corners: &[Vec3], normal: Vec3, colour: Colour) {
        let [x, y, z] = self.axes;
        let normal = x * normal.x + y * normal.y + z * normal.z;
        let facing = normal.dot(vec3(-0.35, 0.8, 0.5).normalize());
        let (even, strong) = (0.96 + 0.07 * facing, 0.84 + 0.24 * facing);
        let shade = even + (strong - even) * self.contrast;
        let corners: Vec<_> = corners.iter().map(|at| self.point(*at)).collect();
        let from = self.m.vertices.len();
        self.m.polygon(&corners, normal, colour);
        let day = (colour.rgb() * shade).min(Vec3::ONE);
        let inside = day * self.light.on(true);
        let seen = inside.lerp(self.light.outdoors(day), self.outdoors);
        for vertex in &mut self.m.vertices[from..] {
            vertex.colour = [seen.x, seen.y, seen.z, colour.1];
        }
    }

    fn block(&mut self, a: Vec3, b: Vec3, colour: Colour) {
        let (middle, half) = ((a + b) / 2.0, (b - a) / 2.0);
        for (out, u, v) in [
            (Vec3::X, Vec3::Y, Vec3::Z),
            (Vec3::Y, Vec3::X, Vec3::Z),
            (Vec3::Z, Vec3::X, Vec3::Y),
        ] {
            for side in [out, -out] {
                let corners = [-u - v, u - v, u + v, v - u].map(|at| middle + (side + at) * half);
                self.polygon(&corners, side, colour);
            }
        }
    }

    /// Flat on its back, `z` being how far behind its front.
    fn behind(&mut self, corners: &[Vec2], z: f32, colour: Colour) {
        let corners: Vec<_> = corners.iter().map(|at| at.extend(z)).collect();
        self.polygon(&corners, Vec3::NEG_Z, colour);
    }
}

/// All of it but the picture.
pub fn body(m: &mut Mesh, solid: &Solid, light: Light) {
    let Quad {
        centre,
        across,
        down,
    } = solid.quad;
    let half = vec2(across.length(), down.length()) / 2.0;
    let mut s = Shaper {
        m,
        at: centre,
        axes: [
            across.normalize_or_zero(),
            -down.normalize_or_zero(),
            down.cross(across).normalize_or_zero(),
        ],
        light,
        contrast: solid.loose,
        outdoors: solid.outdoors,
    };
    let depth = solid.build.depth;
    match solid.build.make {
        Make::Framed => frame(&mut s, half, solid.build.edge, depth / 2.0),
        Make::Paper => {
            s.block((-half).extend(-depth), half.extend(-0.002), PAPER);
            let black = half * 0.93;
            s.behind(&rectangle(-black, black), -depth - 0.003, BLACK);
        }
        Make::Mug => {
            let (radius, _, high) = MUG;
            // It is as large as its front says.
            let size = half / vec2(radius, high / 2.0);
            let size = vec3(size.x, size.y, depth / (2.0 * radius));
            coffee::mug(
                &mut |corners, faces, colour| {
                    let own = |at: &Vec3| vec3(at.x, at.y, -at.z - radius) * size;
                    let corners: Vec<_> = corners.iter().map(own).collect();
                    s.polygon(&corners, vec3(faces.x, faces.y, -faces.z), colour);
                },
                None,
            );
        }
        Make::Box => {
            s.block((-half).extend(-depth), half.extend(-0.002), PLASTIC);
            let lid = half * vec2(0.8, 0.75);
            s.behind(&rectangle(-lid, lid), -depth - 0.003, LID);
            for side in [-0.4, 0.4] {
                let hub: [Vec2; 12] = std::array::from_fn(|i| {
                    let turn = Vec2::from_angle(i as f32 / 12.0 * TAU);
                    vec2(side * half.x, 0.0) + turn * half.y * 0.32
                });
                s.behind(&hub, -depth - 0.006, HUB);
            }
        }
    }
}

fn rectangle(a: Vec2, b: Vec2) -> [Vec2; 4] {
    [a, vec2(b.x, a.y), b, vec2(a.x, b.y)]
}

/// A wooden frame around a picture of this half size, standing out `thick` before and
/// behind it, with what it hung by on its back.
fn frame(s: &mut Shaper, half: Vec2, edge: f32, thick: f32) {
    let Vec2 { x: w, y: h } = half;
    let out = half + edge;
    for (a, b) in [
        (vec2(-out.x, h), out),
        (-out, vec2(out.x, -h)),
        (vec2(-out.x, -h), vec2(-w, h)),
        (vec2(w, -h), vec2(out.x, h)),
    ] {
        s.block(a.extend(-thick), b.extend(thick), FRAME);
    }
    // What is flat in your hands is so close to you that two things behind its picture
    // could not be told apart.
    let board = -(thick * 0.35).max(edge * 0.1);
    s.block(
        (-half).extend(board - thick * 0.1),
        half.extend(board),
        PLYWOOD,
    );
    if thick < edge * 0.2 {
        return;
    }
    let batten = vec2(w * 0.05, h);
    s.block(
        (-batten).extend(-thick * 0.8),
        batten.extend(board - thick * 0.1),
        BATTEN,
    );
    let high = h * 0.42;
    let wire = [
        (-1.0, 0.0),
        (-0.5, 0.16),
        (0.0, 0.21),
        (0.5, 0.16),
        (1.0, 0.0),
    ]
    .map(|(x, slack)| vec2(x * w, high - slack * h));
    let up = Vec2::Y * (w * 0.008);
    for ends in wire.windows(2) {
        let (a, b) = (ends[0], ends[1]);
        s.behind(&[a - up, b - up, b + up, a + up], -thick * 0.92, WIRE);
    }
    for side in [-1.0, 1.0] {
        let eye = vec2(w * 0.02, h * 0.05);
        let at = vec2(side * (w - eye.x), high);
        s.block(
            (at - eye).extend(-thick * 0.97),
            (at + eye).extend(-thick * 0.7),
            BRASS,
        );
    }
}

/// A light somewhere behind you that the glass over a window mirrors: two pale bands,
/// which slide over it as it turns.
pub fn glint(m: &mut Mesh, solid: &Solid, eye: Vec3) {
    if solid.build.make != Make::Framed {
        return;
    }
    let Quad {
        centre,
        across,
        down,
    } = solid.quad;
    let (x, y) = (across.normalize_or_zero(), -down.normalize_or_zero());
    let normal = x.cross(y);
    let to_eye = (eye - centre).normalize_or_zero();
    let halfway = (to_eye + vec3(-0.5, 0.75, 0.55).normalize()).normalize_or_zero();
    let straight = halfway.dot(normal);
    if to_eye.dot(normal) <= 0.0 || straight <= 0.25 {
        return;
    }
    let half = vec2(across.length(), down.length()) / 2.0;
    let (aside, above) = (halfway.dot(x) / straight, halfway.dot(y) / straight);
    let at = half.x * (-2.2 * aside + 1.8 * (above - 0.55));
    for (off, wide, strength) in [(0.0, 0.16, 0.3), (0.28, 0.056, 0.22)] {
        let middle = at + off * half.x;
        let (wide, slant) = (wide * half.x, 0.45 * half.y);
        let band = [
            vec2(middle - wide - slant, -half.y),
            vec2(middle + wide - slant, -half.y),
            vec2(middle + wide + slant, half.y),
            vec2(middle - wide + slant, half.y),
        ];
        let band = cut(&cut(&band, half.x, 1.0), half.x, -1.0);
        if band.len() > 2 {
            let corners: Vec<_> = band
                .iter()
                .map(|at| centre + x * at.x + y * at.y + normal * 0.006)
                .collect();
            m.polygon(&corners, normal, Colour(0xffffff, strength * solid.loose));
        }
    }
}

/// What of a convex polygon is within `most` of the middle on this side.
fn cut(corners: &[Vec2], most: f32, side: f32) -> Vec<Vec2> {
    let mut left = Vec::new();
    for (i, a) in corners.iter().enumerate() {
        let b = corners[(i + 1) % corners.len()];
        let (from, to) = (side * a.x, side * b.x);
        if from <= most {
            left.push(*a);
        }
        if (from <= most) != (to <= most) {
            left.push(a.lerp(b, (most - from) / (to - from)));
        }
    }
    left
}

/// The two halves of a room's window, swung out this far: from 0, shut, to 1. Shut they
/// are only the cross of bars between its panes.
pub fn sashes(m: &mut Mesh, window: &Place, open: f32, light: Light) {
    const BAR: f32 = 0.06;
    const DEEP: f32 = 0.05;
    const RIM: f32 = 0.045;
    /// How far they turn, in radians.
    const SWING: f32 = 2.0;
    let (w, h) = (window.size.x / 2.0, window.size.y / 2.0);
    let rim = RIM * (open * 5.0).min(1.0);
    let mut panes = Vec::new();
    for side in [-1.0, 1.0] {
        let turned = Place {
            angle: window.angle - side * SWING * open,
            ..*window
        };
        // From its hinge to the middle, as the window is shut.
        let along = -side * turned.right();
        let mut s = Shaper {
            m: &mut *m,
            at: window.centre + window.right() * side * w,
            axes: [along, Vec3::Y, turned.normal()],
            light,
            contrast: 0.0,
            outdoors: 0.9 * open,
        };
        let mut bar = |from: Vec2, to: Vec2| {
            s.block(from.extend(0.0), to.extend(DEEP), CREAM);
        };
        bar(vec2(w - BAR / 2.0, -h), vec2(w, h));
        bar(vec2(0.0, -BAR / 2.0), vec2(w, BAR / 2.0));
        if rim > 0.0 {
            bar(vec2(0.0, -h), vec2(rim, h));
            bar(vec2(0.0, -h), vec2(w, rim - h));
            bar(vec2(0.0, h - rim), vec2(w, h));
            let pane = [vec2(0.0, -h), vec2(w, -h), vec2(w, h), vec2(0.0, h)];
            panes.push(pane.map(|at| s.point(at.extend(DEEP / 2.0))));
        }
    }
    // What is see-through last.
    let glass = light
        .outdoors(PANE.rgb())
        .lerp(PANE.rgb(), 1.0 - light.night);
    let strength = PANE.1 * (open * 5.0).min(1.0);
    for pane in panes {
        let from = m.vertices.len();
        m.polygon(&pane, Vec3::Y, PANE);
        for vertex in &mut m.vertices[from..] {
            vertex.colour = [glass.x, glass.y, glass.z, strength];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn bands_are_cut_off_at_the_edge_of_the_glass() {
        let band = [
            vec2(0.5, -1.0),
            vec2(1.5, -1.0),
            vec2(2.5, 1.0),
            vec2(1.5, 1.0),
        ];
        let left = cut(&band, 1.0, 1.0);
        assert_eq!(left.len(), 3);
        assert!(left.iter().all(|at| at.x <= 1.0));
        assert!(cut(&band, 0.4, 1.0).is_empty());
        assert_eq!(cut(&band, 1.0, -1.0), band);
    }

    #[test]
    fn a_window_that_is_shut_fills_its_hole_and_no_more() {
        let window = Place {
            centre: vec3(5.0, 1.75, -2.25),
            angle: -FRAC_PI_2,
            size: vec2(2.5, 1.9),
        };
        for open in [0.0, 1.0] {
            let mut m = Mesh::default();
            sashes(&mut m, &window, open, Light::DAY);
            let far = |v: &super::super::mesh::Vertex| v.at.x - 5.0;
            let (least, most) = m
                .vertices
                .iter()
                .map(far)
                .fold((f32::MAX, f32::MIN), |(least, most), x| {
                    (least.min(x), most.max(x))
                });
            if open == 0.0 {
                assert!((-0.051..-0.049).contains(&least) && most < 1e-4);
            } else {
                assert!(most > 1.0, "they swing out, not in: {most}");
            }
        }
    }
}
