//! Taking windows off the wall, hanging them up elsewhere, and throwing them
//! out.

use crate::{
    camera::{Camera, RUN, SPEED},
    room::{Place, Quad, Room},
};
use glam::{Quat, Vec2, Vec3, vec2};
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

/// Seconds to reach the hole, and then to drop out of sight.
const FLY: f32 = 0.5;
const FALL: f32 = 0.5;

/// A window on its way out of the real window.
#[derive(Debug, Clone)]
pub struct Flight {
    from: Quad,
    hole: Place,
    time: f32,
}

impl Flight {
    /// From the wall, or from your hands.
    pub fn new(from: Quad, hole: Place) -> Flight {
        let time = 0.0;
        Flight { from, hole, time }
    }

    /// Fly on for `dt` seconds. False once out of sight.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.time += dt;
        self.time < FLY + FALL
    }

    pub fn quad(&self) -> Quad {
        let (from, hole) = (&self.from, &self.hole);
        let start = vec2(from.across.length(), from.down.length());
        let end = start * (hole.size / start).min_element() * 0.6;
        // Just inside the glass. The view behind it is painted on, so beyond it
        // things only get smaller.
        let sill = hole.centre + hole.normal() * 0.12;
        let there = (self.time / FLY).clamp(0.0, 1.0);
        let eased = there * there;
        let fallen = ((self.time - FLY) / FALL).clamp(0.0, 1.0);

        let mut centre = from.centre.lerp(sill, eased);
        centre.y += (there * PI).sin() * 0.25;
        centre.y -= hole.size.y * 0.4 * fallen * fallen;
        let size = start.lerp(end, eased) * (1.0 - 0.95 * fallen);
        let square = |turn: Quat, size: Vec2| Quad {
            centre,
            across: turn * Vec3::X * size.x,
            down: turn * -Vec3::Y * size.y,
        };
        let mut quad = square(from.turn().slerp(hole.quad().turn(), eased), size);
        // Out of your hands it starts a little skewed. Straighten it on the way.
        let first = square(from.turn(), start);
        quad.across += (from.across - first.across) * (1.0 - eased);
        quad.down += (from.down - first.down) * (1.0 - eased);
        quad.rolled(0.5 * eased + 4.0 * fallen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        room::HEIGHT,
        scan::{Entry, Kind, Listing},
    };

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

    #[test]
    fn thrown_windows_leave_through_the_hole() {
        for room in [room(1), room(9)] {
            for slot in &room.slots {
                let hole = room.outside;
                let mut flight = Flight::new(slot.quad(), hole);
                let start = flight.quad();
                assert!((start.centre - slot.centre).length() < 1e-4);
                assert!((start.across.length() - slot.size.x).abs() < 1e-4);
                let mut last = start;
                while flight.advance(1.0 / 60.0) {
                    last = flight.quad();
                    let c = last.centre;
                    assert!(room.floor.holds(vec2(c.x, c.z), Vec2::ZERO));
                    assert!(c.y > 0.0 && c.y < HEIGHT);
                }
                let off = last.centre - hole.centre;
                assert!(off.dot(hole.right()).abs() < hole.size.x / 2.0);
                assert!(off.y.abs() < hole.size.y / 2.0);
                assert!(last.across.length() < 0.2, "still in sight");
            }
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
                    let thrown = Flight::new(quad, room.outside).quad();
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
