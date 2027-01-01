//! Up the step ladder to the clock on the wall: how you get there, what is in reach of
//! your glove, and how the clock's hands turn.
//!
//! On the clock, points are in metres right of its middle and above it.

use crate::{
    camera::{BODY, Camera, EYE},
    room::Place,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::TAU;

/// How near the clock you have to stand, along the floor.
const NEAR: f32 = 2.0;
/// Seconds to climb up, and to get down.
pub const UP: f32 = 1.2;
pub const DOWN: f32 = 0.5;
/// The share of that which you walk before the first rung.
const WALK: f32 = 0.35;
/// How far right of the clock the ladder stands, to have the socket in sight too.
pub const ASIDE: f32 = 0.12;
/// How far from the wall your eyes are on top, and when you set foot on it.
const TOP: f32 = 0.55;
const FOOT: f32 = 1.25;
/// How far below the clock's middle they are.
const BELOW: f32 = 0.05;
/// How far from the wall you get up again after a fall.
const FALLEN: f32 = 1.2;
/// Seconds that you sway before you fall.
pub const SWAY: f32 = 0.9;

/// The clock's side, where the cable comes out, and the socket's near edge.
pub const CABLE: f32 = 0.155;
pub const SOCKET: f32 = 0.40;
/// How wide and high the socket is.
pub const SOCKET_SIZE: f32 = 0.08;
/// How far the plug is from the socket when it is out, and how far it sinks.
const OUT: Vec2 = vec2(0.07, 0.028);
/// The plug with its sleeve, from its tip back.
const PLUG: f32 = 0.08;
/// Your glove has the middle or a hand within these shares of the clock's radius.
const MIDDLE: f32 = 0.16;
const INNER: f32 = 0.5;
const DIAL: f32 = 0.95;

/// Whether you stand near enough to climb up to it.
pub fn in_reach(clock: &Place, at: Vec3) -> bool {
    (at - clock.centre).with_y(0.0).length() <= NEAR
}

fn before(clock: &Place, off: f32, y: f32, pitch: f32) -> Camera {
    let at = clock.centre + clock.right() * ASIDE + clock.normal() * off;
    Camera {
        at: at.with_y(y),
        yaw: (-clock.angle).rem_euclid(TAU),
        pitch,
    }
}

/// What you see from up there.
pub fn top(clock: &Place) -> Camera {
    before(clock, TOP, clock.centre.y - BELOW, 0.0)
}

/// On the floor, with a hand on the ladder.
fn foot(clock: &Place) -> Camera {
    before(clock, FOOT, EYE, 0.6)
}

/// On your feet again below the clock, looking up at it.
pub fn fallen(clock: &Place) -> Camera {
    let up = (clock.centre.y - EYE).atan2(FALLEN);
    let mut camera = before(clock, FALLEN.max(BODY), EYE, up);
    camera.at -= clock.right() * ASIDE;
    camera
}

/// On the way from the floor to the top, `t` from 0 to 1.
pub fn climbing(clock: &Place, from: &Camera, t: f32) -> Camera {
    if t < WALK {
        return Camera::between(from, &foot(clock), t / WALK);
    }
    let t = ((t - WALK) / (1.0 - WALK)).min(1.0);
    // Three rungs, each with a rest.
    let rung = (t * 3.0).floor().min(2.0);
    let part = t * 3.0 - rung;
    let risen = (rung + part * part * (3.0 - 2.0 * part)) / 3.0;
    let (low, high) = (foot(clock), top(clock));
    Camera {
        at: low.at.lerp(high.at, risen),
        yaw: high.yaw,
        pitch: low.pitch + (high.pitch - low.pitch) * risen,
    }
}

/// When your foot is on each rung, as shares of the climb.
pub fn rungs() -> [f32; 3] {
    [1.0, 2.0, 3.0].map(|rung| WALK + (1.0 - WALK) * (rung - 0.5) / 3.0)
}

/// Dozing up there, `time` seconds after you began to sway.
pub fn swaying(clock: &Place, time: f32) -> Camera {
    let t = (time / SWAY).clamp(0.0, 1.0);
    let mut camera = top(clock);
    camera.at += clock.normal() * 0.5 * t * t - Vec3::Y * 0.12 * t * t;
    camera.pitch += 0.7 * t * t;
    camera
}

/// Where a ray meets the clock's plane, `off` the wall.
pub fn on_wall(clock: &Place, from: Vec3, way: Vec3, off: f32) -> Option<Vec2> {
    let plane = clock.centre + clock.normal() * off;
    let towards = way.dot(clock.normal());
    if towards > -1e-4 {
        return None;
    }
    let at = from + way * ((plane - from).dot(clock.normal()) / towards) - clock.centre;
    Some(vec2(at.dot(clock.right()), at.y))
}

/// The tip of the plug, which is `out` from 0 to 1.
pub fn plug_tip(out: f32) -> Vec2 {
    vec2(SOCKET, 0.0) - OUT * out
}

/// What the clock, its cable and its socket take up on the wall.
pub fn taken(clock: &Place) -> Place {
    let (from, to) = (-clock.size.x / 2.0, SOCKET + SOCKET_SIZE);
    Place {
        centre: clock.centre + clock.right() * (from + to) / 2.0,
        size: vec2(to - from, clock.size.y),
        ..*clock
    }
}

/// What your glove can have hold of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The red middle.
    Middle,
    Hour,
    Minute,
    Plug,
}

/// What there is at a point. `plug` is how far that is out, if there is a cable.
pub fn part(clock: &Place, at: Vec2, plug: Option<f32>) -> Option<Part> {
    let share = at.length() / (clock.size.x / 2.0);
    if share < MIDDLE {
        return Some(Part::Middle);
    }
    if share < DIAL {
        return Some(if share < INNER {
            Part::Hour
        } else {
            Part::Minute
        });
    }
    let tip = plug_tip(plug?);
    // The socket counts too.
    let along = tip.x - PLUG - 0.03..SOCKET + SOCKET_SIZE;
    (along.contains(&at.x) && (at.y - tip.y).abs() < 0.05).then_some(Part::Plug)
}

/// Turning a hand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turning {
    /// How many minutes a turn is worth, and the least it turns by.
    round: f32,
    least: i64,
    last: f32,
    /// How many turns since you took hold of it.
    turned: f32,
    given: i64,
}

fn turns(at: Vec2) -> f32 {
    at.x.atan2(at.y) / TAU
}

impl Turning {
    /// Take hold of a hand here.
    pub fn new(part: Part, at: Vec2) -> Option<Turning> {
        let (round, least) = match part {
            Part::Minute => (60.0, 1),
            Part::Hour => (720.0, 60),
            Part::Middle | Part::Plug => return None,
        };
        Some(Turning {
            round,
            least,
            last: turns(at),
            turned: 0.0,
            given: 0,
        })
    }

    /// Pull it here. Says by how many minutes more that turns it.
    pub fn pull(&mut self, at: Vec2) -> i64 {
        let now = turns(at);
        let by = now - self.last;
        // The short way round.
        self.turned += by - by.round();
        self.last = now;
        let whole = (self.turned * self.round / self.least as f32).round() as i64 * self.least;
        whole - std::mem::replace(&mut self.given, whole)
    }

    /// How many minutes you pull at it, if it will not turn.
    pub fn strain(&self) -> f32 {
        (self.turned * self.round).clamp(-2.0, 2.0)
    }
}

/// Where both hands point, in turns clockwise from the top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dial {
    pub hour: f32,
    pub minute: f32,
}

impl Dial {
    /// At this many minutes after midnight.
    pub fn at(minutes: f32) -> Dial {
        Dial {
            hour: (minutes / 720.0).rem_euclid(1.0),
            minute: (minutes / 60.0).rem_euclid(1.0),
        }
    }

    /// Whether a look would tell them apart.
    pub fn off(&self, other: &Dial) -> bool {
        let apart = |a: f32, b: f32| (a - b - (a - b).round()).abs();
        // A minute and a half.
        apart(self.minute, other.minute) > 0.025 || apart(self.hour, other.hour) > 0.0021
    }
}

/// Hands that turn by themselves to where they belong.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Whirl {
    from: Dial,
    time: f32,
    /// Not the shortest way.
    wild: bool,
}

/// How long that takes, in seconds.
const WILD: f32 = 2.2;
const CALM: f32 = 0.6;

impl Whirl {
    pub fn new(from: Dial, wild: bool) -> Whirl {
        Whirl {
            from,
            time: 0.0,
            wild,
        }
    }

    pub fn wild(&self) -> bool {
        self.wild
    }

    /// True once they are there.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.time += dt;
        self.time >= if self.wild { WILD } else { CALM }
    }

    pub fn dial(&self, to: Dial) -> Dial {
        let (over, hours, minutes) = if self.wild {
            (WILD, 1.0, 5.0)
        } else {
            (CALM, 0.0, 0.0)
        };
        let left = (1.0 - self.time / over).clamp(0.0, 1.0).powi(3);
        // Back from where they end.
        let back = |from: f32, to: f32, more: f32| {
            let way = from - to;
            (to + (way - way.round() - more) * left).rem_euclid(1.0)
        };
        Dial {
            hour: back(self.from.hour, to.hour, hours),
            minute: back(self.from.minute, to.minute, minutes),
        }
    }
}

/// The ladder itself: an A of two pairs of legs under a tray.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ladder {
    /// The middle of its foot, on the floor.
    pub foot: Vec3,
    pub right: Vec3,
    /// Away from the wall.
    pub out: Vec3,
    /// How far its legs are apart, from 0 to 1.
    pub open: f32,
}

/// How high its tray is, and how far that is from the wall.
pub const TRAY: f32 = 2.77;
pub const TRAY_OUT: f32 = 0.16;

impl Ladder {
    /// Set down in front of a clock so far, from 0 to 1.
    pub fn new(clock: &Place, down: f32) -> Ladder {
        // It comes from behind you, a little off the floor, and opens once it stands.
        let set = (down / 0.7).clamp(0.0, 1.0);
        let set = set * set * (3.0 - 2.0 * set);
        let out = clock.normal();
        let foot =
            clock.centre.with_y(0.0) + clock.right() * ASIDE + out * (TRAY_OUT + (1.0 - set) * 2.2)
                - vec3(0.0, (1.0 - set) * 1.5, 0.0);
        Ladder {
            foot,
            right: clock.right(),
            out,
            open: ((down - 0.7) / 0.3).clamp(0.0, 1.0),
        }
    }

    /// A point `x` to the right, `y` up, and `z` in front of its middle plane, as a
    /// share of how far that leg is out there.
    pub fn point(&self, x: f32, y: f32, z: f32) -> Vec3 {
        // The legs in front lean much more than those at the wall.
        let lean = (1.0 - y / TRAY) * self.open;
        let out = if z > 0.0 {
            0.06 + 0.72 * lean
        } else {
            0.06 + 0.05 * lean
        };
        self.foot + self.right * x + Vec3::Y * y + self.out * out * z
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::{HEIGHT, Room, tests::listing};

    fn clock() -> Place {
        Room::new(&listing(2, 0)).clock()
    }

    #[test]
    fn you_end_up_level_with_it() {
        let clock = clock();
        let from = Camera {
            at: vec3(1.0, EYE, -3.5),
            yaw: 0.3,
            pitch: 0.4,
        };
        assert!(in_reach(&clock, from.at));
        assert!(!in_reach(&clock, vec3(0.0, EYE, 0.0)));
        assert_eq!(climbing(&clock, &from, 0.0).at, from.at);
        let up = climbing(&clock, &from, 1.0);
        assert!(up.at.distance(top(&clock).at) < 1e-4);
        assert!(up.at.y + 0.1 < HEIGHT);
        // Up all the way, and never through the wall.
        let mut before = from.at.y;
        for i in 0..=50 {
            let at = climbing(&clock, &from, i as f32 / 50.0).at;
            assert!(at.y >= before - 1e-4, "{at}");
            assert!((at - clock.centre).dot(clock.normal()) > 0.5);
            before = at.y;
        }
        assert!(rungs().iter().all(|at| (WALK..1.0).contains(at)));
    }

    #[test]
    fn all_of_it_is_in_the_picture() {
        let clock = clock();
        let size = vec2(1920.0, 1080.0);
        let view = top(&clock).view_projection(size);
        let taken = taken(&clock);
        for corner in [Vec2::ZERO, Vec2::ONE] {
            let seen = view.project_point3(taken.point(corner));
            assert!(seen.x.abs() < 0.95 && seen.y.abs() < 0.8, "{seen}");
        }
        // And what you point at is what you see.
        for at in [vec2(0.1, -0.05), plug_tip(1.0)] {
            let point = clock.centre + clock.right() * at.x + Vec3::Y * at.y;
            let way = point - top(&clock).at;
            let hit = on_wall(&clock, top(&clock).at, way, 0.0).unwrap();
            assert!(hit.distance(at) < 1e-4);
        }
    }

    #[test]
    fn how_far_from_the_middle_says_what_you_have() {
        let clock = clock();
        let r = clock.size.x / 2.0;
        for (at, wanted) in [
            (vec2(0.0, 0.0), Some(Part::Middle)),
            (vec2(0.0, 0.3 * r), Some(Part::Hour)),
            (vec2(-0.7 * r, 0.0), Some(Part::Minute)),
            (vec2(0.0, -1.1 * r), None),
            (plug_tip(0.0), Some(Part::Plug)),
        ] {
            assert_eq!(part(&clock, at, Some(0.0)), wanted, "{at}");
        }
        assert_eq!(part(&clock, plug_tip(1.0), Some(1.0)), Some(Part::Plug));
        assert_eq!(part(&clock, plug_tip(0.0), None), None);
    }

    fn wind(part: Part, turns: f32) -> i64 {
        let at = |t: f32| Vec2::from_angle(TAU / 4.0 - t * TAU) * 0.1;
        let mut turning = Turning::new(part, at(0.9)).unwrap();
        let steps = (turns.abs() * 40.0).ceil();
        (1..=steps as i32)
            .map(|i| turning.pull(at(0.9 + turns * i as f32 / steps)))
            .sum()
    }

    #[test]
    fn winding_goes_on_past_twelve() {
        assert_eq!(wind(Part::Minute, 0.25), 15);
        assert_eq!(wind(Part::Minute, 2.5), 150);
        assert_eq!(wind(Part::Minute, -1.0), -60);
        // Past noon, and past midnight.
        assert_eq!(wind(Part::Hour, 1.0), 720);
        assert_eq!(wind(Part::Hour, -2.0), -1440);
        // Whole hours only.
        assert_eq!(wind(Part::Hour, 0.1), 60);
        assert_eq!(wind(Part::Hour, 0.03), 0);
    }

    #[test]
    fn whirling_ends_at_the_time() {
        let (from, to) = (Dial::at(1330.0), Dial::at(610.0));
        for wild in [false, true] {
            let mut whirl = Whirl::new(from, wild);
            assert!(!whirl.dial(to).off(&from));
            let mut last = whirl.dial(to);
            while !whirl.advance(1.0 / 60.0) {
                let now = whirl.dial(to);
                let by = now.minute - last.minute;
                // Any faster and they would seem to stand still, or turn back.
                assert!((by - by.round()).abs() < 0.2);
                last = now;
            }
            assert!(!whirl.dial(to).off(&to));
        }
        assert!(Dial::at(0.0).off(&Dial::at(2.0)));
        assert!(!Dial::at(0.0).off(&Dial::at(719.0)));
        // The same place, half a day later.
        assert!(!Dial::at(10.0).off(&Dial::at(730.0)));
    }

    #[test]
    fn you_fall_back_from_the_wall() {
        let clock = clock();
        assert_eq!(swaying(&clock, 0.0), top(&clock));
        let end = swaying(&clock, SWAY).at;
        assert!(end.z > top(&clock).at.z && end.y < top(&clock).at.y);
        let up = fallen(&clock);
        assert_eq!(up.at.y, EYE);
        assert!(in_reach(&clock, up.at));
        assert!(crate::aim::aim(&up, [clock]).is_some());
    }
}
