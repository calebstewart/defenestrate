//! The trash can and the copier, which stand in the same place wherever there
//! is a cabinet:
//! under the far end of the real window.
//!
//! No other floor near the cabinet is always free. The open drawer and the home
//! room's steps are to one side, and the first door on that wall is to the other.

use crate::{
    camera::{BODY, Camera},
    hands::basis,
    room::{Area, Place, Quad, Room},
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, PI};

/// A box that stands on the floor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Machine {
    pub floor: Area,
    pub height: f32,
}

pub(crate) const TRASH: Machine = machine((4.475, -1.555), (4.885, -1.145), 0.58);
/// Off the wall, so that the home room's curtain hangs behind it.
pub(crate) const COPIER: Machine = machine((4.28, -0.92), (4.8, -0.38), 0.92);

const fn machine(from: (f32, f32), to: (f32, f32), height: f32) -> Machine {
    let floor = Area {
        from: vec2(from.0, from.1),
        to: vec2(to.0, to.1),
    };
    Machine { floor, height }
}

impl Machine {
    /// How far along a ray it is, if the ray meets it.
    pub fn hit(&self, from: Vec3, way: Vec3) -> Option<f32> {
        let low = vec3(self.floor.from.x, 0.0, self.floor.from.y);
        let high = vec3(self.floor.to.x, self.height, self.floor.to.y);
        let (a, b) = ((low - from) / way, (high - from) / way);
        let enter = a.min(b).max_element();
        let leave = a.max(b).min_element();
        (enter > 0.0 && enter < leave).then_some(enter)
    }

    /// Its face towards the room.
    pub fn front(&self) -> Place {
        let middle = self.floor.middle();
        Place {
            centre: vec3(self.floor.from.x, self.height / 2.0, middle.y),
            angle: -FRAC_PI_2,
            size: vec2(self.floor.size().y, self.height),
        }
    }

    /// The middle of its top.
    pub fn top(&self) -> Vec3 {
        let middle = self.floor.middle();
        vec3(middle.x, self.height, middle.y)
    }

    /// Whether you would stand in it.
    pub(crate) fn blocks(&self, at: Vec2) -> bool {
        self.floor.holds(at, Vec2::splat(-BODY))
    }
}

impl Room {
    pub fn trash(&self) -> Option<Machine> {
        self.cabinet.map(|_| TRASH)
    }

    pub fn copier(&self) -> Option<Machine> {
        self.cabinet.map(|_| COPIER)
    }

    pub fn machines(&self) -> impl Iterator<Item = Machine> + use<> {
        self.trash().into_iter().chain(self.copier())
    }
}

/// Where a folder goes when it leaves your hands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Goal {
    /// Down into something open at the top.
    Into(Vec3),
    /// Back where it came from, over your shoulder.
    Away,
}

/// Seconds that takes, of which the last to drop in.
const FLY: f32 = 0.42;

/// A folder on its way there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Toss {
    from: Quad,
    goal: Goal,
    /// Less than nothing while it waits.
    time: f32,
    right: Vec3,
    up: Vec3,
    ahead: Vec3,
}

impl Toss {
    /// It sets off `wait` seconds from now.
    pub fn new(from: Quad, goal: Goal, camera: &Camera, wait: f32) -> Toss {
        let [right, up, ahead] = basis(camera);
        Toss {
            from,
            goal,
            time: -wait,
            right,
            up,
            ahead,
        }
    }

    /// Fly on for `dt` seconds. False once it is there.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.time += dt;
        self.time < FLY
    }

    pub fn quad(&self) -> Quad {
        let t = (self.time / FLY).clamp(0.0, 1.0);
        let from = &self.from;
        match self.goal {
            Goal::Away => {
                // From near your eye, so that little goes a long way.
                let size = from.across.length();
                let off = self.right * 1.2 * t + self.up * 1.6 * (t * PI).sin()
                    - self.ahead * 1.6 * t * t;
                Quad {
                    centre: from.centre + off * size,
                    ..*from
                }
                .rolled(t * 2.5)
            }
            Goal::Into(to) => {
                // It grows to its real size on the way, looking no different at
                // first, and stands up to go in.
                const WIDE: f32 = 0.34;
                let grow = 1.0 + (WIDE / from.across.length() - 1.0) * t;
                let turn = (t * 2.0).min(1.0);
                let shape = from.down.length() / from.across.length();
                let flat = vec3(self.right.x, 0.0, self.right.z).normalize_or(Vec3::X);
                let across = from.across.normalize().lerp(flat, turn).normalize_or(flat);
                let down = from.down.normalize().lerp(-Vec3::Y, turn);
                let down = down.normalize_or(-Vec3::Y);
                let size = from.across.length() * grow;
                let mut centre = from.centre.lerp(to, t);
                centre.y += (t * PI).sin() * 0.45;
                Quad {
                    centre,
                    across: across * size,
                    down: down * size * shape,
                }
            }
        }
    }

    /// Whether it is under way.
    pub fn flying(&self) -> bool {
        self.time >= 0.0
    }
}

/// Seconds for the copier's light to go across.
pub const SWEEP: f32 = 0.55;
/// Seconds for the drawer to slide out, to stay so, and to slide in again.
pub const SLIDE: f32 = 0.18;
pub const STAY: f32 = 0.5;

/// How long after a drop the folder sets off: once the drawer is out.
pub const READY: f32 = SLIDE * 0.7;

/// How far out the cabinet's drawer is for something to be dropped in, `time`
/// seconds after that. `None` once it is shut.
pub fn drawer(time: f32) -> Option<f32> {
    let shut = SLIDE * 2.0 + STAY;
    let t = (time / SLIDE).min((shut - time) / SLIDE);
    (time < shut).then(|| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cabinet::REACH,
        camera::EYE,
        monitor::tests::snaps,
        room::{CABINET, SIGN_WIDTH},
        scan::{Entry, Kind, Listing},
    };

    fn rooms() -> Vec<Room> {
        let mut rooms = Vec::new();
        for (dirs, links) in [(0, 0), (6, 3), (9, 3), (3, 9), (9, 9)] {
            for home in [false, true] {
                let entry = |prefix: &str, i, kind| Entry {
                    name: format!("{prefix}{i}").into(),
                    kind,
                };
                let mut entries: Vec<_> = (0..dirs).map(|i| entry("d", i, Kind::Dir)).collect();
                entries.extend((0..links).map(|i| entry("l", i, Kind::DirLink("/x".into()))));
                rooms.push(Room::new(&Listing {
                    path: "/home/me".into(),
                    entries,
                    crowded_above: dirs > 6,
                    home,
                }));
            }
        }
        rooms
    }

    fn apart(a: &Area, b: &Area) -> bool {
        a.to.cmple(b.from).any() || b.to.cmple(a.from).any()
    }

    #[test]
    fn they_stand_clear_of_everything() {
        for room in rooms() {
            let around = |place: &Place, width: f32, out: f32| {
                let side = place.right() * width / 2.0;
                let ends = [
                    place.centre - side,
                    place.centre + side + place.normal() * out,
                ];
                let [a, b] = ends.map(|at| vec2(at.x, at.z));
                Area {
                    from: a.min(b),
                    to: a.max(b),
                }
            };
            let exits = room
                .exits()
                .map(|e| around(&e.place, e.place.size.x.max(SIGN_WIDTH), 1.0));
            // Their frames stick out a little.
            let hung = room.slots.iter().map(|s| around(s, s.size.x + 0.12, 0.12));
            let front = around(&room.cabinet_front().unwrap(), CABINET.x, REACH + 0.05);
            let furniture = room.home.iter().flat_map(|h| &h.furniture).map(|p| p.floor);
            let taken: Vec<_> = exits.chain(hung).chain([front]).chain(furniture).collect();
            let (trash, copier) = (TRASH, COPIER);
            assert!(apart(&trash.floor, &copier.floor));
            for machine in [trash, copier] {
                assert!(room.floor.holds(machine.floor.from, Vec2::ZERO));
                assert!(room.floor.holds(machine.floor.to, Vec2::ZERO));
                for area in &taken {
                    assert!(apart(&machine.floor, area), "{machine:?} is in {area:?}");
                }
            }
        }
    }

    #[test]
    fn they_block_no_view_of_a_window() {
        for room in rooms() {
            for slot in &room.slots {
                for (slot, camera) in snaps(&room, slot) {
                    for uv in [Vec2::ZERO, vec2(1.0, 0.0), vec2(0.0, 1.0), Vec2::ONE] {
                        let way = slot.point(uv) - camera.at;
                        for machine in room.machines() {
                            assert!(machine.hit(camera.at, way).is_none_or(|t| t > 1.0));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn you_can_aim_at_them_but_not_walk_through() {
        for room in rooms() {
            for machine in room.machines() {
                let mut camera = Camera::entering(&room);
                camera.at = vec3(1.0, EYE, machine.floor.middle().y);
                let to = machine.top() - Vec3::Y * 0.2 - camera.at;
                camera.yaw = to.x.atan2(-to.z);
                camera.pitch = to.y.atan2(vec2(to.x, to.z).length());
                assert!(machine.hit(camera.at, camera.forward()).is_some());
                for _ in 0..180 {
                    camera.walk(&room, 1.0, 0.0, 1.0 / 60.0);
                    let at = vec2(camera.at.x, camera.at.z);
                    assert!(!machine.floor.holds(at, Vec2::ZERO));
                }
                assert!(camera.at.x > 3.0, "stuck at {}", camera.at);
            }
        }
    }

    #[test]
    fn a_folder_lands_in_there() {
        let camera = Camera {
            at: vec3(1.0, EYE, 0.0),
            yaw: 1.2,
            pitch: -0.3,
        };
        let from = Quad {
            centre: camera.at + camera.forward() * 0.2,
            across: Vec3::X * 0.13,
            down: Vec3::Y * -0.1,
        };
        let to = TRASH.top();
        let mut toss = Toss::new(from, Goal::Into(to), &camera, 0.1);
        assert!(!toss.flying() && toss.quad().centre == from.centre);
        toss.advance(0.1001);
        assert!(toss.quad().centre.distance(from.centre) < 0.01);
        assert!(!toss.advance(1.0));
        assert!(toss.quad().centre.distance(to) < 1e-3);
        // Over your shoulder, out of the picture.
        let mut toss = Toss::new(from, Goal::Away, &camera, 0.0);
        toss.advance(1.0);
        assert!((toss.quad().centre - camera.at).dot(camera.forward()) < 0.05);
    }

    #[test]
    fn the_drawer_opens_and_shuts() {
        assert_eq!(drawer(0.0), Some(0.0));
        assert_eq!(drawer(0.4), Some(1.0));
        assert!(drawer(0.8).unwrap() < 0.5);
        assert_eq!(drawer(1.0), None);
    }
}
