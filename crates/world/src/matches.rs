//! Matches: where the box and the candle stand at home, how you hold a match and how
//! long it burns, and how the trash burns once you drop one into the can.

use crate::{
    aim::meets,
    camera::Camera,
    carry::Arms,
    hands::{NEARER, basis},
    home::{Home, Kind},
    lens::{DRESSER, Pose, Stand},
    room::{Area, HEIGHT, Quad, Room},
};
use glam::{Quat, Vec2, Vec3, vec2, vec3};
use std::f32::consts::PI;

/// How long, high and deep the box is.
pub const BOX: Vec3 = vec3(0.12, 0.035, 0.075);
/// How long a match is without its head.
pub const STICK: f32 = 0.082;
/// How high the nightstands are.
const NIGHTSTAND: f32 = 0.55;
/// How high the bed is but for its headboard, and how thick that is.
const PILLOWS: f32 = 0.65;
const HEADBOARD: f32 = 0.1;
/// How high and wide the candle is, with its flame.
const CANDLE: Vec2 = vec2(0.19, 0.1);

/// Seconds to strike a match, until it can leave your hand, until it burns low, and
/// until it goes out by itself. So no double click on the can burns anything.
pub const STRIKE: f32 = 0.35;
const CAREFUL: f32 = 0.6;
const LOW: f32 = 8.0;
pub const LASTS: f32 = 10.0;

/// Seconds from your hand into the can.
pub const FALL: f32 = 0.45;
/// How long it flares in an empty one.
const FLARE: f32 = 0.5;

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Home {
    /// The matchbox's place on the nightstand nearer to the front of the room.
    pub fn matchbox(&self) -> Stand {
        let nightstands = self.furniture.iter().filter(|p| p.kind == Kind::Nightstand);
        let near = nightstands.min_by(|a, b| a.floor.from.y.total_cmp(&b.floor.from.y));
        let from = near.map_or(Vec2::ZERO, |piece| piece.floor.from);
        // In front of the lamp, its long side towards you.
        let foot = vec3(from.x + 0.06, NIGHTSTAND, from.y + 0.24);
        let half = vec3(BOX.z, 0.0, BOX.x) / 2.0;
        Stand {
            low: foot - half,
            high: foot + half + Vec3::Y * BOX.y,
        }
    }

    /// How far along a ray the matchbox is, if you would see it there. That may well be
    /// over the bed, which you aim at as if all of it were as high as its headboard.
    pub fn sees_matchbox(&self, from: Vec3, way: Vec3) -> Option<f32> {
        let hit = self.matchbox().hit(from, way)?;
        let Area { from: a, to: b } = self.bed().floor;
        let head = b.x - HEADBOARD;
        let parts = [(a.x, PILLOWS), (head, self.bed().height)];
        let hidden = parts.into_iter().any(|(x, high)| {
            let (low, high) = (vec3(x, 0.0, a.y), vec3(b.x, high, b.y));
            meets(low, high, from, way).is_some_and(|t| t < hit)
        });
        (!hidden).then_some(hit)
    }

    /// The candle, in front of the far edge of the picture on the dresser.
    pub fn candle(&self) -> Stand {
        let from = self.dresser().floor.from;
        let foot = vec3(from.x + 0.4, DRESSER, from.y + 1.51);
        let half = vec3(CANDLE.y, 0.0, CANDLE.y) / 2.0;
        Stand {
            low: foot - half,
            high: foot + half + Vec3::Y * CANDLE.x,
        }
    }
}

impl Stand {
    /// Its side towards the head of the room, if that is to the left of it.
    pub fn back(&self) -> Quad {
        let size = self.high - self.low;
        Quad {
            centre: self.middle().with_x(self.low.x),
            across: Vec3::Z * size.z,
            down: Vec3::NEG_Y * size.y,
        }
    }
}

impl Pose {
    /// The box on the nightstand, for you to read.
    pub fn matchbox(home: &Home) -> Pose {
        Pose {
            at: home.matchbox().middle(),
            right: Vec3::Z,
            up: Vec3::Y,
            ahead: Vec3::X,
        }
    }

    /// In the bag, filling this.
    pub fn matchbox_lying(on: &Quad) -> Pose {
        let out = on.down.cross(on.across).normalize_or(Vec3::Y);
        let size = on.across.length() / BOX.x;
        Pose {
            at: on.centre,
            right: on.across / BOX.x,
            up: out * size,
            ahead: -on.down / BOX.z,
        }
    }
}

/// How far a match has come.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Match {
    /// Seconds since you struck it.
    time: f32,
}

impl Match {
    pub fn strike() -> Match {
        Match { time: 0.0 }
    }

    /// Burn on for `dt` seconds. False once it is out.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.time += dt;
        self.time < LASTS
    }

    /// Whether it burns properly.
    pub fn lit(&self) -> bool {
        self.time >= STRIKE
    }

    /// Whether you may let go of it over something that burns.
    pub fn ready(&self) -> bool {
        self.time >= CAREFUL
    }

    /// How much of it is black, from 0 to 1.
    pub fn burnt(&self) -> f32 {
        0.8 * ((self.time - STRIKE) / (LASTS - STRIKE)).clamp(0.0, 1.0)
    }

    /// How large its flame is, from 0 to 1.
    pub fn flame(&self) -> f32 {
        let up = ease((self.time - STRIKE * 0.8) / 0.2);
        up * (1.0 - 0.6 * ease((self.time - LOW) / (LASTS - LOW)))
    }

    /// Where on the stick the flame is, from its end in your fingers.
    pub fn at(&self) -> Vec3 {
        Vec3::Y * STICK * (1.0 - (self.burnt() - 0.1).max(0.0) * 0.85)
    }
}

impl Arms {
    /// Something you hold, as you see it there, turned about all three axes.
    fn hold_small(&self, camera: &Camera, seen: Vec3, turn: Quat) -> Pose {
        let sway = self.sway();
        let seen = seen
            + vec3(
                0.012 * sway.side,
                -0.008 * sway.step - 0.003 * sway.swing - 0.36 * sway.lowered,
                0.008 * sway.lead,
            );
        let [right, up, ahead] = basis(camera);
        let to = |v: Vec3| (right * v.x + up * v.y - ahead * v.z) * NEARER;
        Pose {
            at: camera.at + to(seen * vec3(1.0, 1.0, -1.0)),
            right: to(turn * Vec3::X),
            up: to(turn * Vec3::Y),
            ahead: to(turn * Vec3::NEG_Z),
        }
    }

    /// The box in your hand.
    pub fn hold_matchbox(&self, camera: &Camera) -> Pose {
        let turn = Quat::from_rotation_y(-0.35)
            * Quat::from_rotation_x(0.75)
            * Quat::from_rotation_z(0.12);
        self.hold_small(camera, vec3(0.165, -0.115, 0.37), turn)
    }

    /// A match beside it, which has just been along its side. Its stick goes up from
    /// where this is.
    pub fn hold_match(&self, camera: &Camera, lit: &Match) -> Pose {
        let t = ease((lit.time - STRIKE * 0.7) / 0.3);
        // Along the box first.
        let along = ease(lit.time / (STRIKE * 0.7));
        let strikes = vec3(0.135 - 0.05 * along, -0.118, 0.325);
        let at = strikes.lerp(vec3(0.06, -0.125, 0.36), t);
        let turn = -0.95 + (0.16 + 0.95) * t;
        self.hold_small(camera, at, Quat::from_rotation_z(turn))
    }
}

/// Where a match is on its way into the can, `time` seconds after it left your hand.
/// None once it is in there.
pub fn falling(from: Vec3, can: Vec3, time: f32) -> Option<Vec3> {
    let t = time / FALL;
    (t < 1.0).then(|| from.lerp(can, t) + Vec3::Y * 0.3 * (t * PI).sin())
}

/// A match that goes out in an empty can.
pub fn flares(time: f32) -> bool {
    time < FALL + FLARE
}

/// How large it is meanwhile, from 0 to 1.
pub fn flare(time: f32) -> f32 {
    let t = (time - FALL) / FLARE;
    if (0.0..1.0).contains(&t) {
        ease(t * 5.0) * (1.0 - ease(t))
    } else {
        0.0
    }
}

/// When the alarm starts a round of chirps, and how many, how far apart and how long
/// they are. All in seconds.
pub const ROUNDS: [f32; 3] = [2.0, 3.5, 5.0];
pub const CHIRPS: usize = 3;
pub const APART: f32 = 0.25;
pub const CHIRP: f32 = 0.14;
/// And one more, long after all is quiet.
pub const LAST: f32 = 11.5;

/// When the last flame is gone, and then the last smoke.
const OUT: f32 = 6.5;
const CLEAR: f32 = 10.5;

/// The trash on fire.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fire {
    /// Seconds since the match left your hand.
    time: f32,
    /// How high the flames get.
    high: f32,
}

impl Fire {
    /// Of so many things.
    pub fn new(count: usize) -> Fire {
        Fire {
            time: 0.0,
            high: match count {
                0..=3 => 0.25,
                4..=20 => 0.45,
                21..=100 => 0.6,
                _ => 0.8,
            },
        }
    }

    /// Burn on for `dt` seconds. False once there is nothing more to see or hear of it.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.time += dt;
        self.time < LAST + CHIRP
    }

    pub fn time(&self) -> f32 {
        self.time
    }

    pub fn high(&self) -> f32 {
        self.high
    }

    /// Whether the can is still on fire, or about to be.
    pub fn burning(&self) -> bool {
        self.time < OUT
    }

    /// How strong the flames are, from 0 to 1.
    pub fn power(&self) -> f32 {
        ease((self.time - FALL) / 0.6) * (1.0 - ease((self.time - OUT + 1.1) / 1.1))
    }

    /// How much is left in the can, from 1 to 0, and how black that is.
    pub fn left(&self) -> f32 {
        1.0 - ease((self.time - 1.0) / 4.5)
    }

    pub fn charred(&self) -> f32 {
        ease((self.time - 0.7) / 2.6)
    }

    /// How black the can itself is, from 0 to 1.
    pub fn soot(&self) -> f32 {
        ease((self.time - 1.0) / 4.0)
    }

    /// How much smoke there is, and how much of the last thin wisp.
    pub fn smoke(&self) -> f32 {
        ease((self.time - 0.9) / 1.5) * (1.0 - ease((self.time - 6.0) / 3.5))
    }

    pub fn wisp(&self) -> f32 {
        ease((self.time - OUT + 0.2) / 0.4) * (1.0 - ease((self.time - CLEAR + 2.3) / 2.2))
    }

    /// Whether the light on the smoke alarm is on, as it is with each chirp.
    pub fn alarmed(&self) -> bool {
        let on = |since: f32| (0.0..CHIRP).contains(&since);
        let round = |start: f32| (0..CHIRPS).any(|i| on(self.time - start - i as f32 * APART));
        ROUNDS.into_iter().any(round) || on(self.time - LAST)
    }
}

/// How wide the smoke alarm is, and how far it comes down from the ceiling.
pub const ALARM: Vec2 = vec2(0.15, 0.045);

impl Room {
    /// Where the smoke alarm is, if there is a trash can for it to worry about.
    pub fn smoke_alarm(&self) -> Option<Vec3> {
        self.trash().map(|_| vec3(4.0, HEIGHT, -1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        aim::aim,
        camera::{BODY, EYE},
        lens::Lens,
        room::{
            Place,
            tests::{listing, workspace},
        },
        workspace::Workspace,
    };

    fn home() -> Room {
        let mut home = listing(3, 1);
        home.home = true;
        Room::new(&home)
    }

    #[test]
    fn they_stand_on_the_furniture_clear_of_what_is_there() {
        let room = home();
        let home = room.home.as_ref().unwrap();
        let (matches, candle) = (home.matchbox(), home.candle());
        let on = |stand: &Stand, kind| {
            home.furniture.iter().any(|piece| {
                let Vec3 { x, z, .. } = stand.middle();
                let size = stand.high - stand.low;
                piece.kind == kind && piece.floor.holds(vec2(x, z), vec2(size.x, size.z) / 2.0)
            })
        };
        assert!(on(&matches, Kind::Nightstand) && on(&candle, Kind::Dresser));
        let camera = home.stand(Lens::Camera);
        assert!(candle.low.z > camera.high.z + 0.2, "{candle:?} {camera:?}");
    }

    /// From wherever you can stand: both of them, and past them the rack, the camera
    /// and the camcorder.
    #[test]
    fn they_can_be_aimed_at_and_hide_nothing() {
        let room = home();
        let home = room.home.as_ref().unwrap();
        let stands = [home.matchbox(), home.candle()];
        let rows = || Workspace::all().map(|w| home.rack.row(w));
        let mut stood = 0;
        for x in (-49..49).step_by(5) {
            for z in (20..85).step_by(5) {
                let at = vec2(x as f32, z as f32) / 10.0;
                if home.furnished(at) || !room.floor.holds(at, Vec2::splat(BODY)) {
                    continue;
                }
                stood += 1;
                let eye = vec3(at.x, EYE, at.y);
                for row in rows() {
                    for corner in [vec2(0.0, 1.0), vec2(0.5, 0.5), Vec2::ONE] {
                        let way = row.point(corner) - eye;
                        for stand in stands {
                            let hit = stand.hit(eye, way).filter(|t| *t < 1.0);
                            assert_eq!(hit, None, "{stand:?} from {at}");
                        }
                    }
                }
                for stand in stands {
                    let way = stand.middle() - eye;
                    let near = stand.hit(eye, way).unwrap();
                    let camera = Camera {
                        at: eye,
                        yaw: way.x.atan2(-way.z),
                        pitch: (way.y / way.length()).asin(),
                    };
                    let row = aim(&camera, rows());
                    assert!(row.is_none_or(|hit| hit.distance > near * way.length()));
                    for lens in Lens::ALL {
                        let hit = home.stand(lens).hit(eye, way);
                        assert!(hit.is_none_or(|t| t > near), "{lens:?} from {at}");
                    }
                }
            }
        }
        assert!(stood > 50);
    }

    #[test]
    fn the_matchbox_is_in_reach_across_the_bed() {
        let room = home();
        let home = room.home.as_ref().unwrap();
        let middle = home.matchbox().middle();
        let seen = |at: Vec3| home.sees_matchbox(at, middle - at).is_some();
        assert!(seen(Camera::entering(&room).at));
        assert!(seen(vec3(4.0, EYE, 4.0)));
        // From low down behind the bed.
        assert!(!seen(vec3(3.5, 0.5, 8.0)));
    }

    #[test]
    fn held_they_stay_clear_of_walls_and_out_of_your_way() {
        let view = vec2(1280.0, 800.0);
        for (yaw, pitch) in [(0.0, 0.0), (2.0, 1.4), (4.0, -1.4)] {
            let camera = Camera {
                at: vec3(1.0, EYE, -2.0),
                yaw,
                pitch,
            };
            let seen = |at| camera.view_projection(view).project_point3(at);
            let mut arms = Arms::default();
            let lit = Match { time: 2.0 };
            let (held, stick) = (arms.hold_matchbox(&camera), arms.hold_match(&camera, &lit));
            for x in [-0.5, 0.5] {
                let end = held.point(BOX * x);
                assert!(end.distance(camera.at) < BODY);
            }
            let flame = seen(stick.point(lit.at()));
            assert!(flame.x > 0.05 && flame.x < 0.6, "{flame}");
            assert!(flame.y < -0.1 && flame.y > -0.9, "{flame}");
            assert!(seen(held.at).x > flame.x + 0.1, "the flame is at the box");
            arms.lower(true, 1.0);
            let top = arms.hold_match(&camera, &lit).point(Vec3::Y * 0.15);
            assert!(seen(top).y < -1.0, "still in view: {}", seen(top));
        }
    }

    #[test]
    fn a_match_burns_down_to_your_fingers() {
        let mut lit = Match::strike();
        assert!(!lit.lit() && !lit.ready() && lit.flame() == 0.0);
        lit.advance(0.5);
        assert!(lit.lit() && !lit.ready(), "a double click is no longer");
        lit.advance(0.2);
        assert!(lit.ready() && lit.flame() == 1.0);
        let high = lit.at().y;
        assert!(lit.advance(9.0));
        assert!(lit.at().y < high / 1.5 && lit.at().y > 0.02);
        assert!(lit.flame() < 1.0 && lit.flame() > 0.2);
        assert!(!lit.advance(0.4));
    }

    #[test]
    fn a_fire_comes_up_and_goes_out() {
        for count in [1, 10, 50, 1000] {
            let mut fire = Fire::new(count);
            let (mut chirps, mut on) = (0, false);
            assert_eq!((fire.power(), fire.smoke(), fire.left()), (0.0, 0.0, 1.0));
            let mut strongest = 0.0_f32;
            while fire.advance(0.02) {
                strongest = strongest.max(fire.power());
                chirps += usize::from(fire.alarmed() && !on);
                on = fire.alarmed();
                if !fire.burning() {
                    assert!(fire.power() < 0.01, "flames in a can you can use again");
                }
                // Nothing chirps before there is any smoke.
                assert!(!on || fire.time() > 6.5 || fire.smoke() > 0.3);
            }
            assert_eq!(strongest, 1.0);
            assert_eq!(chirps, 3 * 3 + 1);
            assert_eq!((fire.soot(), fire.left()), (1.0, 0.0));
            assert_eq!((fire.smoke(), fire.wisp(), fire.power()), (0.0, 0.0, 0.0));
        }
        assert!(Fire::new(1).high() < Fire::new(1000).high());
    }

    #[test]
    fn it_dies_at_once_in_an_empty_can() {
        let (from, can) = (vec3(3.0, 1.5, -1.0), vec3(4.7, 0.3, -1.35));
        assert_eq!(falling(from, can, 0.0), Some(from));
        assert!(falling(from, can, FALL - 0.001).unwrap().distance(can) < 0.02);
        assert!(falling(from, can, FALL).is_none());
        assert!(flare(FALL + 0.1) > 0.5 && !flares(1.0));
        assert_eq!((flare(0.2), flare(0.95)), (0.0, 0.0));
    }

    /// Whether the smoke alarm is in front of this, seen from here.
    fn hides(room: &Room, at: Vec3, place: &Place) -> bool {
        let Some(alarm) = room.smoke_alarm() else {
            return false;
        };
        let half = vec3(ALARM.x, 0.0, ALARM.x) / 2.0;
        let (low, high) = (alarm - half - Vec3::Y * ALARM.y, alarm + half);
        (0..=20)
            .flat_map(|x| (0..=20).map(move |y| vec2(x as f32, y as f32) / 20.0))
            .any(|uv| meets(low, high, at, place.point(uv) - at).is_some_and(|t| t < 1.0))
    }

    #[test]
    fn the_smoke_alarm_hides_no_clock_and_no_window_you_type_in() {
        assert!(workspace().smoke_alarm().is_none());
        for room in [Room::new(&listing(3, 1)), Room::new(&listing(9, 4)), home()] {
            assert!(room.smoke_alarm().is_some());
            let at = Camera::entering(&room).at;
            assert!(!hides(&room, at, &room.clock()));
            for slot in &room.slots {
                assert!(!hides(&room, at, slot), "{slot:?} as you come in");
                for view in [vec2(1920.0, 1080.0), vec2(1080.0, 1920.0)] {
                    let camera = Camera::facing(&room, slot, vec2(1280.0, 720.0), view);
                    assert!(!hides(&room, camera.at, slot), "{slot:?} in {view}");
                }
            }
        }
    }
}
