//! The networks in the sky over the roof: which of them show, where each hangs, and what
//! the antenna points at.
//!
//! Directions are degrees: `az` to the right of the front, and `el` above the horizon.

use crate::{camera::Camera, clerk::hidden, roof::ANTENNA};
use glam::{Vec2, Vec3, vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

/// Within this many degrees you point at one.
const AIMED: f32 = 4.0;
/// Within this many it may be that you meant it, so nothing happens.
const CLOSE: f32 = 7.0;
/// From this many degrees away you begin to hear one, and here it is as clear as it gets.
const AUDIBLE: f32 = 12.0;
const CLEAR: f32 = 2.0;
/// Strangers weaker than this do not show, unless they did already.
const WEAK: u8 = 20;
const FAINT: u8 = 10;
/// How many strangers show at most.
const MOST: usize = 34;
/// Then another takes the place of the weakest, if it is stronger by this much.
const STRONGER: u8 = 15;
/// How many places that are not in front stay free whatever happens.
const ROOM: usize = 8;
/// Seconds for a balloon to come or go.
const FADE: f32 = 0.6;
/// Seconds after which one that is not heard any more goes.
const SILENT: f32 = 30.0;
/// The front, where yours are, is this far to either side.
const FRONT: f32 = 45.0;

/// What it takes to get in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Open,
    Password,
    /// An account, and somebody who knows how to set that up.
    Account,
}

/// A network, by what tells it from others. The same name with and without a password are
/// two, or anybody could pose as yours.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Net {
    /// As it is sent, which need not be text.
    pub ssid: Vec<u8>,
    pub kind: Kind,
}

impl Net {
    /// To be read. Somebody else chose it.
    pub fn name(&self) -> String {
        // What you could not see shows, or a name could read like yours and be another.
        let plain = |c: char| {
            let odd = c.is_control() || c.is_whitespace() && c != ' ' || hidden(c);
            if odd { char::REPLACEMENT_CHARACTER } else { c }
        };
        let name = String::from_utf8_lossy(&self.ssid);
        let name: String = name.chars().map(plain).collect();
        if name.trim().is_empty() {
            return "?".into();
        }
        name
    }

    /// A number that is always the same for it. `salt` gives another.
    fn hash(&self, salt: u32) -> u32 {
        let mut h = 0x811c_9dc5 ^ salt;
        for byte in self.ssid.iter().chain(&[self.kind as u8]) {
            h = (h ^ u32::from(*byte)).wrapping_mul(0x0100_0193);
        }
        h = (h ^ h >> 15).wrapping_mul(0x85eb_ca6b);
        h ^ h >> 13
    }

    /// Which of so many looks it has.
    pub fn look(&self, of: usize) -> usize {
        self.hash(3) as usize % of
    }
}

/// An access point, or all those of a network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    pub net: Net,
    /// In percent.
    pub strength: u8,
    /// You have been on it, so it takes no password.
    pub known: bool,
}

/// One for each network, as strong as its strongest.
pub fn join(heard: Vec<Heard>) -> Vec<Heard> {
    let mut all: Vec<Heard> = Vec::new();
    for one in heard {
        match all.iter_mut().find(|other| other.net == one.net) {
            Some(other) => {
                other.strength = other.strength.max(one.strength);
                other.known |= one.known;
            }
            None => all.push(one),
        }
    }
    all
}

/// From 1 to 4, as its bars and its size show it.
pub fn level(strength: u8) -> u8 {
    match strength {
        75.. => 4,
        50.. => 3,
        30.. => 2,
        _ => 1,
    }
}

/// Which way that is.
pub fn way(az: f32, el: f32) -> Vec3 {
    let (az, el) = (az.to_radians(), el.to_radians());
    vec3(az.cos() * el.cos(), el.sin(), az.sin() * el.cos())
}

/// How far apart two ways are. It is exact for tiny ones too, and 0 for the same.
fn degrees(a: Vec3, b: Vec3) -> f32 {
    a.cross(b).length().atan2(a.dot(b)).to_degrees()
}

/// The shortest way round from one to the other, to the right if it is positive.
fn turn(from: f32, to: f32) -> f32 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Spot {
    az: f32,
    el: f32,
}

/// Where a balloon can be, those in front first, and how many those are. None is behind
/// the water tank.
fn spots() -> (Vec<Spot>, usize) {
    let mut all = Vec::new();
    for (el, step, off) in [(13.0, 15, 0.0), (26.0, 15, 7.5), (39.0, 20, 0.0)] {
        for az in (-180..180).step_by(step) {
            let az = az as f32 + off;
            let hidden = el < 39.0 && (-150.0..=-128.0).contains(&az);
            if !hidden {
                all.push(Spot { az, el });
            }
        }
    }
    let front = |spot: &Spot| spot.az.abs() < FRONT && spot.el < 39.0;
    all.sort_by_key(|spot| !front(spot));
    let count = all.iter().filter(|spot| front(spot)).count();
    (all, count)
}

/// One that you see.
#[derive(Debug, Clone)]
pub struct Balloon {
    pub net: Net,
    pub strength: u8,
    pub known: bool,
    pub az: f32,
    pub el: f32,
    /// How much of it there is yet, or still, from 0 to 1.
    pub shown: f32,
    spot: usize,
    /// Seconds since it was last heard.
    silent: f32,
    leaves: bool,
}

/// What the antenna points at.
#[derive(Debug, Clone, Copy)]
pub enum Aim<'a> {
    At(&'a Balloon),
    /// Near one, but not at it.
    Beside,
    Empty,
}

/// Which way to the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone)]
pub struct Sky {
    pub balloons: Vec<Balloon>,
    /// How many were heard that do not show.
    pub left_out: usize,
    /// The one that you point at, which stays.
    looked_at: Option<Net>,
    spots: Vec<Spot>,
    front: usize,
}

impl Default for Sky {
    fn default() -> Sky {
        let (spots, front) = spots();
        Sky {
            balloons: Vec::new(),
            left_out: 0,
            looked_at: None,
            spots,
            front,
        }
    }
}

impl Sky {
    /// Whether nothing hangs there yet.
    fn free(&self, spot: usize) -> bool {
        self.balloons.iter().all(|balloon| balloon.spot != spot)
    }

    /// The first free one of these places, from its own on.
    fn find(&self, first: usize, among: std::ops::Range<usize>) -> Option<usize> {
        let count = among.len();
        let tries = (0..count).map(|i| among.start + (first + i) % count);
        tries.into_iter().find(|spot| self.free(*spot))
    }

    fn strangers(&self) -> usize {
        self.there().filter(|balloon| !balloon.known).count()
    }

    /// The stranger to go first if there are too many, but not the one that you are `on`.
    fn weakest(&mut self, on: Option<&Net>) -> Option<&mut Balloon> {
        let looked_at = self.looked_at.as_ref();
        let all = self.balloons.iter_mut().filter(|b| !b.leaves && !b.known);
        all.filter(|b| on != Some(&b.net) && looked_at != Some(&b.net))
            .min_by_key(|b| b.strength)
    }

    /// This is what there is to hear now. `saved` are all that you have been on, near or
    /// not, so that one that is out of reach keeps its place for when it is back. Whatever
    /// happens `on` shows, if it was heard.
    pub fn hear(&mut self, heard: Vec<Heard>, saved: &[Net], on: Option<&Net>) {
        let mut heard = join(heard);
        for balloon in &mut self.balloons {
            let now = heard.iter().position(|one| one.net == balloon.net);
            let Some(now) = now else {
                continue;
            };
            let now = &heard[now];
            balloon.known = now.known;
            balloon.strength = now.strength;
            let kept = on == Some(&now.net) || self.looked_at.as_ref() == Some(&now.net);
            if now.known || now.strength >= FAINT || kept {
                (balloon.silent, balloon.leaves) = (0.0, false);
            } else {
                balloon.leaves = true;
            }
        }
        // Some may have been on their way out.
        while self.strangers() > MOST
            && let Some(weakest) = self.weakest(on)
        {
            weakest.leaves = true;
        }
        let count = heard.len();
        heard.retain(|one| self.balloons.iter().all(|b| b.net != one.net));

        // Yours by name, and strangers by strength.
        let homes = homes(saved, self.front);
        heard.sort_by(|a, b| {
            let first = |one: &Heard| (!one.known, on != Some(&one.net));
            first(a).cmp(&first(b)).then_with(|| {
                if a.known {
                    a.net.cmp(&b.net)
                } else {
                    b.strength.cmp(&a.strength).then(a.net.cmp(&b.net))
                }
            })
        });
        let rest = self.front..self.spots.len();
        for one in heard {
            let beside = self.there().filter(|b| b.spot >= self.front).count();
            let room = beside + ROOM < rest.len();
            let hash = one.net.hash(7) as usize;
            let spot = if one.known {
                let home = homes.iter().find(|(net, _)| *net == &one.net);
                let home = home.map_or(hash % self.front, |(_, home)| *home);
                let front = self.find(home, 0..self.front);
                front.or_else(|| self.find(hash, rest.clone()).filter(|_| room))
            } else if on == Some(&one.net)
                || (one.strength >= WEAK && self.strangers() < MOST && room)
            {
                self.find(hash, rest.clone())
            } else if one.strength >= WEAK
                && let Some(spot) = self.find(hash, rest.clone())
                && let Some(weakest) = self.weakest(on)
                && one.strength >= weakest.strength.saturating_add(STRONGER)
            {
                weakest.leaves = true;
                Some(spot)
            } else {
                None
            };
            let Some(spot) = spot else {
                continue;
            };
            let aside = one.net.hash(99);
            let Spot { az, el } = self.spots[spot];
            self.balloons.push(Balloon {
                az: az + (aside % 7) as f32 - 3.0,
                el: el + (aside / 32 % 5) as f32 - 2.0,
                net: one.net,
                strength: one.strength,
                known: one.known,
                shown: 0.0,
                spot,
                silent: 0.0,
                leaves: false,
            });
        }
        self.left_out = count.saturating_sub(self.there().count());
    }

    /// The radio is off, so there is nothing to hear.
    pub fn clear(&mut self) {
        self.left_out = 0;
        for balloon in &mut self.balloons {
            balloon.leaves = true;
        }
    }

    /// Move on by `dt` seconds. What was not heard for long goes, if you `listen` and do
    /// not look at it just now.
    pub fn advance(&mut self, dt: f32, listens: bool, looks_at: Option<&Net>) {
        self.looked_at = looks_at.cloned();
        for balloon in &mut self.balloons {
            if listens {
                balloon.silent += dt;
            }
            let silent = balloon.silent > SILENT && looks_at != Some(&balloon.net);
            let goes = balloon.leaves || silent;
            let by = if goes { -dt } else { dt } / FADE;
            balloon.shown = (balloon.shown + by).clamp(0.0, 1.0);
            balloon.leaves |= goes;
        }
        self.balloons.retain(|b| b.shown > 0.0 || !b.leaves);
    }

    /// Whether some come or go.
    pub fn moving(&self) -> bool {
        let still = |b: &Balloon| !b.leaves && b.shown == 1.0;
        !self.balloons.iter().all(still)
    }

    pub fn find_net(&self, net: &Net) -> Option<&Balloon> {
        self.balloons.iter().find(|b| b.net == *net)
    }

    fn there(&self) -> impl Iterator<Item = &Balloon> {
        self.balloons.iter().filter(|balloon| !balloon.leaves)
    }

    pub fn aim(&self, az: f32, el: f32) -> Aim<'_> {
        let to = way(az, el);
        let off = |b: &Balloon| way(b.az, b.el).dot(to).clamp(-1.0, 1.0).acos().to_degrees();
        let all = self.there().map(|balloon| (off(balloon), balloon));
        match all.min_by(|a, b| a.0.total_cmp(&b.0)) {
            Some((off, balloon)) if off <= AIMED => Aim::At(balloon),
            Some((off, _)) if off <= CLOSE => Aim::Beside,
            // You may have meant one that is just going.
            _ if self.balloons.iter().any(|b| off(b) <= CLOSE) => Aim::Beside,
            _ => Aim::Empty,
        }
    }

    /// How clearly you hear any of them that way, from 0 to 1.
    pub fn clearness(&self, az: f32, el: f32) -> f32 {
        let to = way(az, el);
        let each = self.balloons.iter().map(|b| {
            let near = (AUDIBLE - degrees(way(b.az, b.el), to)) / (AUDIBLE - CLEAR);
            let near = near.clamp(0.0, 1.0);
            near * near * (3.0 - 2.0 * near) * b.shown
        });
        each.fold(0.0, f32::max)
    }

    /// The next one that way. Left and Right go through all of them.
    pub fn next(&self, az: f32, el: f32, which: Next) -> Option<&Balloon> {
        let here = match self.aim(az, el) {
            Aim::At(balloon) => Some(&balloon.net),
            _ => None,
        };
        let (az, el) = match here.and_then(|net| self.find_net(net)) {
            Some(balloon) => (balloon.az, balloon.el),
            None => (az, el),
        };
        let others = self.there().filter(|b| Some(&b.net) != here);
        if matches!(which, Next::Left | Next::Right) {
            let sign = if which == Next::Right { 1.0 } else { -1.0 };
            // Of two above each other, one comes first.
            let far = |b: &Balloon| {
                let round = (sign * (b.az - az)).rem_euclid(360.0);
                let after = sign * (b.el - el) > 0.0;
                if round < 1e-3 && !after { 360.0 } else { round }
            };
            return others.min_by(|a, b| {
                let up = (sign * a.el).total_cmp(&(sign * b.el));
                far(a).total_cmp(&far(b)).then(up)
            });
        }
        let sign = if which == Next::Up { 1.0 } else { -1.0 };
        let way_off = |b: &Balloon| {
            let (up, aside) = (sign * (b.el - el), turn(az, b.az).abs());
            (up > 5.0 && aside < 60.0).then_some(up + aside)
        };
        let all = others.filter_map(|b| Some((way_off(b)?, b)));
        all.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, b)| b)
    }
}

/// Each of yours has a place in front. Only with more than there are places do two have
/// the same.
fn homes(saved: &[Net], front: usize) -> Vec<(&Net, usize)> {
    let mut all: Vec<&Net> = saved.iter().collect();
    all.sort_unstable();
    all.dedup();
    let mut each = vec![0; front];
    let mut homes = Vec::new();
    for (i, net) in all.into_iter().enumerate() {
        let first = net.hash(7) as usize;
        let tries = (0..front).map(|j| (first + j) % front);
        let round = i / front;
        if let Some(home) = tries.into_iter().find(|spot| each[*spot] <= round) {
            each[home] += 1;
            homes.push((net, home));
        }
    }
    homes
}

/// The antenna on its mast.
pub const PIVOT: Vec3 = vec3(ANTENNA.x, 1.45, ANTENNA.y);
/// How far its tip is from there.
pub const REACH: f32 = 1.58;
/// How near you have to stand to take its handles.
const NEAR: f32 = 2.0;
/// How far behind the mast you stand, and how far your eyes are above its top.
const BEHIND: f32 = 1.0;
const OVER: f32 = 0.32;
/// How far down and up it turns.
pub const LOWEST: f32 = -50.0;
pub const HIGHEST: f32 = 82.0;
/// Where it points when nobody has turned it, and how it droops without a radio.
const FIRST: Antenna = Antenna { az: 0.0, el: 12.0 };
pub const DROOP: f32 = -18.0;
/// The box on the mast is this far behind it and that high: its middle and half its size.
pub const BOX_OFF: f32 = 0.1;
pub const BOX: Vec3 = vec3(0.182, 0.87, 0.238);

/// Which way it points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Antenna {
    pub az: f32,
    pub el: f32,
}

impl Default for Antenna {
    fn default() -> Antenna {
        FIRST
    }
}

impl Antenna {
    /// Turned by the camera of whoever holds it.
    pub fn held_by(camera: &Camera) -> Antenna {
        let az = (camera.yaw - FRAC_PI_2).to_degrees();
        Antenna {
            az: turn(0.0, az),
            el: camera.pitch.to_degrees().clamp(LOWEST, HIGHEST),
        }
    }

    /// On its way to another, the shorter way round. `t` goes from 0 to 1.
    pub fn towards(self, to: Antenna, t: f32) -> Antenna {
        let t = t * t * (3.0 - 2.0 * t);
        Antenna {
            az: turn(0.0, self.az + turn(self.az, to.az) * t),
            el: self.el + (to.el - self.el) * t,
        }
    }

    /// How many degrees it is turned from there.
    pub fn apart(self, other: Antenna) -> f32 {
        degrees(self.way(), other.way())
    }

    pub fn way(self) -> Vec3 {
        way(self.az, self.el)
    }

    pub fn tip(self) -> Vec3 {
        PIVOT + self.way() * REACH
    }

    /// What you see with its handles in your hands.
    pub fn view(self) -> Camera {
        Camera {
            at: PIVOT - way(self.az, 0.0) * BEHIND + Vec3::Y * OVER,
            yaw: (self.az.to_radians() + FRAC_PI_2).rem_euclid(TAU),
            pitch: self.el.to_radians(),
        }
    }

    /// The middle of the box's face, and the way to its right as you look at it.
    pub fn face(self) -> (Vec3, Vec3) {
        let ahead = way(self.az, 0.0);
        let middle = PIVOT.with_y(BOX.y) - ahead * BOX_OFF;
        (middle, ahead.cross(Vec3::Y))
    }

    /// How far off somebody has to be looking from to have the box in front, and where on
    /// its face a ray meets it: metres to the right and up.
    pub fn on_box(self, from: Vec3, along: Vec3) -> Option<(f32, Vec2)> {
        let (middle, right) = self.face();
        let normal = -way(self.az, 0.0);
        let towards = along.dot(normal);
        if towards > -1e-4 {
            return None;
        }
        let far = (middle - from).dot(normal) / towards;
        let at = from + along * far - middle;
        let at = Vec2::new(at.dot(right), at.y);
        let inside = at.x.abs() <= BOX.x && at.y.abs() <= BOX.z;
        (far > 0.0 && inside).then_some((far, at))
    }
}

/// Whether you stand near enough to take it.
pub fn in_reach(from: Vec3) -> bool {
    (PIVOT - from).with_y(0.0).length() <= NEAR
}

/// How far along a ray the antenna is, if that meets it: its mast and what is on that.
pub fn antenna_hit(antenna: Antenna, from: Vec3, along: Vec3) -> Option<f32> {
    use crate::aim::meets;
    let mast = Vec3::new(0.16, 0.0, 0.16);
    let (low, high) = (PIVOT.with_y(0.0) - mast, PIVOT + mast + Vec3::Y * 0.1);
    let mast = meets(low, high, from, along);
    // Its boom, as balls along that.
    let way = antenna.way();
    let boom = (-2..=8).filter_map(|i| {
        let ball = PIVOT + way * (i as f32 * 0.2) - from;
        let near = ball.dot(along);
        (near > 0.0 && (ball - along * near).length() < 0.16).then_some(near)
    });
    mast.into_iter().chain(boom).min_by(f32::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{camera::BODY, roof::FLOOR, room::Room};

    fn net(name: &str, kind: Kind) -> Net {
        Net {
            ssid: name.into(),
            kind,
        }
    }

    fn stranger(name: &str, strength: u8) -> Heard {
        Heard {
            net: net(name, Kind::Password),
            strength,
            known: false,
        }
    }

    fn yours(name: &str) -> Heard {
        Heard {
            known: true,
            ..stranger(name, 60)
        }
    }

    /// So many strangers, and so many of yours.
    fn crowd(strangers: usize, known: usize) -> (Vec<Heard>, Vec<Net>) {
        let strength = |i: usize| (i * 37 % 100) as u8;
        let mut all: Vec<_> = (0..strangers)
            .map(|i| stranger(&format!("Stranger {i}"), strength(i)))
            .collect();
        all.extend((0..known).map(|i| yours(&format!("Mine {i}"))));
        let saved = all.iter().filter(|one| one.known);
        let saved = saved.map(|one| one.net.clone()).collect();
        (all, saved)
    }

    fn sky(strangers: usize, known: usize) -> Sky {
        let (heard, saved) = crowd(strangers, known);
        let mut sky = Sky::default();
        sky.hear(heard, &saved, None);
        sky.advance(1.0, false, None);
        sky
    }

    fn apart(a: &Balloon, b: &Balloon) -> f32 {
        let dot = way(a.az, a.el).dot(way(b.az, b.el));
        dot.clamp(-1.0, 1.0).acos().to_degrees()
    }

    #[test]
    fn there_are_places_enough_and_gaps() {
        let (all, front) = spots();
        assert_eq!((all.len(), front), (63, 11));
        for (strangers, known) in [(0, 0), (6, 2), (41, 5), (90, 5), (200, 11), (200, 40)] {
            let sky = sky(strangers, known);
            let shown = sky.balloons.len();
            assert!(all.len() - shown >= if known > 11 { ROOM } else { 18 });
            assert_eq!(shown + sky.left_out, strangers + known);
            let mine = sky.balloons.iter().filter(|b| b.known);
            assert_eq!(mine.count(), known, "all of yours show");
            for (i, a) in sky.balloons.iter().enumerate() {
                // Straight up is always empty.
                assert!(a.el + CLOSE < 50.0);
                for b in &sky.balloons[i + 1..] {
                    assert!(apart(a, b) > 2.0 * AIMED, "{a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn yours_are_in_front_and_strangers_are_not() {
        for balloon in sky(60, 11).balloons {
            // Each hangs up to three degrees beside its place.
            let front = balloon.az.abs() < FRONT - 4.0 && balloon.el < 33.0;
            assert_eq!(front, balloon.known, "{balloon:?}");
        }
    }

    /// Also if others of yours are out of reach, and whatever else there is.
    #[test]
    fn each_keeps_its_place() {
        let (heard, saved) = crowd(0, 8);
        let place = |sky: &Sky, net: &Net| sky.find_net(net).map(|b| (b.az, b.el));
        let mut all = Sky::default();
        all.hear(heard.clone(), &saved, None);
        for one in &heard {
            let mut alone = Sky::default();
            alone.hear(vec![one.clone(), stranger("x", 90)], &saved, None);
            assert_eq!(place(&alone, &one.net), place(&all, &one.net));
        }
        // And none moves while you are up there, whatever becomes of the others.
        let mut busy = sky(60, 3);
        let before = busy.clone();
        let (mut later, saved) = crowd(90, 3);
        later
            .iter_mut()
            .for_each(|one| one.strength = one.strength.max(15) / 3 * 2 + 20);
        later.reverse();
        busy.hear(later, &saved, None);
        for balloon in &before.balloons {
            assert_eq!(place(&busy, &balloon.net), Some((balloon.az, balloon.el)));
        }
    }

    #[test]
    fn a_name_is_one_balloon_but_for_its_kind() {
        let open = Heard {
            net: net("Office", Kind::Open),
            ..stranger("Office", 90)
        };
        let heard = vec![
            stranger("Office", 30),
            yours("Office"),
            stranger("Office", 80),
            open,
        ];
        let all = join(heard);
        assert_eq!(all.len(), 2);
        assert!(all[0].known && all[0].strength == 80);
        assert!(!all[1].known, "anybody can call theirs that");
    }

    #[test]
    fn the_weakest_are_left_out() {
        let mut sky = Sky::default();
        let weak = vec![stranger("a", 19), stranger("b", 20), yours("c")];
        let mut mine = weak.clone();
        mine[2].strength = 1;
        sky.hear(mine.clone(), &[], None);
        let names: Vec<_> = sky.balloons.iter().map(|b| b.net.name()).collect();
        assert_eq!(names, ["c", "b"]);
        assert_eq!(sky.left_out, 1);
        // The one you are on shows however weak it is.
        let mut sky = Sky::default();
        sky.hear(mine, &[], Some(&weak[0].net));
        assert_eq!((sky.balloons.len(), sky.left_out), (3, 0));
        // One that shows does not flicker around the limit.
        sky.hear(
            vec![stranger("a", 90), stranger("b", 15), yours("c")],
            &[],
            None,
        );
        assert_eq!(sky.left_out, 0);
        sky.hear(
            vec![stranger("a", 90), stranger("b", 5), yours("c")],
            &[],
            None,
        );
        assert_eq!(sky.left_out, 1);
        sky.advance(1.0, true, None);
        assert_eq!(sky.balloons.len(), 2);
    }

    #[test]
    fn what_falls_silent_goes_unless_you_look_at_it() {
        let mut sky = sky(0, 2);
        let (heard, saved) = crowd(0, 2);
        let first = heard[0].net.clone();
        for _ in 0..40 {
            sky.advance(1.0, false, None);
        }
        assert_eq!(sky.balloons.len(), 2, "nobody listened");
        sky.advance(20.0, true, None);
        sky.hear(vec![heard[1].clone()], &saved, None);
        sky.advance(11.0, true, Some(&first));
        assert!(!sky.moving() && sky.find_net(&first).is_some());
        sky.advance(0.1, true, None);
        assert!(sky.moving());
        sky.advance(1.0, true, None);
        assert!(sky.find_net(&first).is_none() && !sky.moving());
        // Without a radio all of them go.
        sky.clear();
        assert!(matches!(
            sky.aim(sky.balloons[0].az, sky.balloons[0].el),
            Aim::Beside
        ));
        sky.advance(1.0, false, None);
        assert!(sky.balloons.is_empty());
    }

    /// A click there must not count as one on the empty sky.
    #[test]
    fn one_that_you_point_at_stays_however_weak() {
        let mut sky = Sky::default();
        sky.hear(vec![stranger("a", 30), stranger("b", 30)], &[], None);
        let a = net("a", Kind::Password);
        sky.advance(1.0, true, Some(&a));
        sky.hear(vec![stranger("a", 9), stranger("b", 9)], &[], None);
        let at = |sky: &Sky, name: &str| {
            let net = net(name, Kind::Password);
            let b = sky.find_net(&net).unwrap();
            (b.az, b.el)
        };
        let ((az, el), b) = (at(&sky, "a"), at(&sky, "b"));
        assert!(matches!(sky.aim(az, el), Aim::At(_)));
        assert!(matches!(sky.aim(b.0, b.1), Aim::Beside), "it is going");
        sky.advance(1.0, true, None);
        assert!(matches!(sky.aim(b.0, b.1), Aim::Empty));
    }

    #[test]
    fn a_strong_one_takes_the_place_of_the_weakest() {
        let many = |from: u8| (0..34).map(move |i| stranger(&format!("{i}"), from + i));
        let mut sky = Sky::default();
        sky.hear(many(20).collect(), &[], None);
        let first = net("0", Kind::Password);
        sky.advance(1.0, true, Some(&first));
        let shows = |sky: &Sky, name: &str| {
            let net = net(name, Kind::Password);
            sky.find_net(&net).is_some_and(|b| !b.leaves)
        };
        sky.hear(many(20).chain([stranger("new", 30)]).collect(), &[], None);
        assert!(!shows(&sky, "new"), "hardly any stronger");
        for _ in 0..2 {
            // Also if it is heard again before the other has gone.
            sky.hear(many(20).chain([stranger("new", 90)]).collect(), &[], None);
            assert!(shows(&sky, "new") && shows(&sky, "0") && !shows(&sky, "1"));
            assert_eq!((sky.strangers(), sky.left_out), (MOST, 1));
        }
    }

    #[test]
    fn it_helps_you_aim_and_a_near_miss_is_none() {
        let sky = sky(0, 1);
        let (az, el) = (sky.balloons[0].az, sky.balloons[0].el);
        for (off, wanted) in [
            (0.0, "at"),
            (3.9, "at"),
            (4.1, "beside"),
            (6.9, "beside"),
            (7.1, ""),
        ] {
            for sign in [-1.0, 1.0] {
                let found = match sky.aim(az, el + sign * off) {
                    Aim::At(balloon) => {
                        assert_eq!(balloon.net.name(), "Mine 0");
                        "at"
                    }
                    Aim::Beside => "beside",
                    Aim::Empty => "",
                };
                assert_eq!(found, wanted, "{off} off");
            }
        }
        assert!(matches!(sky.aim(az, HIGHEST), Aim::Empty));
    }

    #[test]
    fn the_arrows_go_through_all_of_them() {
        let sky = sky(60, 9);
        for which in [Next::Right, Next::Left] {
            let mut seen = Vec::new();
            let (mut az, mut el) = (0.0, 70.0);
            for _ in 0..sky.balloons.len() {
                let next = sky.next(az, el, which).unwrap();
                (az, el) = (next.az, next.el);
                seen.push(next.net.clone());
            }
            seen.sort();
            seen.dedup();
            assert_eq!(seen.len(), sky.balloons.len(), "{which:?}");
        }
        let (mut az, mut el) = (0.0, -20.0);
        let mut rows = 0;
        while let Some(next) = sky.next(az, el, Next::Up) {
            assert!(next.el > el);
            (az, el) = (next.az, next.el);
            rows += 1;
        }
        assert!(rows >= 3);
        assert!(sky.next(az, el, Next::Down).unwrap().el < el);
        assert!(Sky::default().next(0.0, 0.0, Next::Right).is_none());
    }

    #[test]
    fn you_hear_a_balloon_before_you_are_at_it() {
        let mut sky = Sky::default();
        assert_eq!(sky.clearness(0.0, 20.0), 0.0);
        sky.hear(vec![yours("one")], &[], None);
        sky.advance(10.0, false, None);
        let (az, el) = (sky.balloons[0].az, sky.balloons[0].el);
        assert_eq!(sky.clearness(az, el), 1.0);
        let all: Vec<f32> = (0..30).map(|i| sky.clearness(az, el + i as f32)).collect();
        assert!(all.windows(2).all(|w| w[1] <= w[0]), "{all:?}");
        assert!(all[CLOSE as usize] > 0.3 && all[13] == 0.0, "{all:?}");
    }

    #[test]
    fn a_name_cannot_do_anything() {
        let name = |bytes: &[u8]| {
            let ssid = bytes.to_vec();
            Net {
                ssid,
                kind: Kind::Open,
            }
            .name()
        };
        assert_eq!(name(b"Caf\xc3\xa9\n\x1b[31m"), "Café\u{fffd}\u{fffd}[31m");
        assert_eq!(name(b"  "), "?");
        for hidden in [
            '\u{202e}', '\u{200b}', '\u{ad}', '\u{3164}', '\u{2029}', '\0',
        ] {
            let posing = format!("Ho{hidden}me");
            assert_eq!(name(posing.as_bytes()), "Ho\u{fffd}me");
        }
        assert_eq!(name(b"\xff!"), "\u{fffd}!");
    }

    #[test]
    fn you_turn_it_all_the_way_round_without_hitting_anything() {
        let room = Room::roof();
        for az in (-180..180).step_by(5) {
            for el in [LOWEST, 0.0, HIGHEST] {
                let antenna = Antenna { az: az as f32, el };
                let view = antenna.view();
                let back = Antenna::held_by(&view);
                assert!(turn(back.az, antenna.az).abs() < 0.01 && (back.el - el).abs() < 0.01);
                let inside = FLOOR.from + BODY;
                assert!(view.at.x > inside.x && view.at.z > inside.y);
                assert!(
                    !crate::roof::blocks(Vec2::new(view.at.x, view.at.z)),
                    "{az}"
                );
                assert!(in_reach(view.at));
                assert!(antenna.way().dot(view.forward()) > 0.999);
            }
        }
        assert!(room.is_roof());
    }

    #[test]
    fn the_box_is_below_you_as_you_hold_it() {
        for az in [-170.0, 0.0, 90.0] {
            let antenna = Antenna { az, el: 0.0 };
            let eye = antenna.view().at;
            let (middle, right) = antenna.face();
            let (_, at) = antenna.on_box(eye, (middle - eye).normalize()).unwrap();
            assert!(at.length() < 1e-3);
            let aside = middle + right * 0.1 + Vec3::Y * 0.05;
            let (_, at) = antenna.on_box(eye, (aside - eye).normalize()).unwrap();
            assert!((at - Vec2::new(0.1, 0.05)).length() < 1e-3, "{at}");
            assert!(antenna.on_box(eye, antenna.way()).is_none());
            // Within how far you can look down with it.
            let down = (middle - eye).normalize().y.asin().to_degrees();
            assert!(down > LOWEST, "{down}");
        }
    }
}
