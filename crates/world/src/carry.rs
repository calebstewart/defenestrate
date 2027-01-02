//! Taking windows off the wall, hanging them up elsewhere, and throwing them
//! out.

use crate::{
    camera::{Camera, RUN, SPEED},
    room::{Area, HEIGHT, Place, Quad, Room},
};
use glam::{Quat, Vec2, Vec3, vec2, vec3};
use std::f32::consts::{PI, TAU};

/// How far a dialog hangs in front of the window it belongs to.
pub const IN_FRONT: f32 = 0.12;

/// How a held window is turned: its face in towards you, its top leaning away,
/// and hanging a little to the right.
const TURNED_IN: f32 = 24.0;
const LEANING: f32 = 8.0;
const TILTED: f32 = 3.0;
/// Steps a second at walking speed.
const CADENCE: f32 = 1.9;
/// Seconds for the arms to fall into step, or to come to rest.
const EASE: f32 = 0.18;
/// Seconds to lower what you hold out of view, and how far that is.
const LOWER: f32 = 0.2;
const LOWERED: f32 = 0.2;

/// Where in a stride your arms are.
pub(crate) struct Sway {
    /// From side to side once a stride.
    pub side: f32,
    /// Down with every step.
    pub step: f32,
    /// One arm leads as the other trails.
    pub lead: f32,
    pub swing: f32,
    pub lowered: f32,
}

/// Your arms, which swing as you walk and take what they hold with them.
#[derive(Debug, Clone, Default)]
pub struct Arms {
    /// Where in a stride you are, in radians. A stride is two steps.
    stride: f32,
    /// How much they swing: 0 standing, 1 walking, a little more running.
    swing: f32,
    /// How far they are lowered: from 0 to 1, out of view.
    lowered: f32,
}

impl Arms {
    /// You covered this much floor in `dt` seconds. True if a foot landed.
    pub fn walk(&mut self, distance: f32, dt: f32) -> bool {
        if dt <= 0.0 {
            return false;
        }
        let pace = (distance / dt / SPEED).min(RUN);
        // Running takes longer steps more than it takes quicker ones.
        let before = self.stride;
        self.stride += PI * CADENCE * pace.powf(0.4) * dt;
        // Your arms are at their lowest then.
        let landed = (self.stride / PI).floor() > (before / PI).floor();
        self.stride %= TAU;
        self.swing += (pace.min(1.5) - self.swing) * (1.0 - (-dt / EASE).exp());
        if pace == 0.0 && self.swing < 0.005 {
            self.swing = 0.0;
        }
        landed
    }

    pub(crate) fn sway(&self) -> Sway {
        Sway {
            side: self.stride.sin() * self.swing,
            step: (2.0 * self.stride).cos() * self.swing,
            lead: self.stride.cos() * self.swing,
            swing: self.swing,
            lowered: self.lowered,
        }
    }

    /// Whether what they hold is out of view.
    pub fn away(&self) -> bool {
        self.lowered >= 1.0
    }

    /// Whether they are on the move by themselves.
    pub fn swinging(&self) -> bool {
        self.swing > 0.0 || (self.lowered > 0.0 && self.lowered < 1.0)
    }

    /// Lower them out of the way, or raise them again, over `dt` seconds.
    pub fn lower(&mut self, away: bool, dt: f32) {
        let by = if away { dt } else { -dt } / LOWER;
        self.lowered = (self.lowered + by).clamp(0.0, 1.0);
    }

    /// Where a window of this shape is while you hold it: low on the right, and
    /// partly out of the picture. Near enough never to poke through a wall you
    /// stand at.
    pub fn hold(&self, camera: &Camera, size: Vec2) -> Quad {
        let size = size * (0.15 / size.x).min(0.105 / size.y);
        let Sway {
            side, step, lead, ..
        } = self.sway();

        // To the right, up, and towards you.
        let at = Vec3::new(
            0.13 + 0.012 * side,
            -0.08 - 0.008 * step - 0.003 * self.swing - LOWERED * self.lowered,
            -0.2 + 0.008 * lead,
        );
        let turn = Quat::from_rotation_y(-(TURNED_IN + 4.0 * lead).to_radians())
            * Quat::from_rotation_x(-(LEANING + 2.0 * step).to_radians())
            * Quat::from_rotation_z(-(TILTED + 3.0 * side).to_radians());

        let (sin, cos) = camera.yaw.sin_cos();
        let right = Vec3::new(cos, 0.0, sin);
        let ahead = camera.forward();
        let up = right.cross(ahead);
        let centre = right * at.x + up * at.y - ahead * at.z;
        // Depth runs along your line of sight to the window, not straight
        // ahead. That gives it a perspective of its own, as if you looked right
        // at it. The room's would skew it, this near and this far to the side.
        let away = centre / -at.z;
        let edge = |v: Vec3| right * v.x + up * v.y - away * v.z;
        Quad {
            centre: camera.at + centre,
            across: edge(turn * Vec3::X * size.x),
            down: edge(turn * -Vec3::Y * size.y),
        }
    }
}

/// How many windows may hang in front of each other.
const LAYERS: usize = 64;

impl Room {
    /// Which spot you mean to hang a window in: the free one nearest to where
    /// you look. With none free it goes in front of the window you look at, and
    /// the number is that of its spot plus the room's spots for every window it
    /// hangs in front of. `None` if nothing can hang here at all.
    pub fn free_spot(&self, camera: &Camera, taken: impl Fn(usize) -> bool) -> Option<usize> {
        let straight = |i: &usize| {
            let way = (self.slots[*i].centre - camera.at).normalize_or_zero();
            way.dot(camera.forward())
        };
        let count = self.slots.len();
        let nearest = |a: &usize, b: &usize| straight(a).total_cmp(&straight(b));
        let free = (0..count).filter(|i| !taken(*i)).max_by(nearest);
        free.or_else(|| {
            let in_front = |i: usize| {
                (1..LAYERS)
                    .map(|layer| i + layer * count)
                    .find(|i| !taken(*i))
            };
            let open = (0..count).filter(|i| in_front(*i).is_some());
            open.max_by(nearest).and_then(in_front)
        })
    }
}

/// Seconds to reach the hole from near it, and how many more from `FAR` metres on.
const FLY: f32 = 0.55;
const LONGER: f32 = 0.1;
const NEAR: f32 = 3.0;
const FAR: f32 = 8.0;
/// When it lands, which is when the recording of a throw has its crash.
const LAND: f32 = 2.3;
/// How much of the hole it may take up.
const SHARE: f32 = 0.64;
/// How high the arc to the hole is, from a wall and from your hands.
const ARC: f32 = 0.2;
const LOW_ARC: f32 = 0.1;
/// How much of a turn it has made by then.
const TUMBLE: f32 = 0.58 * TAU;
/// Seconds for what was flat in your hands to get its sides.
const SWELL: f32 = 0.1;
/// When the real window starts to open, how long it stays open behind what left, and
/// how long it takes to shut.
const AJAR: f32 = 0.08;
const STAYS: f32 = 0.45;
const SHUTS: f32 = 0.5;

/// What kind of thing flies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Make {
    /// A picture in a wooden frame.
    Framed,
    /// Stiff and light.
    Paper,
    Box,
    /// Round, and as thick as it is wide.
    Mug,
}

/// What it is like as it starts to fly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Build {
    pub make: Make,
    /// How wide its frame is.
    pub edge: f32,
    /// How thick it is. What you hold is flat.
    pub depth: f32,
}

impl Build {
    /// The mug, this being its front.
    pub fn mug(front: &Quad) -> Build {
        Build {
            make: Make::Mug,
            edge: 0.0,
            depth: front.across.length(),
        }
    }
}

/// Something in the air.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Solid {
    /// Its front. A frame stands out as far before it as behind it, and anything else
    /// is all behind it.
    pub quad: Quad,
    pub build: Build,
    /// How far it has come loose: 0 where it was, and soon 1.
    pub loose: f32,
    /// How far it has left the lamplight, from 0 to 1.
    pub outdoors: f32,
}

impl Solid {
    /// From its middle to its right, top and front.
    fn halves(&self) -> [Vec3; 3] {
        let Quad { across, down, .. } = self.quad;
        let edge = |v: Vec3| v / 2.0 + v.normalize_or_zero() * self.build.edge;
        let normal = down.cross(across).normalize_or_zero();
        [edge(across), -edge(down), normal * self.build.depth / 2.0]
    }

    fn middle(&self) -> Vec3 {
        match self.build.make {
            Make::Framed => self.quad.centre,
            Make::Paper | Make::Box | Make::Mug => self.quad.centre - self.halves()[2],
        }
    }

    /// The lowest and the highest corner of the box around it.
    fn bounds(&self) -> (Vec3, Vec3) {
        let reach = self.halves().map(Vec3::abs).into_iter().sum::<Vec3>();
        (self.middle() - reach, self.middle() + reach)
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Something on its way out of the real window, and down.
#[derive(Debug, Clone)]
pub struct Flight {
    from: Quad,
    build: Build,
    hole: Place,
    /// Where it lands.
    ground: f32,
    /// The lowest and the highest corner of the room, and of where it started, if that
    /// was not all in it.
    room: (Vec3, Vec3),
    start: (Vec3, Vec3),
    time: f32,
}

impl Flight {
    /// From the wall, or from your hands.
    pub fn new(from: Quad, build: Build, room: &Room) -> Flight {
        let Area { from: a, to: b } = room.floor;
        let (mut low, mut high) = (vec3(a.x, 0.0, a.y), vec3(b.x, HEIGHT, b.y));
        if room.is_roof() {
            // Nothing holds it back up there.
            (low, high) = (low - vec3(9.0, 0.0, 9.0), high + 9.0);
        }
        // Away from you, if you hold it.
        let away = from.across.cross(from.down);
        let mut flight = Flight {
            from,
            build,
            hole: room.way_down(from.centre, away),
            ground: room.ground(),
            room: (low, high),
            start: (low, high),
            time: 0.0,
        };
        let (a, b) = flight.loose().bounds();
        flight.start = (a.min(low), b.max(high));
        flight
    }

    /// Fly on for `dt` seconds. False once it has landed.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.time += dt;
        self.solid().quad.centre.y > self.ground
    }

    /// Seconds until it is in the hole.
    fn reach(&self) -> f32 {
        let far = self.from.centre.distance(self.hole.centre);
        FLY + LONGER * ((far - NEAR) / (FAR - NEAR)).clamp(0.0, 1.0)
    }

    /// How far the real window is open for it, from 0 to 1.
    pub fn opening(&self) -> f32 {
        let reach = self.reach();
        let open = smooth((self.time - AJAR) / (reach * 0.55));
        open * (1.0 - smooth((self.time - reach - STAYS) / SHUTS))
    }

    /// What it is now, and where.
    pub fn solid(&self) -> Solid {
        let mut solid = self.loose();
        let inside = self.inside();
        if inside >= 1.0 {
            return solid;
        }
        // The walls push it back, or its corners would poke through. What did not
        // start in the room comes into it on the way.
        let low = self.start.0.lerp(self.room.0, inside);
        let high = self.start.1.lerp(self.room.1, inside);
        let (from, to) = solid.bounds();
        let mut push = (low - from).max(Vec3::ZERO) + (high - to).min(Vec3::ZERO);
        // All but the wall with the hole, which lets go of it in time.
        if push.x < 0.0 {
            push.x *= 1.0 - smooth((inside - 0.5) / 0.35);
        }
        if to.y - from.y > high.y - low.y {
            push.y = (low.y + high.y - from.y - to.y) / 2.0;
        }
        solid.quad.centre += push;
        solid
    }

    /// How much of the way to the hole it has behind it: slowly first.
    fn inside(&self) -> f32 {
        (self.time / self.reach()).min(1.0).powi(2)
    }

    /// As if there were no walls.
    fn loose(&self) -> Solid {
        let (from, hole, reach) = (&self.from, &self.hole, self.reach());
        let Build { make, edge, depth } = self.build;
        let inside = self.inside();
        // Seconds since it was in the hole.
        let out = (self.time - reach).max(0.0);

        let start = vec2(from.across.length(), from.down.length());
        let small = match make {
            Make::Framed => 1.0,
            Make::Paper | Make::Box => 0.55,
            Make::Mug => 0.4,
        };
        let end = start * (hole.size / start).min_element() * SHARE * small;
        let size = start.lerp(end, inside);

        // It comes out into the room first, so that it leaves straight ahead.
        let sill = hole.centre - hole.normal() * 0.02 + Vec3::Y * 0.05;
        let far = from.centre.distance(hole.centre);
        let before = hole.centre + hole.normal() * (0.45 * far).clamp(0.9, 1.7);
        let mut centre = from
            .centre
            .lerp(before, inside)
            .lerp(before.lerp(sill, inside), inside);
        let arc = if depth > 0.0 { ARC } else { LOW_ARC };
        centre.y += arc * (self.time / reach * PI).min(PI).sin().powi(2);
        // The speed it has there wears off in the air.
        let speed = (sill - before) * 4.0 / reach;
        let (drag, weight) = match make {
            Make::Paper => (2.8, 0.45),
            Make::Framed | Make::Box | Make::Mug => (1.9, 1.0),
        };
        centre += speed.with_y(0.0) * (1.0 - (-drag * out).exp()) / drag;
        centre.y += speed.y * (1.0 - (-4.0 * out).exp()) / 4.0;
        // It hangs in the air a little, and then drops faster and faster.
        let rest = LAND - reach;
        let faster = (sill.y - self.ground - 4.5 * rest.powi(2)) / rest.powi(4);
        centre.y -= (4.5 * out.powi(2) + faster * out.powi(4)) * weight;
        if make == Make::Paper {
            // It flutters.
            centre += hole.right() * 0.28 * (out * 7.0).sin() * (out * 3.0).min(1.0);
        }

        // Head over heels about its own middle, leaning a little.
        let (tumble, lean) = match make {
            Make::Framed => (TUMBLE, 0.2),
            Make::Paper => (TUMBLE, 0.45),
            Make::Box | Make::Mug => (1.5 * TUMBLE, 0.2),
        };
        let on = 2.0 * tumble / reach * (1.0 - (-0.8 * out).exp()) / 0.8;
        let axis = vec3(1.0, lean, 0.0).normalize();
        let over = Quat::from_axis_angle(axis, -(tumble * inside + on));
        let first = from.turn();
        let turn = first.slerp(hole.quad().turn(), inside) * over;
        // Out of your hands it starts a little skewed. Straighten it on the way.
        let since = turn * first.inverse();
        let skew = |v: Vec3, straight: Vec3| since * (v - first * straight) * (1.0 - inside);
        let quad = Quad {
            centre,
            across: turn * Vec3::X * size.x + skew(from.across, Vec3::X * start.x),
            down: turn * -Vec3::Y * size.y + skew(from.down, -Vec3::Y * start.y),
        };

        // For its size it gets a little stouter.
        let stout = |size: Vec2| match make {
            Make::Framed => (size.min_element() * 0.06, size.min_element() * 0.085),
            Make::Paper => (0.0, size.x * 0.014),
            Make::Box => (0.0, size.y * 0.24),
            Make::Mug => (0.0, size.x),
        };
        let depth = if depth > 0.0 {
            depth + (stout(end).1 - depth) * inside
        } else {
            stout(size).1 * (self.time / SWELL).min(1.0)
        };
        Solid {
            quad,
            build: Build {
                make,
                edge: edge + (stout(end).0 - edge) * inside,
                depth,
            },
            loose: (self.time / SWELL).min(1.0),
            outdoors: ((hole.centre - centre).dot(hole.normal()) / 0.6).clamp(0.0, 1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{Entry, Kind, Listing};

    fn room(dirs: usize) -> Room {
        Room::new(&Listing {
            path: "/x".into(),
            entries: (0..dirs)
                .map(|i| Entry {
                    name: format!("{i}").into(),
                    kind: Kind::Dir,
                })
                .collect(),
            crowded_above: false,
            home: false,
        })
    }

    /// Two feet, each landing at the bottom of the swing of your arms.
    #[test]
    fn feet_land_in_step_with_your_arms() {
        for (pace, rate) in [(0.0, 0.0), (1.0, 1.9), (RUN, 2.7)] {
            for dt in [1.0 / 144.0, 1.0 / 60.0, 0.05] {
                let mut arms = Arms::default();
                let mut landed = 0;
                for _ in 0..(20.0 / dt) as usize {
                    if arms.walk(pace * SPEED * dt, dt) {
                        landed += 1;
                        assert!(arms.sway().step > 0.5 * arms.swing, "in the middle");
                    }
                }
                let got = landed as f32 / 20.0;
                assert!((got - rate).abs() < 0.12, "{got} a second at {pace}");
            }
        }
    }

    #[test]
    fn hangs_where_you_look_if_it_is_free() {
        for room in [room(1), room(9)] {
            for (i, slot) in room.slots.iter().enumerate() {
                let mut camera = Camera::entering(&room);
                camera.at.z = slot.centre.z.clamp(-3.0, 3.0);
                let way = slot.centre - camera.at;
                camera.yaw = way.x.atan2(-way.z);
                assert_eq!(room.free_spot(&camera, |_| false), Some(i));
                assert_ne!(room.free_spot(&camera, |s| s == i), Some(i));
            }
            let camera = Camera::entering(&room);
            assert_eq!(room.free_spot(&camera, |_| true), None);
        }
    }

    #[test]
    fn hangs_in_front_of_what_you_look_at_if_nothing_is_free() {
        let room = room(9);
        let count = room.slots.len();
        for (i, slot) in room.slots.iter().enumerate() {
            let mut camera = Camera::entering(&room);
            camera.at.z = slot.centre.z.clamp(-3.0, 3.0);
            let way = slot.centre - camera.at;
            camera.yaw = way.x.atan2(-way.z);
            let spot = |taken: &dyn Fn(usize) -> bool| room.free_spot(&camera, taken);
            assert_eq!(spot(&|s| s < count), Some(i + count));
            assert_eq!(spot(&|s| s < count || s == i + count), Some(i + 2 * count));
            // The one in front of another spot does not matter.
            assert_eq!(
                spot(&|s| s < count || s == (i + 1) % count + count),
                Some(i + count)
            );
            // Nothing may hang before the gun's portal.
            let elsewhere = spot(&|s| s < count || s % count == i).unwrap();
            assert_ne!(elsewhere % count, i);
        }
    }

    const HUNG: Build = Build {
        make: Make::Framed,
        edge: 0.06,
        depth: 0.06,
    };

    fn held(make: Make, quad: &Quad) -> Build {
        let small = quad.across.length().min(quad.down.length());
        Build {
            make,
            edge: if make == Make::Framed {
                small * 0.05
            } else {
                0.0
            },
            depth: 0.0,
        }
    }

    fn at_home() -> Room {
        Room::new(&Listing {
            path: "/x".into(),
            entries: Vec::new(),
            crowded_above: false,
            home: true,
        })
    }

    fn corners(solid: &Solid) -> impl Iterator<Item = Vec3> {
        let ([x, y, z], middle) = (solid.halves(), solid.middle());
        (0..8).map(move |i| {
            let side = |bit: i32| if i & bit == 0 { -1.0 } else { 1.0 };
            middle + x * side(1) + y * side(2) + z * side(4)
        })
    }

    /// Everywhere a window may be thrown from.
    fn starts(room: &Room) -> Vec<(Quad, Build)> {
        let hung = room.slots.iter().flat_map(|slot| {
            // Filling it, or in the shape of a phone, and on the wall or in front of
            // others.
            [(slot.size, 0.03), (vec2(0.9, 1.9), 0.03), (slot.size, 0.27)].map(|(size, out)| {
                let place = Place { size, ..*slot };
                (place.raised(out).quad(), HUNG)
            })
        });
        let mut all: Vec<_> = hung.collect();
        for at in [
            vec2(0.0, 4.0),
            vec2(2.8, -2.0),
            vec2(4.0, -2.3),
            vec2(-4.5, -4.5),
        ] {
            for yaw in [0.0, 1.5, 3.0, 4.5] {
                let mut camera = Camera::entering(room);
                (camera.at.x, camera.at.z, camera.yaw) = (at.x, at.y, yaw);
                for (make, shape) in [
                    (Make::Framed, vec2(3.3, 2.1)),
                    (Make::Paper, vec2(3.0, 2.36)),
                    (Make::Box, vec2(3.0, 1.7)),
                ] {
                    let quad = Arms::default().hold(&camera, shape);
                    all.push((quad, held(make, &quad)));
                }
                let mug = Arms::default().hold_mug(&camera, vec2(1280.0, 720.0), 64.0, None);
                let quad = mug.mug_front();
                all.push((quad, Build::mug(&quad)));
            }
        }
        all
    }

    #[test]
    fn what_you_throw_starts_as_it_was() {
        for (from, build) in starts(&room(9)) {
            let solid = Flight::new(from, build, &room(9)).solid();
            assert!((solid.quad.centre - from.centre).length() < 1e-4);
            assert!((solid.quad.across - from.across).length() < 1e-4);
            assert!((solid.quad.down - from.down).length() < 1e-4);
            assert_eq!(solid.build, build);
            assert_eq!((solid.loose, solid.outdoors), (0.0, 0.0));
        }
    }

    #[test]
    fn what_you_throw_leaves_through_the_hole_and_lands() {
        const STEP: f32 = 1.0 / 240.0;
        for room in [room(1), room(9), at_home()] {
            let hole = room.outside;
            for (from, build) in starts(&room) {
                let mut flight = Flight::new(from, build, &room);
                let mut last = flight.solid();
                let mut time = 0.0;
                while flight.advance(STEP) {
                    time += STEP;
                    let solid = flight.solid();
                    for at in corners(&solid) {
                        let off = at - hole.centre;
                        let beyond = -off.dot(hole.normal());
                        if beyond > 0.0 && last.outdoors < 1.0 {
                            let aside = off.dot(hole.right()).abs() - hole.size.x / 2.0;
                            let over = off.y.abs() - hole.size.y / 2.0;
                            let poke = aside.max(over).min(beyond);
                            assert!(poke < 0.02, "{poke} into the wall at {time} from {from:?}");
                        } else if beyond <= 0.0 {
                            let (low, high) = flight.room;
                            let over = (low - at).max(at - high).max_element();
                            // Your hands may be in the wall already.
                            assert!(over < 0.02, "{over} out of the room at {time}");
                        }
                    }
                    let way = solid.quad.centre.distance(last.quad.centre) / STEP;
                    assert!(
                        time > 1.0 || way < 40.0,
                        "{way} m/s at {time} from {from:?}"
                    );
                    let turned = solid.quad.turn().angle_between(last.quad.turn()) / STEP;
                    assert!(turned < 30.0, "{turned} a second at {time}");
                    last = solid;
                }
                assert!(last.quad.across.length() > 0.3, "it does not shrink away");
                if build.make != Make::Paper {
                    assert!((time - LAND).abs() < 0.05, "lands after {time}");
                }
                assert!(time < 4.0);
            }
        }
    }

    #[test]
    fn the_real_window_opens_in_time_and_shuts_again() {
        let room = room(1);
        for (from, build) in starts(&room) {
            let mut flight = Flight::new(from, build, &room);
            assert_eq!(flight.opening(), 0.0);
            let mut before = 0.0;
            while flight.advance(1.0 / 240.0) {
                let (low, high) = flight.solid().bounds();
                if high.x > room.outside.centre.x && low.x < room.outside.centre.x + 0.5 {
                    assert!(
                        flight.opening() > 0.6,
                        "{} at {}",
                        flight.opening(),
                        flight.time
                    );
                }
                assert!((flight.opening() - before).abs() < 0.05);
                before = flight.opening();
            }
            assert_eq!(flight.opening(), 0.0);
        }
    }

    fn walked(arms: &mut Arms, speed: f32, seconds: f32) {
        for _ in 0..(seconds * 60.0) as i32 {
            arms.walk(speed / 60.0, 1.0 / 60.0);
        }
    }

    #[test]
    fn you_hold_a_window_low_on_the_right_turned_towards_you() {
        let room = room(1);
        let view = vec2(1280.0, 800.0);
        for size in [vec2(3.3, 2.1), vec2(1.0, 2.0), vec2(4.0, 0.5)] {
            for pitch in [-1.4, 0.0, 1.4] {
                let mut camera = Camera::entering(&room);
                camera.look(2.0, pitch);
                let mut arms = Arms::default();
                for _ in 0..200 {
                    let quad = arms.hold(&camera, size);
                    for (x, y) in [(-0.5, -0.5), (0.5, 0.5), (-0.5, 0.5), (0.5, -0.5)] {
                        let at = quad.centre + quad.across * x + quad.down * y;
                        assert!((at - camera.at).length() < crate::camera::BODY);
                    }
                    let ndc = camera.view_projection(view).project_point3(quad.centre);
                    assert!(ndc.x > 0.3 && ndc.x < 1.0, "{ndc}");
                    assert!(ndc.y < -0.3 && ndc.y > -1.0, "{ndc}");

                    let depth = |v: Vec3| v.dot(camera.forward());
                    assert!(depth(quad.across) < 0.0, "its right edge is nearer");
                    assert!(depth(quad.down) < 0.0, "and its bottom edge");
                    let build = held(Make::Framed, &quad);
                    let thrown = Flight::new(quad, build, &room).solid().quad;
                    assert!((thrown.across - quad.across).length() < 1e-4);
                    assert!((thrown.down - quad.down).length() < 1e-4);
                    walked(&mut arms, SPEED * RUN, 1.0 / 60.0);
                }
            }
        }
    }

    #[test]
    fn lowered_arms_are_out_of_view() {
        let camera = Camera::entering(&room(1));
        for view in [
            vec2(1280.0, 800.0),
            vec2(1000.0, 1000.0),
            vec2(3440.0, 1440.0),
        ] {
            let mut arms = Arms::default();
            let top = |arms: &Arms| {
                let quad = arms.hold(&camera, vec2(1.0, 2.0));
                let corners = [-0.5, 0.5].map(|x| quad.centre + quad.across * x - quad.down / 2.0);
                let y = |at| camera.view_projection(view).project_point3(at).y;
                y(corners[0]).max(y(corners[1]))
            };
            assert!(top(&arms) > -1.0);
            for _ in 0..20 {
                arms.lower(true, 1.0 / 60.0);
            }
            assert!(top(&arms) < -1.0, "still in view at {view}");
            assert!(!arms.swinging());
            arms.lower(false, 1.0);
            assert!(top(&arms) > -1.0);
        }
    }

    #[test]
    fn arms_swing_while_you_walk_and_then_rest() {
        let camera = Camera::entering(&room(1));
        let at = |arms: &Arms| arms.hold(&camera, vec2(3.3, 2.1)).centre;
        let mut arms = Arms::default();
        let rest = at(&arms);
        walked(&mut arms, 0.0, 1.0);
        assert!(!arms.swinging());
        assert_eq!(at(&arms), rest);

        walked(&mut arms, SPEED, 1.0);
        let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
        for _ in 0..120 {
            let before = at(&arms);
            walked(&mut arms, SPEED, 1.0 / 60.0);
            assert!((at(&arms) - before).length() < 0.003, "a jolt");
            low = low.min(at(&arms));
            high = high.max(at(&arms));
        }
        assert!(high.x - low.x > 0.012, "from side to side");
        assert!(high.y - low.y > 0.008, "up and down");

        walked(&mut arms, 0.0, 1.5);
        assert!(!arms.swinging());
        assert!((at(&arms) - rest).length() < 1e-4);
    }
}
