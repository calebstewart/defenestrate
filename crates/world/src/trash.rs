//! What you can do with the trash can: carry it, shake it out of the window, or
//! squat in front of it and tip it out on the floor. Nothing here knows what the
//! papers stand for, other than by a number.

use crate::{
    bag::Dice,
    camera::{Camera, HALF_WIDTH},
    carry::Arms,
    hands::basis,
    machines::{Machine, TRASH},
    room::{Area, Room},
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// How high the can is, as it stands and as it lies.
pub const HIGH: f32 = 0.58;
const LYING: f32 = 0.17;
/// Papers and trashed directories, from their middle.
pub const PAPER: f32 = 0.085;
pub const FOLDER: f32 = 0.115;

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// As `Camera::between`, but at the end exactly there.
fn glide(from: &Camera, to: &Camera, t: f32) -> Camera {
    if t >= 1.0 {
        return *to;
    }
    Camera::between(from, to, t)
}

fn towards(at: Vec3, to: Vec3) -> Camera {
    let way = to - at;
    Camera {
        at,
        yaw: way.x.atan2(-way.z).rem_euclid(TAU),
        pitch: way.y.atan2(vec2(way.x, way.z).length()),
    }
}

/// Where the can is, and which way it points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// The middle of its bottom.
    pub base: Vec3,
    /// From there to its opening.
    pub axis: Vec3,
    /// In your hands it is smaller and nearer than it looks, so that it does not
    /// poke through a wall you stand at.
    pub scale: f32,
}

impl Pose {
    /// In its spot.
    pub fn upright() -> Pose {
        let middle = TRASH.floor.middle();
        Pose {
            base: vec3(middle.x, 0.0, middle.y),
            axis: Vec3::Y,
            scale: 1.0,
        }
    }

    /// On its side, with its opening towards you.
    pub fn lying() -> Pose {
        Pose {
            base: vec3(4.55, LYING, -1.35),
            axis: vec3(-1.0, 0.104, 0.0).normalize(),
            scale: 1.0,
        }
    }

    /// In front of you, in both arms.
    pub fn held(camera: &Camera, arms: &Arms) -> Pose {
        const NEARER: f32 = 0.3;
        let sway = arms.sway();
        let [right, up, ahead] = basis(camera);
        let at = right * 0.03 * sway.side + ahead * 0.78
            - up * (0.78 + 0.02 * sway.step + 0.01 * sway.swing);
        let flat = vec3(ahead.x, 0.0, ahead.z).normalize_or(up);
        let lean = flat * 0.12 + right * 0.05 * sway.side;
        Pose {
            base: camera.at + at * NEARER,
            axis: (Vec3::Y + lean).normalize(),
            scale: NEARER,
        }
    }

    /// `t` runs from 0 to 1.
    pub fn between(a: &Pose, b: &Pose, t: f32) -> Pose {
        if t <= 0.0 || t >= 1.0 {
            return if t <= 0.0 { *a } else { *b };
        }
        let t = ease(t);
        Pose {
            base: a.base.lerp(b.base, t),
            axis: a.axis.lerp(b.axis, t).normalize_or(b.axis),
            scale: a.scale + (b.scale - a.scale) * t,
        }
    }

    /// `along` its axis, 1 being its opening.
    pub fn point(&self, along: f32) -> Vec3 {
        self.base + self.axis * HIGH * self.scale * along
    }
}

/// The can on its side, for pointing at it.
pub fn lying_can() -> Machine {
    Machine {
        floor: Area {
            from: vec2(3.95, -1.56),
            to: vec2(4.57, -1.14),
        },
        height: 0.4,
    }
}

impl Room {
    /// Squatting in front of the can, so that all that comes out of it is in the
    /// picture.
    pub fn at_trash(&self, view: Vec2) -> Camera {
        let mut camera = Camera {
            at: vec3(2.0, 1.05, -1.6),
            yaw: FRAC_PI_2,
            pitch: -0.66,
        };
        // In a wide picture there is less room above and below, so sit back.
        while camera.at.x > -0.5 && !spread().all(|at| in_picture(&camera, view, at)) {
            camera.at -= camera.forward() * 0.05;
        }
        camera
    }

    /// How far from the window you may get with the can, if you pick it up here.
    pub fn leash(&self, camera: &Camera) -> f32 {
        (self.from_window(camera) + 0.5).max(3.0)
    }

    /// How far from the window you are, on the floor.
    pub fn from_window(&self, camera: &Camera) -> f32 {
        let off = self.outside.centre - camera.at;
        vec2(off.x, off.z).length()
    }
}

/// The corners of where papers can lie, and the top of the highest pile.
fn spread() -> impl Iterator<Item = Vec3> {
    let [low, high] = [REACH.from - FOLDER, REACH.to + FOLDER];
    [
        vec3(low.x, 0.0, low.y),
        vec3(low.x, 0.0, high.y),
        vec3(high.x, 0.1, low.y),
        vec3(high.x, 0.1, high.y),
        vec3(high.x, 0.8, MIDDLE.y - 0.85),
        vec3(high.x, 0.8, MIDDLE.y + 0.85),
    ]
    .into_iter()
}

fn in_picture(camera: &Camera, view: Vec2, at: Vec3) -> bool {
    let [right, up, ahead] = basis(camera);
    let off = at - camera.at;
    let seen = vec2(off.dot(right), off.dot(up)) / off.dot(ahead);
    let half = vec2(HALF_WIDTH, HALF_WIDTH * view.y / view.x);
    seen.abs().cmple(half * 0.98).all()
}

/// Where the middles of papers can lie on the floor: clear of the copier and of
/// the steps in the home room.
const REACH: Area = Area {
    from: vec2(2.6, -2.76),
    to: vec2(3.8, -0.48),
};
/// The middle of the pile.
const MIDDLE: Vec2 = vec2(3.28, -1.62);
/// Places tried for each paper. It takes the lowest.
const TRIES: usize = 5;
/// Seconds for a paper to roll out or hop elsewhere, to drop when one under it
/// goes, and to go back in the can.
const ROLL: f32 = 0.5;
const DROP: f32 = 0.22;
const BACK: f32 = 0.34;
const HOP: f32 = 0.34;

/// A crumpled paper on the floor.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Paper {
    id: u32,
    size: f32,
    /// Where it lies, or is going.
    at: Vec3,
    spin: f32,
    from: Vec3,
    /// Seconds since it set off for there, less than nothing if it waits, and how
    /// long that takes.
    time: f32,
    takes: f32,
    hop: f32,
}

impl Paper {
    fn share(&self) -> f32 {
        (self.time / self.takes).clamp(0.0, 1.0)
    }

    fn now(&self) -> Vec3 {
        let t = self.share();
        self.from.lerp(self.at, ease(t)) + Vec3::Y * self.hop * (t * PI).sin()
    }

    fn go(&mut self, to: Vec3, wait: f32, takes: f32, hop: f32) {
        self.from = self.now();
        self.at = to;
        self.time = -wait;
        self.takes = takes;
        self.hop = hop;
    }
}

/// A paper as you see it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ball {
    pub id: u32,
    pub at: Vec3,
    /// From its middle.
    pub size: f32,
    pub turn: f32,
    /// How thick it is from the room to the window, 1 being round.
    pub depth: f32,
}

/// All that lies on the floor.
#[derive(Debug, Clone)]
pub struct Pile {
    /// What was trashed last comes first, and mostly lies on top.
    papers: Vec<Paper>,
    dice: Dice,
    gathering: bool,
}

/// Where a paper comes to rest on those that lie there already.
fn rest(size: f32, at: Vec2, below: &[(Vec3, f32)]) -> Vec3 {
    // Crumpled as they are, they sink into each other a little.
    const SINK: f32 = 0.85;
    let mut y = size * SINK;
    for (other, wide) in below {
        let reach = (size + wide) * SINK;
        let off = at.distance_squared(vec2(other.x, other.z));
        if off < reach * reach {
            y = y.max(other.y + (reach * reach - off).sqrt() * 0.62);
        }
    }
    vec3(at.x, y, at.y)
}

impl Pile {
    /// Tip these out of the can, each with whether it is large. They lie
    /// differently for every `toss`.
    pub fn tip(papers: impl IntoIterator<Item = (u32, bool)>, toss: u64) -> Pile {
        let mouth = Pose::lying().point(0.5);
        let papers = papers.into_iter().map(|(id, large)| Paper {
            id,
            size: if large { FOLDER } else { PAPER },
            at: mouth,
            spin: 0.0,
            from: mouth,
            time: 0.0,
            takes: ROLL,
            hop: 0.0,
        });
        let mut pile = Pile {
            papers: papers.collect(),
            dice: Dice(toss),
            gathering: false,
        };
        pile.scatter();
        for index in 0..pile.papers.len() {
            // Once the can has fallen over.
            let wait = 0.16 + (index as f32 * 0.012).min(0.5) * (1.0 + pile.dice.roll());
            let paper = &mut pile.papers[index];
            (paper.from, paper.time, paper.hop) = (mouth, -wait, 0.12);
        }
        pile
    }

    /// Everything lands somewhere else.
    fn scatter(&mut self) {
        let count = self.papers.len();
        let wide = if count < 2 {
            0.1
        } else {
            (0.3 + 0.085 * (count as f32).sqrt()).min(1.12)
        };
        let mut below = Vec::with_capacity(count);
        for paper in self.papers.iter_mut().rev() {
            let dice = &mut self.dice;
            let mut best: Option<Vec3> = None;
            for _ in 0..TRIES {
                let (sin, cos) = (dice.roll() * PI).sin_cos();
                let out = ((dice.roll() + 1.0) / 2.0).powf(0.6) * wide;
                let at = (MIDDLE + vec2(cos * 0.6, sin) * out).clamp(REACH.from, REACH.to);
                let lies = rest(paper.size, at, &below);
                if best.is_none_or(|best| lies.y < best.y - 0.02) {
                    best = Some(lies);
                }
            }
            let at = best.expect("tried at least once");
            below.push((at, paper.size));
            paper.go(at, (dice.roll() + 1.0) * 0.08, ROLL, HOP);
            paper.spin = dice.roll() * PI;
        }
    }

    /// Shake it all up.
    pub fn jiggle(&mut self) {
        if !self.gathering {
            self.scatter();
        }
    }

    /// One goes, and what lay on it drops. Says where it was.
    pub fn take(&mut self, id: u32) -> Option<Vec3> {
        let index = self.papers.iter().position(|paper| paper.id == id)?;
        let paper = self.papers.remove(index);
        if !self.gathering {
            let mut below = Vec::with_capacity(self.papers.len());
            for paper in self.papers.iter_mut().rev() {
                let lies = rest(paper.size, vec2(paper.at.x, paper.at.z), &below);
                if lies.distance_squared(paper.at) > 1e-8 {
                    paper.go(lies, 0.0, DROP, 0.0);
                }
                below.push((lies, paper.size));
            }
        }
        Some(paper.now())
    }

    /// Another lands on top, from there or out of the can.
    pub fn add(&mut self, id: u32, large: bool, from: Option<Vec3>) {
        if self.gathering {
            return;
        }
        let size = if large { FOLDER } else { PAPER };
        let below: Vec<_> = self.papers.iter().map(|p| (p.at, p.size)).collect();
        let at = MIDDLE + vec2(self.dice.roll(), self.dice.roll()) * 0.2;
        let paper = Paper {
            id,
            size,
            at: rest(size, at, &below),
            spin: self.dice.roll() * PI,
            from: from.unwrap_or(Pose::lying().point(0.5)),
            time: 0.0,
            takes: ROLL,
            hop: 0.12,
        };
        self.papers.insert(0, paper);
    }

    /// Everything goes back in the can.
    pub fn gather(&mut self) {
        self.gathering = true;
        let mouth = Pose::lying().point(0.7);
        let count = self.papers.len().max(1) as f32;
        for (index, paper) in self.papers.iter_mut().enumerate() {
            paper.go(mouth, 0.12 * index as f32 / count, BACK, 0.1);
        }
    }

    pub fn advance(&mut self, dt: f32) {
        for paper in &mut self.papers {
            paper.time += dt;
        }
        if self.gathering {
            self.papers.retain(|paper| paper.time < paper.takes);
        }
    }

    pub fn moving(&self) -> bool {
        self.papers.iter().any(|paper| paper.time < paper.takes)
    }

    /// Whether everything is back in the can.
    pub fn gathered(&self) -> bool {
        self.gathering && self.papers.is_empty()
    }

    pub fn len(&self) -> usize {
        self.papers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.papers.is_empty()
    }

    pub fn balls(&self) -> impl Iterator<Item = Ball> {
        self.papers.iter().map(|paper| Ball {
            id: paper.id,
            at: paper.now(),
            size: paper.size,
            turn: paper.spin + (1.0 - paper.share()) * 5.0,
            depth: 1.0,
        })
    }

    /// The nearest in this direction, and how far that is.
    pub fn pointed(&self, from: Vec3, way: Vec3) -> Option<(u32, f32)> {
        let hits = self.balls().filter_map(|ball| {
            let off = ball.at - from;
            let along = off.dot(way);
            let beside = off.length_squared() - along * along;
            let reach = (ball.size * 0.94).powi(2);
            (along > 0.0 && beside < reach).then_some((ball.id, along - (reach - beside).sqrt()))
        });
        hits.min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// The one that comes `by` places after this one, and round again.
    pub fn along(&self, from: Option<u32>, by: isize) -> Option<u32> {
        let count = self.papers.len() as isize;
        let at = from.and_then(|id| self.papers.iter().position(|paper| paper.id == id));
        let to = match at {
            Some(at) => at as isize + by,
            None if by > 0 => by - 1,
            None => by,
        };
        (count > 0).then(|| self.papers[to.rem_euclid(count) as usize].id)
    }
}

/// The inside of the glass, if the view is only painted on it.
const GLASS: f32 = 4.955;

/// Something that went out of the window, as you see it. In the home room it is
/// just out there. Elsewhere the view is a picture, so it is where it would seem to
/// be on that. `None` once it is behind the sill.
fn outdoors(room: &Room, eye: Vec3, ball: Ball) -> Option<Ball> {
    if room.home.is_some() || ball.at.x <= GLASS {
        return Some(ball);
    }
    let share = (GLASS - eye.x) / (ball.at.x - eye.x);
    let ball = Ball {
        at: eye + (ball.at - eye) * share,
        size: ball.size * share,
        depth: 0.3,
        ..ball
    };
    let hole = &room.outside;
    let off = ball.at - hole.centre;
    let half = hole.size / 2.0;
    let within = off.z.abs() < half.x - ball.size && off.y + ball.size > -half.y;
    within.then_some(ball)
}

/// Seconds from holding the can to having shaken it out, and until the last paper
/// is out of sight.
const SHAKE: f32 = 2.1;
const SHAKEN: f32 = 4.2;
/// Seconds to lean out, and when you turn back.
const LEAN: f32 = 0.35;
const TURN: f32 = 1.65;
/// Papers that fall at most, however many there are.
pub const FALLING: usize = 40;

/// Shaking the can out of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shake {
    from: Camera,
    held: Pose,
    time: f32,
}

impl Shake {
    pub fn new(from: &Camera, held: Pose) -> Shake {
        Shake {
            from: *from,
            held,
            time: 0.0,
        }
    }

    /// Go on for `dt` seconds. False once all is still.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.time += dt;
        self.time < SHAKEN
    }

    /// Whether you are still at it.
    pub fn busy(&self) -> bool {
        self.time < SHAKE
    }

    pub fn camera(&self) -> Camera {
        let lean = towards(vec3(3.2, 1.72, -1.35), vec3(5.0, 1.55, -2.2));
        if self.time < TURN {
            glide(&self.from, &lean, self.time / LEAN)
        } else {
            let back = (self.time - TURN) / (SHAKE - TURN - 0.03);
            glide(&lean, &self.from.landed(), back)
        }
    }

    /// The can over the sill.
    fn out(&self, room: &Room) -> Pose {
        // Elsewhere there is a wall behind the picture.
        let x = if room.home.is_some() { 4.62 } else { 4.2 };
        let mut pose = Pose {
            base: vec3(x, 1.98, -2.3),
            axis: vec3(0.8, -0.62, 0.0).normalize(),
            scale: 1.0,
        };
        let t = ((self.time - LEAN) / (TURN - LEAN)).clamp(0.0, 1.0);
        let shaken = (t * 3.0 * TAU).sin();
        pose.base += vec3(-0.03 + 0.03 * shaken, 0.09 * shaken, 0.0);
        pose.axis = (pose.axis + Vec3::Y * 0.16 * shaken).normalize();
        pose
    }

    pub fn pose(&self, room: &Room) -> Pose {
        let out = self.out(room);
        if self.time < LEAN {
            Pose::between(&self.held, &out, self.time / LEAN)
        } else {
            let back = (self.time - TURN) / (SHAKE - TURN - 0.05);
            let mut pose = Pose::between(&out, &Pose::upright(), back);
            // It turns upright on the way, and must not touch the wall.
            pose.base.x -= 0.3 * (back.clamp(0.0, 1.0) * PI).sin().max(0.0);
            pose
        }
    }

    /// How much is still in it, from 1 to 0.
    pub fn left(&self) -> f32 {
        1.0 - (self.time - 0.45).clamp(0.0, 1.0)
    }

    /// The papers that fall, as `eye` sees them, given which are large. Their ids
    /// count from 0.
    pub fn falling(&self, room: &Room, eye: Vec3, large: &[bool]) -> Vec<Ball> {
        let count = large.len().min(FALLING);
        let last = if room.home.is_some() { 2.6 } else { 1.1 };
        let balls = large
            .iter()
            .take(count)
            .enumerate()
            .filter_map(|(i, large)| {
                let time = self.time - 0.45 - i as f32 / count.max(8) as f32;
                if !(0.0..last).contains(&time) {
                    return None;
                }
                let mut dice = Dice(i as u64);
                let mut roll = || (dice.roll() + 1.0) / 2.0;
                let mouth = self.out(room).point(0.95);
                let aside = (roll() - 0.5) * (0.22 + time * 1.4);
                let ball = Ball {
                    id: i as u32,
                    at: vec3(
                        mouth.x + time * (1.6 + roll() * 1.8),
                        1.62 - 4.2 * time * time + 0.25 * time * roll(),
                        mouth.z + aside,
                    ),
                    size: if *large { FOLDER } else { PAPER },
                    turn: time * 8.0 * (roll() - 0.3),
                    depth: 1.0,
                };
                outdoors(room, eye, ball)
            });
        balls.collect()
    }
}

/// Seconds to toss one paper out and squat again, and until it is out of sight.
const TOSS: f32 = 1.65;
const TOSSED: f32 = 3.3;
/// When it leaves your hand, and when it is out.
const THROW: f32 = 0.42;
const OUT: f32 = 0.75;
/// When you squat down again.
const SQUAT: f32 = 1.25;

/// Standing up to toss one paper out of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Toss {
    squat: Camera,
    time: f32,
}

impl Toss {
    pub fn new(squat: &Camera) -> Toss {
        Toss {
            squat: *squat,
            time: 0.0,
        }
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        self.time += dt;
        self.time < TOSSED
    }

    pub fn busy(&self) -> bool {
        self.time < TOSS
    }

    /// Whether it is out of your hands, and out of the room.
    pub fn thrown(&self) -> bool {
        self.time >= OUT
    }

    pub fn camera(&self) -> Camera {
        let stand = towards(vec3(2.35, 1.65, -1.7), vec3(5.0, 1.35, -2.1));
        if self.time < SQUAT {
            glide(&self.squat, &stand, self.time / 0.4)
        } else {
            let back = (self.time - SQUAT) / (TOSS - SQUAT - 0.03);
            glide(&stand, &self.squat, back)
        }
    }

    /// Where the paper is, as `eye` sees it.
    pub fn paper(&self, room: &Room, eye: Vec3) -> Option<Ball> {
        let camera = self.camera();
        let [right, _, ahead] = basis(&camera);
        let flat = vec3(ahead.x, 0.0, ahead.z).normalize_or(Vec3::X);
        let drop = Vec3::Y * (camera.pitch * 0.5 - 0.24);
        let hand = camera.at + flat * 0.75 + right * 0.3 + drop;
        let sill = vec3(5.02, 1.85, -2.15);
        let (at, turn) = if self.time < THROW {
            (hand, 0.0)
        } else if self.time < OUT {
            let t = (self.time - THROW) / (OUT - THROW);
            let up = Vec3::Y * 0.28 * (t * PI).sin();
            (hand.lerp(sill, t) + up, t * 4.0)
        } else {
            let fell = self.time - OUT;
            let at = sill + vec3(fell * 2.6, -3.6 * fell * fell, 0.0);
            (at, 4.0 + fell * 9.0)
        };
        let last = if room.home.is_some() { 2.5 } else { 0.9 };
        let ball = Ball {
            id: 0,
            at,
            size: PAPER,
            turn,
            depth: 1.0,
        };
        let ball = (self.time < OUT + last).then_some(ball)?;
        outdoors(room, eye, ball)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machines::COPIER;
    use crate::scan::Listing;

    fn room(home: bool) -> Room {
        Room::new(&Listing {
            path: "/".into(),
            entries: vec![],
            crowded_above: false,
            home,
        })
    }

    fn dump(count: u32, toss: u64) -> Pile {
        let mut pile = Pile::tip((0..count).map(|id| (id, id % 9 == 1)), toss);
        settle(&mut pile);
        pile
    }

    fn settle(pile: &mut Pile) {
        for _ in 0..200 {
            pile.advance(0.02);
        }
        assert!(!pile.moving());
    }

    /// Whether it touches the floor or another paper.
    fn supported(pile: &Pile, ball: &Ball) -> bool {
        ball.at.y < ball.size
            || pile.balls().any(|other| {
                let near = other.at.distance(ball.at) < (other.size + ball.size) * 1.01;
                other.id != ball.id && other.at.y < ball.at.y && near
            })
    }

    const VIEWS: [Vec2; 5] = [
        vec2(1280.0, 800.0),
        vec2(1920.0, 1080.0),
        vec2(3440.0, 1440.0),
        vec2(1024.0, 768.0),
        vec2(1000.0, 1000.0),
    ];

    #[test]
    fn everything_lands_in_the_picture_and_clear_of_furniture() {
        for room in [room(false), room(true)] {
            let steps = room.home.iter().flat_map(|home| &home.furniture);
            let mut taken: Vec<Area> = steps.map(|piece| piece.floor).collect();
            taken.push(COPIER.floor);
            for (toss, count) in [1, 2, 9, 40, 340, 500].into_iter().enumerate() {
                let mut pile = dump(count, toss as u64);
                for _ in 0..3 {
                    for ball in pile.balls() {
                        let at = vec2(ball.at.x, ball.at.z);
                        for area in &taken {
                            assert!(!area.holds(at, Vec2::splat(-ball.size)), "{at}");
                        }
                        assert!(ball.at.y < 0.85, "{}", ball.at);
                        for view in VIEWS {
                            let camera = room.at_trash(view);
                            assert!(in_picture(&camera, view, ball.at), "{view} {}", ball.at);
                        }
                    }
                    pile.jiggle();
                    settle(&mut pile);
                }
            }
        }
    }

    #[test]
    fn nothing_floats_when_one_goes() {
        let mut pile = dump(120, 3);
        while !pile.is_empty() {
            assert!(pile.balls().all(|ball| supported(&pile, &ball)));
            let lowest = pile.balls().min_by(|a, b| a.at.y.total_cmp(&b.at.y));
            assert!(pile.take(lowest.unwrap().id).is_some());
            settle(&mut pile);
        }
        assert_eq!(pile.take(1), None);
    }

    #[test]
    fn it_lies_differently_each_time() {
        let all = |pile: &Pile| pile.balls().map(|ball| ball.at).collect::<Vec<_>>();
        let mut pile = dump(9, 1);
        assert_eq!(all(&pile), all(&dump(9, 1)));
        assert_ne!(all(&pile), all(&dump(9, 2)));
        let before = all(&pile);
        pile.jiggle();
        // It sets off from where it is.
        let hop = all(&pile).into_iter().zip(&before);
        assert!(hop.into_iter().all(|(a, b)| a.distance(*b) < 1e-4));
        settle(&mut pile);
        assert_ne!(all(&pile), before);
    }

    #[test]
    fn the_wheel_reaches_every_paper() {
        let pile = dump(50, 1);
        let mut at = None;
        let mut seen: Vec<u32> = (0..50)
            .map(|_| {
                at = pile.along(at, 1);
                at.unwrap()
            })
            .collect();
        assert_eq!(seen[0], 0, "what was trashed last");
        assert_eq!(pile.along(at, 1), Some(0));
        assert_eq!(pile.along(None, -1), Some(49));
        seen.sort();
        assert_eq!(seen, (0..50).collect::<Vec<_>>());
        assert_eq!(dump(0, 1).along(None, 1), None);
    }

    #[test]
    fn points_at_the_nearest() {
        let camera = room(false).at_trash(VIEWS[0]);
        let pile = dump(1, 1);
        let ball = pile.balls().next().unwrap();
        let way = (ball.at - camera.at).normalize();
        assert_eq!(pile.pointed(camera.at, way).unwrap().0, 0);
        assert!(pile.pointed(camera.at, -way).is_none());
        // The can is apart from it.
        let can = lying_can();
        let way = (Pose::lying().point(0.5) - camera.at).normalize();
        assert!(can.hit(camera.at, way).is_some());
        assert!(pile.pointed(camera.at, way).is_none());
    }

    #[test]
    fn papers_come_out_and_go_back() {
        let mut pile = Pile::tip((0..9).map(|id| (id, false)), 1);
        let mouth = Pose::lying().point(0.5);
        assert!(pile.balls().all(|ball| ball.at == mouth));
        settle(&mut pile);
        pile.add(77, false, None);
        settle(&mut pile);
        assert_eq!((pile.len(), pile.along(None, 1)), (10, Some(77)));
        assert!(pile.balls().all(|ball| supported(&pile, &ball)));
        pile.gather();
        assert!(!pile.gathered());
        settle(&mut pile);
        assert!(pile.gathered());
    }

    #[test]
    fn you_can_step_back_a_little_with_the_can() {
        let room = room(false);
        let mut camera = Camera::entering(&room);
        let far = room.from_window(&camera);
        assert!(far > 3.0 && room.leash(&camera) == far + 0.5);
        camera.at = vec3(4.0, 1.65, -1.8);
        assert_eq!(room.leash(&camera), 3.0);
    }

    #[test]
    fn the_can_stays_in_the_room() {
        for home in [false, true] {
            let room = room(home);
            let from = Camera::entering(&room);
            let held = Pose::held(&from, &Arms::default());
            let mut shake = Shake::new(&from, held);
            assert_eq!(shake.pose(&room), held);
            assert_eq!(shake.camera(), from);
            let large = [false; 60];
            let mut fell = 0;
            while shake.advance(0.01) {
                let camera = shake.camera();
                if shake.busy() {
                    let pose = shake.pose(&room);
                    let rim = 0.21 * pose.scale * pose.axis.y.abs();
                    assert!(home || pose.point(1.0).x + rim < 4.95, "{pose:?}");
                }
                let falling = shake.falling(&room, camera.at, &large);
                assert!(falling.len() <= FALLING);
                fell = fell.max(falling.len());
                for ball in falling {
                    assert!(home || ball.at.x <= GLASS + 1e-3);
                }
            }
            assert!(fell > 10, "{fell}");
            assert_eq!(shake.camera(), from);
            let end = shake.pose(&room).base;
            assert!(end.distance(Pose::upright().base) < 1e-5);
            assert_eq!(shake.left(), 0.0);
        }
    }

    #[test]
    fn a_toss_ends_where_it_began() {
        for home in [false, true] {
            let room = room(home);
            let squat = room.at_trash(VIEWS[0]);
            let mut toss = Toss::new(&squat);
            assert_eq!(toss.camera(), squat);
            while toss.busy() {
                let ball = toss.paper(&room, toss.camera().at);
                assert!(toss.thrown() || ball.is_some());
                toss.advance(0.01);
            }
            assert_eq!(toss.camera(), squat);
            while toss.advance(0.01) {}
            assert_eq!(toss.paper(&room, squat.at), None);
        }
    }
}
