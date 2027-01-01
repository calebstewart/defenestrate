//! Coffee, which keeps you awake for a while: how a cup gets cold, where the mug stands
//! at the edge of the picture, and how you hold the thermos and pour from it.
//!
//! Places in the picture are laid out as if it were 1280 wide: to the right of its left
//! edge, and up from its bottom.

use crate::{
    camera::{Camera, HALF_WIDTH},
    carry::Arms,
    hands::basis,
    lens::Pose,
    room::Quad,
};
use glam::{Quat, Vec2, Vec3, vec2};
use std::time::Duration;

/// How long a cup keeps you awake.
pub const LASTS: Duration = Duration::from_secs(60 * 60);
/// From these minutes on there is a wisp of steam less, and in the end none.
const THINNER: [u64; 3] = [20, 38, 55];

/// How much of a cup is left after this long, from 1 to 0.
pub fn left(age: Duration) -> f32 {
    1.0 - (age.as_secs_f32() / LASTS.as_secs_f32()).min(1.0)
}

/// How many wisps of steam it still has.
pub fn wisps(age: Duration) -> usize {
    let minutes = age.as_secs() / 60;
    THINNER.iter().filter(|from| minutes < **from).count()
}

/// The mug's radius at its rim and its foot, and how high it is.
pub const MUG: (f32, f32, f32) = (0.04, 0.032, 0.07);
/// The space the thermos takes up when it lies there: how long and how thick it is.
pub const THERMOS: Vec2 = vec2(0.32, 0.09);
/// How far up its mouth is from its middle.
pub const MOUTH: f32 = 0.127;

/// How far you look down on them, in radians.
const ABOVE: f32 = 0.36;
/// How far away they are: too near to poke into a wall, and the mug before whatever you
/// hold.
const MUG_AWAY: f32 = 0.15;
const THERMOS_AWAY: f32 = 0.175;
/// How large their pictures are, in units to a metre of theirs.
const MUG_SIZE: f32 = 1300.0;
const THERMOS_SIZE: f32 = 1200.0;

/// Where the mug's middle is at rest, and where you do not see it.
const CORNER: Vec2 = vec2(1203.0, 64.0);
pub const HIDDEN: f32 = -75.0;
/// How far its left side and its rim are from its middle, with some air.
const ASIDE: f32 = 62.0;
const RIM: f32 = 62.0;
/// How much higher the steam gets than the rim.
const STEAM: f32 = 148.0;
/// Below this you would hardly see it, and it goes altogether.
const LOWEST: f32 = -30.0;
/// How far it moves in a second.
const SPEED: f32 = 420.0;

/// How tall the steam is with the mug this far up, from 0 to 1.
pub fn steam(level: f32) -> f32 {
    ((level + 55.0) / (CORNER.y + 55.0)).clamp(0.0, 1.0)
}

/// How far up the mug may be beside a window that leaves this much room to its right and
/// below it, or if there is none.
pub fn level(room: Option<Vec2>) -> f32 {
    let Some(room) = room else {
        return CORNER.y;
    };
    if room.x >= 1280.0 - CORNER.x + ASIDE {
        return CORNER.y;
    }
    // Then its steam has to stay below the window: this solves
    // `level + RIM + STEAM * steam(level) = room.y`.
    let slope = STEAM / (CORNER.y + 55.0);
    let fits = (room.y - RIM - 55.0 * slope) / (1.0 + slope);
    if fits < LOWEST {
        HIDDEN
    } else {
        fits.min(CORNER.y)
    }
}

/// Move it on towards where it belongs.
pub fn towards(level: f32, to: f32, dt: f32) -> f32 {
    level + (to - level).clamp(-SPEED * dt, SPEED * dt)
}

/// Seconds for the mug to come up, for the coffee to run, and for the mug to get to its
/// corner.
const UP: f32 = 0.3;
const RUNS: f32 = 1.6;
const AWAY: f32 = 0.35;
/// When you hear it run.
pub const SPLASH: f32 = UP;

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Filling the mug.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pour {
    time: f32,
    /// How full it was.
    had: f32,
}

impl Pour {
    /// Into a mug that has this much left, if you have one.
    pub fn new(had: Option<f32>) -> Pour {
        Pour {
            time: 0.0,
            had: had.unwrap_or(0.0),
        }
    }

    /// Go on for `dt` seconds. False once the mug is back in its corner.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.time += dt;
        self.time < UP + RUNS + AWAY
    }

    pub fn time(&self) -> f32 {
        self.time
    }

    /// How full the mug is by now.
    pub fn full(&self) -> f32 {
        self.had + (1.0 - self.had) * ((self.time - UP) / RUNS).clamp(0.0, 1.0)
    }

    /// Whether the coffee runs.
    pub fn runs(&self) -> bool {
        (UP..UP + RUNS).contains(&self.time)
    }

    /// How much of the steam there is: none under the thermos.
    pub fn steams(&self) -> f32 {
        1.0 - self.tipped()
    }

    /// How far the thermos is tipped, and the mug below it, from 0 to 1.
    fn tipped(&self) -> f32 {
        smooth(self.time / UP) * (1.0 - smooth((self.time - UP - RUNS) / AWAY))
    }
}

/// How much higher the picture is than usual, for its width.
fn taller(view: Vec2) -> f32 {
    (view.y / view.x * 1280.0 - USUAL).max(0.0)
}

/// How large and where the mug and the thermos are in the picture as you pour. In a
/// flat picture all of it is smaller, and in a tall one further up.
struct Pouring {
    share: f32,
    mug: Vec2,
    thermos: Vec2,
}

/// How high most pictures are.
const USUAL: f32 = 720.0;
/// How far the thermos turns until it pours, and leans before that, in radians.
const TIPS: f32 = 1.85;
const LEANS: f32 = -0.16;
/// How much larger the mug is then.
const NEARER: f32 = 1.5;

impl Pouring {
    fn new(view: Vec2) -> Pouring {
        let share = (view.y / view.x * 1280.0 / USUAL).min(1.0);
        let up = taller(view) * 0.4;
        let thermos = vec2(985.0, 415.0 * share + up);
        // Its mouth is over the mug.
        let mouth = thermos + Vec2::from_angle(TIPS).perp() * MOUTH * THERMOS_SIZE * share;
        Pouring {
            share,
            mug: vec2(mouth.x, 185.0 * share + up),
            thermos,
        }
    }
}

/// Something at this place in the picture, with so many units to a metre of its own. It
/// looks as if it were in the middle of your view: this near to its edge the room's
/// perspective would skew it.
fn seen(camera: &Camera, view: Vec2, at: Vec2, away: f32, size: f32, turn: Quat) -> Pose {
    let [right, up, ahead] = basis(camera);
    let unit = HALF_WIDTH / 640.0;
    let (x, y) = (
        at.x * unit - HALF_WIDTH,
        at.y * unit - HALF_WIDTH * view.y / view.x,
    );
    let line = ahead + right * x + up * y;
    let own = |v: Vec3| (right * v.x + up * v.y + line * v.z) * size * unit * away;
    Pose {
        at: camera.at + line * away,
        right: own(turn * Vec3::X),
        up: own(turn * Vec3::Y),
        ahead: own(turn * Vec3::Z),
    }
}

impl Arms {
    /// Where the mug is with its middle this far up, or while you pour.
    pub fn hold_mug(&self, camera: &Camera, view: Vec2, level: f32, pour: Option<&Pour>) -> Pose {
        let sway = self.sway();
        let walks = vec2(7.0 * sway.side, -5.0 * sway.step - 2.0 * sway.swing);
        let (mut at, mut size) = (vec2(CORNER.x, level) + walks, 1.0);
        if let Some(pour) = pour {
            let (to, t) = (Pouring::new(view), pour.tipped());
            at = at.lerp(to.mug, t);
            size += (NEARER * to.share - size) * t;
        }
        let turn = Quat::from_rotation_x(-ABOVE);
        seen(camera, view, at, MUG_AWAY, MUG_SIZE * size, turn)
    }

    /// Where the thermos is while you hold it, or pour from it.
    pub fn hold_thermos(&self, camera: &Camera, view: Vec2, pour: Option<&Pour>) -> Pose {
        let sway = self.sway();
        // As far below the middle as in any other picture, or it would be out of reach.
        let up = taller(view) * 0.5;
        let mut at = vec2(
            950.0 + 24.0 * sway.side,
            105.0 + up - 16.0 * sway.step - 6.0 * sway.swing,
        );
        let (mut turned, mut size) = (LEANS - 0.04 * sway.side, 1.0);
        if let Some(pour) = pour {
            let (to, t) = (Pouring::new(view), pour.tipped());
            at = at.lerp(to.thermos, t);
            turned += (TIPS - turned) * t;
            size += (to.share - size) * t;
        }
        at.y -= (420.0 + up) * sway.lowered;
        let turn = Quat::from_rotation_z(turned) * Quat::from_rotation_x(-ABOVE * 0.6);
        seen(camera, view, at, THERMOS_AWAY, THERMOS_SIZE * size, turn)
    }
}

impl Pose {
    /// The thermos on its side in the bag, filling this.
    pub fn thermos_lying(on: &Quad) -> Pose {
        let size = on.across.length() / THERMOS.x;
        let out = on.down.cross(on.across).normalize_or(Vec3::Y);
        Pose {
            at: on.centre,
            right: on.down.normalize_or(Vec3::Z) * size,
            up: on.across / THERMOS.x,
            ahead: -out * size,
        }
    }

    /// The front of the mug, with all of it behind that, for throwing it.
    pub fn mug_front(&self) -> Quad {
        let (radius, _, high) = MUG;
        Quad {
            centre: self.point(-Vec3::Z * radius),
            across: self.right * 2.0 * radius,
            down: -self.up * high,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    use crate::{
        belt,
        camera::{BODY, EYE},
        walkman,
    };

    const VIEWS: [Vec2; 5] = [
        vec2(1280.0, 800.0),
        vec2(1920.0, 1080.0),
        vec2(800.0, 600.0),
        vec2(3440.0, 1440.0),
        vec2(1080.0, 1920.0),
    ];

    fn looking(yaw: f32, pitch: f32) -> Camera {
        Camera {
            at: vec3(1.0, EYE, -2.0),
            yaw,
            pitch,
        }
    }

    fn minutes(minutes: u64) -> Duration {
        Duration::from_secs(minutes * 60)
    }

    /// The corners of the box around the mug, and around the thermos.
    fn corners(pose: &Pose, half: Vec3) -> [Vec3; 8] {
        std::array::from_fn(|i| {
            let side = |bit: usize| if i & bit == 0 { -1.0 } else { 1.0 };
            pose.point(half * vec3(side(1), side(2), side(4)))
        })
    }

    const MUG_HALF: Vec3 = vec3(MUG.0, MUG.2 / 2.0, MUG.0);
    const THERMOS_HALF: Vec3 = vec3(THERMOS.y / 2.0, THERMOS.x / 2.0, THERMOS.y / 2.0);

    /// In units from the bottom left.
    fn on_picture(camera: &Camera, view: Vec2, at: Vec3) -> Vec2 {
        let ndc = camera.view_projection(view).project_point3(at);
        (vec2(ndc.x, ndc.y) + 1.0) / 2.0 * view * 1280.0 / view.x
    }

    #[test]
    fn a_cup_gets_cold_within_an_hour() {
        assert_eq!((left(minutes(0)), left(minutes(30))), (1.0, 0.5));
        assert_eq!((left(LASTS), left(minutes(600))), (0.0, 0.0));
        let all: Vec<_> = (0..60).map(|m| wisps(minutes(m))).collect();
        assert!(all.is_sorted_by(|a, b| a >= b));
        assert_eq!([all[0], all[20], all[40], all[55]], [3, 2, 1, 0]);
    }

    #[test]
    fn the_mug_is_beside_all_else_and_clear_of_walls() {
        for view in VIEWS {
            for (yaw, pitch) in [(0.0, 0.0), (2.0, 1.4), (4.0, -1.4)] {
                let camera = looking(yaw, pitch);
                let arms = Arms::default();
                let pose = arms.hold_mug(&camera, view, CORNER.y, None);
                for corner in corners(&pose, MUG_HALF) {
                    assert!(corner.distance(camera.at) < BODY);
                    let at = on_picture(&camera, view, corner);
                    assert!(at.x > 1280.0 - ASIDE - (1280.0 - CORNER.x), "{at}");
                    assert!(at.x < 1280.0 && at.y > 0.0, "{at}");
                }
                // The far end of the Walkman.
                let sight = belt::Sight::belt(&camera, view, &walkman::THING, 30.0, (0.0, 0.0));
                let end = (sight.at.x + walkman::SIZE.x * sight.dot) * 1280.0 / view.x;
                if view.x >= 1280.0 {
                    assert!(end < CORNER.x - ASIDE, "{end}");
                }
                let gone = arms.hold_mug(&camera, view, HIDDEN, None);
                for corner in corners(&gone, MUG_HALF) {
                    let at = on_picture(&camera, view, corner);
                    assert!(at.y < 0.0, "still in view: {at}");
                }
            }
        }
    }

    #[test]
    fn it_sinks_until_it_covers_no_window() {
        assert_eq!(level(None), CORNER.y);
        // Two thirds of the screen, as usual.
        assert_eq!(level(Some(vec2(213.0, 120.0))), CORNER.y);
        let mut last = f32::MAX;
        for below in (0..400).rev().map(|below| below as f32) {
            let level = level(Some(vec2(20.0, below)));
            assert!(level <= last);
            last = level;
            if level > HIDDEN {
                let top = level + RIM + STEAM * steam(level);
                assert!(top <= below + 0.01, "{top} with {below} below");
            }
        }
        assert_eq!(last, HIDDEN);
        assert_eq!(steam(HIDDEN), 0.0);
        assert_eq!(steam(CORNER.y), 1.0);
    }

    #[test]
    fn coffee_runs_into_the_mug() {
        for view in VIEWS {
            let camera = looking(0.3, -0.2);
            let arms = Arms::default();
            let mut pour = Pour::new(None);
            let start = arms.hold_mug(&camera, view, CORNER.y, None);
            let first = arms.hold_mug(&camera, view, CORNER.y, Some(&pour));
            assert!(first.at.distance(start.at) < 1e-5);
            let mut ran = 0;
            while pour.advance(1.0 / 60.0) {
                let mug = arms.hold_mug(&camera, view, CORNER.y, Some(&pour));
                let thermos = arms.hold_thermos(&camera, view, Some(&pour));
                for corner in corners(&mug, MUG_HALF)
                    .into_iter()
                    .chain(corners(&thermos, THERMOS_HALF))
                {
                    assert!(corner.distance(camera.at) < BODY);
                }
                if !pour.runs() {
                    continue;
                }
                ran += 1;
                let seen = |at| on_picture(&camera, view, at);
                let mouth = seen(thermos.point(Vec3::Y * MOUTH));
                let rim = seen(mug.point(Vec3::Y * MUG.2 / 2.0));
                let wide = seen(mug.point(vec3(MUG.0, MUG.2 / 2.0, 0.0))).x - rim.x;
                assert!((mouth.x - rim.x).abs() < wide * 0.6, "{mouth} {rim}");
                assert!(mouth.y > rim.y + 20.0, "{mouth} {rim}");
            }
            assert!(ran > 90);
            assert_eq!(pour.full(), 1.0);
            let end = arms.hold_mug(&camera, view, CORNER.y, Some(&pour));
            assert!(end.at.distance(start.at) < 1e-4);
        }
        // What was left is not lost.
        assert_eq!(Pour::new(Some(0.4)).full(), 0.4);
    }

    #[test]
    fn the_thermos_goes_down_with_your_arms() {
        for view in VIEWS {
            let camera = looking(1.0, 0.5);
            let mut arms = Arms::default();
            let held = arms.hold_thermos(&camera, view, None);
            let top = on_picture(&camera, view, held.point(Vec3::Y * THERMOS_HALF.y));
            assert!(top.y > 200.0 && top.x > 640.0 && top.x < 1280.0);
            arms.lower(true, 1.0);
            let low = arms.hold_thermos(&camera, view, None);
            for corner in corners(&low, THERMOS_HALF) {
                assert!(on_picture(&camera, view, corner).y < 0.0);
            }
        }
    }

    #[test]
    fn lying_it_fills_its_space() {
        let on = Quad {
            centre: vec3(1.0, 0.0, 2.0),
            across: Vec3::X * 0.32,
            down: Vec3::Z * 0.09,
        };
        for corner in corners(&Pose::thermos_lying(&on), THERMOS_HALF) {
            let off = (corner - on.centre).abs();
            assert!(off.x < 0.1601 && off.z < 0.0451, "{off}");
        }
    }

    #[test]
    fn thrown_it_starts_with_its_front_to_you() {
        let camera = looking(0.0, 0.0);
        let pose = Arms::default().hold_mug(&camera, VIEWS[0], CORNER.y, None);
        let front = pose.mug_front();
        let out = front.down.cross(front.across);
        assert!(out.dot(camera.at - front.centre) > 0.0);
        assert!(front.centre.distance(camera.at) < pose.at.distance(camera.at));
    }
}
