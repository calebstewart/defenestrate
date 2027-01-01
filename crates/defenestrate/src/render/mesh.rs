//! Building flat-shaded shapes out of coloured triangles.

use defenestrate_world::room::Place;
use glam::{Vec2, Vec3, vec2, vec3};

/// Position, normal, colour: ten floats.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub at: Vec3,
    pub normal: Vec3,
    pub colour: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Colour(pub u32, pub f32);

/// An opaque 0xRRGGBB colour.
pub const fn rgb(hex: u32) -> Colour {
    Colour(hex, 1.0)
}

impl Colour {
    pub fn rgb(self) -> Vec3 {
        let [r, g, b, _] = self.array();
        vec3(r, g, b)
    }

    /// Brighter or darker.
    pub fn lit(self, by: f32) -> Colour {
        let channel = |shift: u32| {
            let value = (self.0 >> shift & 0xff) as f32 * by;
            (value.min(255.0) as u32) << shift
        };
        Colour(channel(16) | channel(8) | channel(0), self.1)
    }

    /// This share of the way to another.
    pub fn towards(self, to: Colour, share: f32) -> Colour {
        let channel = |shift: u32| {
            let of = |colour: u32| (colour >> shift & 0xff) as f32;
            ((of(self.0) + (of(to.0) - of(self.0)) * share).round() as u32) << shift
        };
        Colour(channel(16) | channel(8) | channel(0), self.1)
    }

    /// Halfway to another.
    pub fn pale(self, to: Colour) -> Colour {
        let channel =
            |shift: u32| (((self.0 >> shift & 0xff) + (to.0 >> shift & 0xff)) / 2) << shift;
        Colour(channel(16) | channel(8) | channel(0), self.1)
    }

    pub fn array(self) -> [f32; 4] {
        let channel = |shift: u32| (self.0 >> shift & 0xff) as f32 / 255.0;
        [channel(16), channel(8), channel(0), self.1]
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
}

impl Mesh {
    /// A convex polygon, corners in order.
    pub fn polygon(&mut self, corners: &[Vec3], normal: Vec3, colour: Colour) {
        let colour = colour.array();
        let vertex = |at| Vertex { at, normal, colour };
        for i in 1..corners.len() - 1 {
            self.vertices.extend([
                vertex(corners[0]),
                vertex(corners[i]),
                vertex(corners[i + 1]),
            ]);
        }
    }

    /// A convex polygon drawn on a place, in its (0, 0) to (1, 1) coordinates.
    pub fn on(&mut self, place: &Place, corners: &[Vec2], colour: Colour) {
        let corners: Vec<_> = corners.iter().map(|uv| place.point(*uv)).collect();
        self.polygon(&corners, place.normal(), colour);
    }

    /// Part of a place, from `a` to `b`.
    pub fn rect(&mut self, place: &Place, a: Vec2, b: Vec2, colour: Colour) {
        self.on(place, &[a, vec2(b.x, a.y), b, vec2(a.x, b.y)], colour);
    }

    pub fn fill(&mut self, place: &Place, colour: Colour) {
        self.rect(place, Vec2::ZERO, Vec2::ONE, colour);
    }

    /// An ellipse on a place, `size` being its share of the place.
    pub fn ellipse(&mut self, place: &Place, centre: Vec2, size: Vec2, colour: Colour) {
        self.on(place, &ring(centre, size / 2.0), colour);
    }

    /// A slab lying on a place and standing `depth` out from it.
    pub fn slab(&mut self, place: &Place, depth: f32, colour: Colour) {
        self.cuboid(
            &Place {
                centre: place.centre + place.normal() * depth / 2.0,
                ..*place
            },
            depth,
            colour,
        );
    }

    /// A box around a place: the place is its middle slice.
    pub fn cuboid(&mut self, place: &Place, depth: f32, colour: Colour) {
        let (n, r, u) = (place.normal(), place.right(), Vec3::Y);
        let (n2, r2, u2) = (
            n * depth / 2.0,
            r * place.size.x / 2.0,
            u * place.size.y / 2.0,
        );
        for (out, a, b, facing) in [
            (n2, r2, u2, n),
            (-n2, r2, u2, -n),
            (r2, n2, u2, r),
            (-r2, n2, u2, -r),
            (u2, r2, n2, u),
            (-u2, r2, n2, -u),
        ] {
            let c = place.centre + out;
            self.polygon(
                &[c - a - b, c + a - b, c + a + b, c - a + b],
                facing,
                colour,
            );
        }
    }

    /// A box square to the walls, from its lowest corner to its highest.
    pub fn block(&mut self, from: Vec3, to: Vec3, colour: Colour) {
        let size = to - from;
        let middle = Place {
            centre: (from + to) / 2.0,
            angle: 0.0,
            size: vec2(size.x, size.y),
        };
        self.cuboid(&middle, size.z, colour);
    }

    /// A box of something you hold, in terms of its own that `point` places. So
    /// near, the room's light is too even to tell its sides apart, so they are
    /// shaded here.
    pub fn held_block(&mut self, point: &impl Fn(Vec3) -> Vec3, a: Vec3, b: Vec3, colour: Colour) {
        let middle = (a + b) / 2.0;
        let half = (b - a) / 2.0;
        for (out, u, v, light) in [
            (Vec3::NEG_Z, Vec3::X, Vec3::Y, 1.0),
            (Vec3::Z, Vec3::X, Vec3::Y, 0.8),
            (Vec3::NEG_X, Vec3::Z, Vec3::Y, 0.84),
            (Vec3::X, Vec3::Z, Vec3::Y, 0.95),
            (Vec3::Y, Vec3::X, Vec3::Z, 1.08),
            (Vec3::NEG_Y, Vec3::X, Vec3::Z, 0.7),
        ] {
            let corner = |x: f32, y: f32| point(middle + (out + u * x + v * y) * half);
            let corners = [
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ];
            self.polygon(&corners, Vec3::Y, colour.lit(light));
        }
    }

    /// A square bar from `a` to `b`, at any angle.
    pub fn bar(&mut self, a: Vec3, b: Vec3, width: f32, colour: Colour) {
        let along = (b - a).normalize_or(Vec3::Y);
        let side = along.any_orthonormal_vector();
        let other = along.cross(side);
        for (out, across) in [(side, other), (-side, other), (other, side), (-other, side)] {
            let (o, w) = (out * width / 2.0, across * width / 2.0);
            self.polygon(&[a + o - w, b + o - w, b + o + w, a + o + w], out, colour);
        }
    }

    /// A frame of slabs around the outside of a place.
    pub fn frame(&mut self, place: &Place, width: f32, depth: f32, colour: Colour) {
        let (w, h) = (place.size.x, place.size.y);
        for (x, y, size) in [
            (0.0, (h + width) / 2.0, vec2(w + 2.0 * width, width)),
            (0.0, -(h + width) / 2.0, vec2(w + 2.0 * width, width)),
            ((w + width) / 2.0, 0.0, vec2(width, h)),
            (-(w + width) / 2.0, 0.0, vec2(width, h)),
        ] {
            let bar = Place {
                centre: place.centre + place.right() * x + Vec3::Y * y,
                size,
                ..*place
            };
            self.slab(&bar, depth, colour);
        }
    }

    /// A rectangle flat on the floor or ceiling, facing up or down.
    pub fn flat(&mut self, a: Vec2, b: Vec2, y: f32, up: bool, colour: Colour) {
        let normal = if up { Vec3::Y } else { -Vec3::Y };
        let at = |x, z| vec3(x, y, z);
        self.polygon(
            &[at(a.x, a.y), at(b.x, a.y), at(b.x, b.y), at(a.x, b.y)],
            normal,
            colour,
        );
    }

    /// A flat ellipse on the floor.
    pub fn floor_ellipse(&mut self, centre: Vec3, radii: Vec2, colour: Colour) {
        let corners: Vec<_> = ring(Vec2::ZERO, radii)
            .into_iter()
            .map(|p| centre + vec3(p.x, 0.0, p.y))
            .collect();
        self.polygon(&corners, Vec3::Y, colour);
    }
}

fn ring(centre: Vec2, radii: Vec2) -> Vec<Vec2> {
    (0..28)
        .map(|i| {
            let angle = i as f32 / 28.0 * std::f32::consts::TAU;
            centre + vec2(angle.cos(), angle.sin()) * radii
        })
        .collect()
}
