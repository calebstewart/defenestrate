//! The boom mic: a grey foam windscreen on a pole, the ring that lights up while nobody
//! can hear you, and the paper tag with who could.

use super::{
    Scene, cozy,
    light::Light,
    mesh::{Colour, Mesh, rgb},
    rolodex::{Canvas, Face, letters},
    text::{Text, Writer},
};
use defenestrate_world::{
    boom::{NOSE, POLE, Sight},
    room::Quad,
};
use glam::{Mat4, Vec2, Vec3, vec2, vec3};
use glow::HasContext;
use resvg::tiny_skia::Pixmap;
use std::f32::consts::TAU;

const FOAM: [Colour; 3] = [rgb(0x27252a), rgb(0x3a383d), rgb(0x56535b)];
const METAL: [Colour; 3] = [rgb(0x2f2d33), rgb(0x45434b), rgb(0x5a5761)];
const SILVER: [Colour; 3] = [rgb(0x6c7074), rgb(0x8b8f94), rgb(0xb9bdc2)];
const MOUNT: [Colour; 3] = [rgb(0x923b29), rgb(0xc4523a), rgb(0xd66a50)];
const RING_OFF: [Colour; 3] = [rgb(0x371f1b), rgb(0x4a2c27), rgb(0x5d3a33)];
const RING_ON: [Colour; 3] = [rgb(0xff3b2f), rgb(0xff3b2f), rgb(0xff6a58)];
const PAPER: Colour = rgb(0xfffaf0);
const INK: Colour = rgb(0x4a3324);
const EDGE: Colour = rgb(0xb49a76);
const MUTED: Colour = rgb(0xc9382b);
const STRING: Colour = rgb(0xe6d9bd);

/// All of it, as you see it now.
#[derive(Debug, PartialEq)]
pub struct Boom {
    pub sight: Sight,
    /// Nobody can hear you.
    pub muted: bool,
    /// You look at it, and a click will do something.
    pub aimed: bool,
    /// What the tag says, if it shows.
    pub tag: Option<String>,
    /// How much of the light is left, from 0 to 1.
    pub dim: f32,
}

impl Boom {
    pub fn face(&self) -> Option<Face> {
        let says = self.tag.clone()?;
        Some(Face::Listening {
            says,
            muted: self.muted,
            high: (21.0 * self.sight.scale()).max(13.0).round() as u16,
        })
    }
}

/// Its tag. `high` is the height of its letters in pixels of the screen.
pub fn tag(writer: &mut Writer, says: &str, muted: bool, high: u16) -> Pixmap {
    let high = f32::from(high);
    let wide = high * 15.0;
    // A canvas has more pixels than units.
    let unit = 1.0 / Canvas::DENSITY;
    let line = letters(writer, says, high * unit, wide * unit, None);
    let row = (high * 1.5).round();
    let least = if muted { high * 6.0 } else { high * 3.0 };
    let size = vec2(
        (line.width as f32 + high * 0.8).max(least).round(),
        row * if muted { 2.0 } else { 1.0 },
    );
    let mut tag = Canvas::new(size * unit);
    tag.rect(Vec2::ZERO, size * unit, EDGE);
    tag.rect(Vec2::splat(unit), (size - 2.0) * unit, PAPER);
    let middle = |row_number: f32| vec2(size.x / 2.0, row * (row_number + 0.5)) * unit;
    tag.write(&line, middle(0.0), 0.5, INK, PAPER);
    if muted {
        let from = vec2(0.0, row) * unit;
        tag.rect(from, vec2(size.x, row) * unit, MUTED);
        let word = writer.write(&Text::line("MUTED", (high * 0.9) as u16, size.x as u16));
        tag.write(&word, middle(1.0), 0.5, cozy::WHITE, MUTED);
    }
    tag.pixels
}

/// So near, the room's light is too even to tell its sides apart. This is from the upper
/// left.
fn shade(facing: Vec3, tones: &[Colour; 3]) -> Colour {
    let light = facing.dot(vec3(-0.45, 0.75, 0.48)) + 0.25;
    if light < 0.0 {
        tones[0].towards(tones[1], (1.0 + light).max(0.0) * 0.6)
    } else {
        tones[1].towards(tones[2], light.min(1.0))
    }
}

/// Something turned on a lathe: how thick it is at each point along its axis.
fn lathe(
    m: &mut Mesh,
    sight: &Sight,
    from: Vec3,
    axis: Vec3,
    profile: &[(f32, f32)],
    tones: &[Colour; 3],
) {
    const SIDES: usize = 14;
    let axis = axis.normalize();
    let side = axis.any_orthonormal_vector();
    let other = axis.cross(side);
    let out = |i: usize| {
        let (sin, cos) = (TAU * i as f32 / SIDES as f32).sin_cos();
        side * cos + other * sin
    };
    for pair in profile.windows(2) {
        let [(a, wide), (b, wider)] = [pair[0], pair[1]];
        for i in 0..SIDES {
            let at = |along: f32, radius: f32, i: usize| from + axis * along + out(i) * radius;
            let corners = [
                at(a, wide, i),
                at(a, wide, i + 1),
                at(b, wider, i + 1),
                at(b, wider, i),
            ];
            let around = (out(i) + out(i + 1)).normalize();
            let facing = (around * (b - a).abs() + axis * (wide - wider) * (b - a).signum())
                .normalize_or(around);
            let corners = corners.map(|corner| sight.point(corner));
            m.polygon(&corners, Vec3::Y, shade(facing, tones));
        }
    }
}

/// How long its windscreen is from the middle to an end, and how thick.
const FOAM_SIZE: Vec2 = vec2(50.0, 27.0);

/// What is lit like the room, and what shines by itself. `string` is where the tag
/// hangs.
fn body(sight: &Sight, muted: bool, aimed: bool, string: Option<Vec3>) -> (Mesh, Mesh) {
    let (mut m, mut shining) = (Mesh::default(), Mesh::default());
    let nose = NOSE.normalize();
    let foam: Vec<_> = (0..=8)
        .map(|i| {
            let (sin, cos) = (i as f32 / 8.0 * TAU / 2.0).sin_cos();
            // Blunt, and cut off flat at the back.
            (cos.max(-0.86) * FOAM_SIZE.x, sin.powf(0.7) * FOAM_SIZE.y)
        })
        .collect();
    lathe(&mut m, sight, Vec3::ZERO, nose, &foam, &FOAM);
    let back = |along: f32| -nose * along;
    let ring = [(-7.0, 0.0), (-7.0, 21.0), (7.0, 21.0), (7.0, 0.0)];
    if muted {
        lathe(&mut shining, sight, back(50.0), nose, &ring, &RING_ON);
        // Its glow.
        for (more, alpha) in [(13.0, 0.16), (6.0, 0.28)] {
            let halo = |i: usize| {
                let at = Vec2::from_angle(TAU * i as f32 / 24.0) * (22.0 + more);
                sight.point(back(50.0) + vec3(at.x * 0.72, at.y, 0.0))
            };
            let halo: [Vec3; 24] = std::array::from_fn(halo);
            shining.polygon(&halo, Vec3::Y, Colour(RING_ON[0].0, alpha));
        }
    } else {
        lathe(&mut m, sight, back(50.0), nose, &ring, &RING_OFF);
    }
    let tube = [(-50.0, 0.0), (-50.0, 11.0), (0.0, 11.0)];
    lathe(&mut m, sight, back(56.0), nose, &tube, &SILVER);
    let hinge = back(80.0);
    let mount = [(-11.0, 0.0), (-11.0, 17.0), (11.0, 17.0), (11.0, 0.0)];
    lathe(&mut m, sight, hinge, nose, &mount, &MOUNT);
    // Far beyond the picture, wherever it is in there.
    let pole = [(0.0, 7.5), (60.0, 7.5), (60.0, 6.0), (1700.0, 6.0)];
    lathe(&mut m, sight, hinge, POLE, &pole, &METAL);

    if let Some(to) = string {
        let from = sight.point(hinge + vec3(0.0, -12.0, 12.0));
        let thick = from.distance(sight.point(hinge + vec3(1.6, -12.0, 12.0)));
        m.bar(from, to, thick, STRING);
    }
    if aimed {
        const DASHES: usize = 22;
        for i in 0..DASHES {
            let at = |part: f32, out: f32| {
                let angle = TAU * (i as f32 + part) / DASHES as f32;
                let round = Vec2::from_angle(angle) * (vec2(78.0, 54.0) + out);
                sight.point(vec3(round.x, round.y, 20.0))
            };
            let dash = [at(0.0, 0.0), at(0.0, 5.0), at(0.55, 5.0), at(0.55, 0.0)];
            m.polygon(&dash, Vec3::Y, cozy::HIGHLIGHT);
        }
    }
    (m, shining)
}

impl Scene {
    /// Its tag's place, once that has been painted.
    fn tag_at(&self, boom: &Boom) -> Option<(Quad, Vec3, glow::Texture)> {
        let label = self.faces.get(&boom.face()?)?;
        let (quad, string) = boom.sight.tag(label.size);
        Some((quad, string, label.texture))
    }

    /// In front of everything that is drawn so far. Nothing is on its tag yet.
    pub(super) unsafe fn draw_boom(
        &mut self,
        gl: &glow::Context,
        view: &Mat4,
        boom: &Boom,
        light: Light,
    ) {
        let tag = self.tag_at(boom);
        let string = tag.map(|(_, string, _)| string);
        let (body, shining) = body(&boom.sight, boom.muted, boom.aimed, string);
        let mut paper = Mesh::default();
        if let Some((quad, ..)) = tag {
            let (x, y) = (quad.across / 2.0, quad.down / 2.0);
            let c = quad.centre;
            let corners = [c - x - y, c + x - y, c + x + y, c - x + y];
            paper.polygon(&corners, Vec3::Y, PAPER);
        }
        unsafe {
            gl.enable(glow::DEPTH_TEST);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            self.dim = boom.dim;
            self.light = light;
            self.set_view(gl, view, true);
            self.moving.upload(gl, &body, glow::STREAM_DRAW);
            self.moving.draw(gl);
            // A light is as bright by night, and in the dark.
            (self.light, self.dim) = (Light::DAY, 1.0);
            self.set_view(gl, view, false);
            self.moving.upload(gl, &shining, glow::STREAM_DRAW);
            self.moving.draw(gl);
            gl.disable(glow::DEPTH_TEST);
            (self.light, self.dim) = (light, boom.dim);
            self.set_view(gl, view, false);
            self.moving.upload(gl, &paper, glow::STREAM_DRAW);
            self.moving.draw(gl);
            self.dim = 1.0;
        }
    }

    /// What its tag says: nobody else's business, so that no tape has it.
    pub(super) unsafe fn write_tag(
        &mut self,
        gl: &glow::Context,
        view: &Mat4,
        boom: &Boom,
        light: Light,
    ) {
        if let Some((quad, _, texture)) = self.tag_at(boom) {
            (self.light, self.dim) = (light, boom.dim);
            unsafe { self.draw_windows(gl, view, [(quad, Some(texture))].into_iter()) };
            self.dim = 1.0;
        }
    }
}
