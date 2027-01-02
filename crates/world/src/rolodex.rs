//! The Rolodex: a card for every application, narrowed by typing. Where its
//! cards are, and the way of one that is pulled out to become a window.
//!
//! In its own terms x is to your right, y up, and z away from you. While it is
//! open in front of you those are metres from your eye, as it looks: it is
//! really smaller and nearer, like the key.

use crate::{
    aim::onto,
    apps::Entry,
    camera::{BODY, Camera, HALF_WIDTH},
    carry::Arms,
    hands::{NEARER, basis},
    room::Quad,
    search::{find, find_word, lowercase},
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::ops::Range;

/// How large a card is.
pub const CARD: Vec2 = vec2(0.2, 0.122);
/// Where the bottom of the front card is.
pub const FOOT: Vec3 = vec3(0.0, -0.128, 0.42);
/// How far cards lean away from you, in radians.
const TILT: f32 = 0.2;
/// From one card to the next behind it.
const HIGHER: f32 = 0.0225;
const DEEPER: f32 = 0.016;
/// How far a card has turned once it has flipped to the front and down.
const FLIPPED: f32 = 2.5;
/// How many cards show behind the front one, more or less.
const BEHIND: f32 = 7.6;
/// How far a card comes up when you point at it.
const LIFTED: f32 = 0.006;
/// In your hand, or in the bag, it is closed: smaller, its cards together.
const CLOSED: f32 = 0.6;
const TOGETHER: f32 = 0.35;
/// The lowest point you must see of it when it is open.
const LOWEST: f32 = -0.172;

/// A card that matches what you typed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Match {
    entry: usize,
    /// The part of the name that was typed, in bytes.
    found: Option<Range<usize>>,
}

#[derive(Debug, Clone, Default)]
pub struct Rolodex {
    entries: Vec<Entry>,
    query: String,
    /// The best first.
    matches: Vec<Match>,
    /// Which of those you are at, and which is in front by now, on the way.
    picked: usize,
    front: f32,
    /// The application you opened last.
    last: Option<String>,
}

/// A card you can see.
#[derive(Debug, Clone, PartialEq)]
pub struct Card<'a> {
    pub entry: &'a Entry,
    pub found: Option<Range<usize>>,
    /// Which of the matching ones it is.
    pub index: usize,
    /// How far it is behind the front, in cards. Less than nothing if it is
    /// flipping over.
    pub depth: f32,
}

impl Card<'_> {
    /// Whether you see its back.
    pub fn turned(&self) -> bool {
        // It has passed your line of sight.
        self.depth < -1.77 / FLIPPED
    }

    /// Where it is on the Rolodex.
    pub fn quad(&self, picked: bool, together: f32) -> Quad {
        let lifted = if picked && self.depth > 0.5 {
            LIFTED
        } else {
            0.0
        };
        place(self.depth, lifted, together)
    }
}

/// Where the front card is, at rest.
pub fn front() -> Quad {
    place(0.0, 0.0, 1.0)
}

fn place(depth: f32, lifted: f32, together: f32) -> Quad {
    let back = depth.max(0.0) * together;
    let turn = TILT - (-depth).clamp(0.0, 1.0) * FLIPPED;
    let up = vec3(0.0, turn.cos(), turn.sin());
    let foot = FOOT + vec3(0.0, lifted + back * HIGHER, back * DEEPER);
    Quad {
        centre: foot + up * CARD.y / 2.0,
        across: Vec3::X * CARD.x,
        down: -up * CARD.y,
    }
}

impl Rolodex {
    /// Put in the cards for what is installed now, in order, and start over.
    pub fn fill(&mut self, entries: Vec<Entry>) {
        self.entries = entries;
        self.reset();
    }

    /// Nothing typed, and the application you opened last in front.
    pub fn reset(&mut self) {
        self.query.clear();
        self.search();
        let last = self.last.as_ref();
        let last = last.and_then(|id| self.entries.iter().position(|e| e.id == *id));
        self.picked = last.unwrap_or(0);
        self.front = self.picked as f32;
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// How many cards match, and how many there are.
    pub fn count(&self) -> (usize, usize) {
        (self.matches.len(), self.entries.len())
    }

    pub fn put(&mut self, c: char) {
        if !c.is_control() {
            self.query.push(c);
            self.search();
        }
    }

    pub fn erase(&mut self) {
        if self.query.pop().is_some() {
            self.search();
        }
    }

    /// Start over. False if there was nothing to clear.
    pub fn clear(&mut self) -> bool {
        let typed = !self.query.is_empty();
        if typed {
            self.reset();
        }
        typed
    }

    fn search(&mut self) {
        (self.picked, self.front) = (0, 0.0);
        let query = lowercase(&self.query);
        let entries = self.entries.iter().enumerate();
        if query.is_empty() {
            let all = entries.map(|(entry, _)| Match { entry, found: None });
            self.matches = all.collect();
            return;
        }
        let mut found: Vec<(u32, Match)> = entries
            .filter_map(|(i, entry)| {
                let (rank, found) = rank(entry, &query)?;
                Some((rank, Match { entry: i, found }))
            })
            .collect();
        // Otherwise they stay in order.
        found.sort_by_key(|(rank, _)| *rank);
        self.matches = found.into_iter().map(|(_, found)| found).collect();
    }

    /// The card you are at.
    pub fn picked(&self) -> usize {
        self.picked
    }

    /// The name of the app whose windows call themselves this.
    pub fn named(&self, app_id: &str) -> Option<&str> {
        let entry = self.entries.iter().find(|entry| entry.calls_itself(app_id));
        entry.map(|entry| entry.name.as_str())
    }

    pub fn entry(&self, index: usize) -> Option<&Entry> {
        self.entries.get(self.matches.get(index)?.entry)
    }

    /// Flip on by this many cards.
    pub fn step(&mut self, by: isize) {
        let last = self.matches.len().saturating_sub(1);
        self.picked = self.picked.saturating_add_signed(by).min(last);
    }

    /// Flip to the first card of the next letter, or of the one before.
    pub fn letter(&mut self, on: bool) {
        let letter = |i: usize| {
            let first = self.entry(i)?.name.chars().next()?;
            first.to_lowercase().next()
        };
        let mut to = self.picked;
        if on {
            while to < self.matches.len() && letter(to) == letter(self.picked) {
                to += 1;
            }
            if to == self.matches.len() {
                return;
            }
        } else {
            let first = |mut i: usize| {
                while i > 0 && letter(i - 1) == letter(i) {
                    i -= 1;
                }
                i
            };
            to = first(first(to).saturating_sub(1));
        }
        self.picked = to;
    }

    /// Remember this one as the last you opened.
    pub fn used(&mut self, index: usize) {
        self.last = self.entry(index).map(|entry| entry.id.clone());
    }

    /// Flip on for `dt` seconds.
    pub fn advance(&mut self, dt: f32) {
        let left = self.picked as f32 - self.front;
        // Far away they fly by.
        let speed = if left.abs() > 12.0 { 22.0 } else { 13.0 };
        self.front += left * (1.0 - (-dt * speed).exp());
        if (self.picked as f32 - self.front).abs() < 0.002 {
            self.front = self.picked as f32;
        }
    }

    pub fn flipping(&self) -> bool {
        self.front != self.picked as f32
    }

    /// The cards you can see, the front one first.
    pub fn cards(&self) -> impl Iterator<Item = Card<'_>> {
        let from = (self.front.floor() as usize).saturating_sub(1);
        let all = self.matches.iter().enumerate().skip(from);
        let cards = all.map(|(index, found)| Card {
            entry: &self.entries[found.entry],
            found: found.found.clone(),
            index,
            depth: index as f32 - self.front,
        });
        cards
            .skip_while(|card| card.depth <= -1.0)
            .take_while(|card| card.depth <= BEHIND)
    }

    /// The card in this direction, while the Rolodex is open like this.
    pub fn pointed(&self, pose: &Pose, eye: Vec3, way: Vec3) -> Option<usize> {
        // The nearest is always the one in front.
        let mut standing = self.cards().filter(|card| card.depth > -0.5);
        let hit = |card: &Card| onto(eye, way, &pose.quad(&card.quad(false, 1.0))).is_some();
        standing.find(hit).map(|card| card.index)
    }
}

/// How good a match this is, the lower the better.
fn rank(entry: &Entry, query: &[char]) -> Option<(u32, Option<Range<usize>>)> {
    let anywhere = find(&entry.name, query);
    if anywhere.as_ref().is_some_and(|found| found.start == 0) {
        return Some((0, anywhere));
    }
    if let Some(found) = find_word(&entry.name, query) {
        return Some((1, Some(found)));
    }
    if anywhere.is_some() {
        return Some((2, anywhere));
    }
    let mut words = [&entry.what].into_iter().chain(&entry.keywords);
    words
        .any(|text| find_word(text, query).is_some())
        .then_some((3, None))
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Where the Rolodex is and how it is turned.
#[derive(Debug, Clone, Copy)]
pub struct Pose {
    at: Vec3,
    right: Vec3,
    up: Vec3,
    ahead: Vec3,
    /// How close its cards are, from 0 to 1.
    pub together: f32,
}

impl Pose {
    /// On its back, filling this.
    pub fn lying(on: &Quad) -> Pose {
        let out = on.down.cross(on.across).normalize_or(Vec3::Y);
        let scale = on.across.length() / 0.29;
        let right = on.across.normalize_or(Vec3::X) * scale;
        let up = -on.down.normalize_or(Vec3::Z) * scale;
        let ahead = -out * scale;
        let middle = FOOT + vec3(0.0, 0.008, 0.02);
        Pose {
            at: on.centre - right * middle.x - up * middle.y - ahead * middle.z,
            right,
            up,
            ahead,
            together: TOGETHER,
        }
    }

    pub fn point(&self, own: Vec3) -> Vec3 {
        self.at + self.direction(own)
    }

    fn direction(&self, own: Vec3) -> Vec3 {
        self.right * own.x + self.up * own.y + self.ahead * own.z
    }

    pub fn quad(&self, own: &Quad) -> Quad {
        Quad {
            centre: self.point(own.centre),
            across: self.direction(own.across),
            down: self.direction(own.down),
        }
    }

    /// Dropping out of view, `time` seconds after you pulled out a card.
    /// `None` once it has.
    pub fn sinking(&self, time: f32) -> Option<Pose> {
        let by = smooth((time - 0.25) / 0.4) * 0.7;
        (time < 0.7).then(|| Pose {
            at: self.at - self.up * by,
            ..*self
        })
    }
}

impl Arms {
    /// Where the Rolodex is while you hold it: closed at your side if `open` is
    /// 0, in front of you if it is 1. `view` is the picture's size.
    pub fn hold_rolodex(&self, camera: &Camera, open: f32, view: Vec2) -> Pose {
        let sway = self.sway();
        let open = smooth(open);
        let scale = mix(CLOSED, 1.0, open);
        // Very wide pictures are not high enough for all of it.
        let lift = (-LOWEST - HALF_WIDTH * view.y / view.x * FOOT.z).max(0.0);
        let pivot = FOOT + Vec3::Z * 0.04;
        let to = vec3(
            mix(0.165 + 0.012 * sway.side, 0.0, open),
            mix(-0.15 - 0.008 * sway.step, pivot.y + lift, open) - 0.34 * sway.lowered,
            mix(0.4, pivot.z, open),
        );
        let (sin, cos) = mix(-0.42, 0.0, open).sin_cos();
        let [right, up, ahead] = basis(camera);
        let seen = |v: Vec3| (right * v.x + up * v.y + ahead * v.z) * NEARER;
        let [x, y, z] = [vec3(cos, 0.0, sin), Vec3::Y, vec3(-sin, 0.0, cos)].map(|v| v * scale);
        Pose {
            at: camera.at + seen(to - x * pivot.x - y * pivot.y - z * pivot.z),
            right: seen(x),
            up: seen(y),
            ahead: seen(z),
            together: mix(TOGETHER, 1.0, open),
        }
    }
}

/// Seconds for a card to come out and become a window.
const PULL: f32 = 0.95;

/// A card on its way from the Rolodex to your side, or to a wall.
#[derive(Debug, Clone, Copy)]
pub struct Pull {
    /// Where on the Rolodex it was.
    from: Quad,
    time: f32,
}

impl Pull {
    pub fn new(card: &Card) -> Pull {
        Pull {
            from: card.quad(false, 1.0),
            time: 0.0,
        }
    }

    /// Move on by `dt` seconds. False once it is there.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.time += dt;
        self.time < PULL
    }

    /// How far it has turned from a card into a window, from 0 to 1.
    pub fn share(&self) -> f32 {
        smooth((self.time - 0.3) / 0.65)
    }

    /// Close enough to the end to say what you can do with it.
    pub fn nearly_there(&self) -> bool {
        self.time > 0.8
    }

    /// Where it is, coming from a Rolodex in this `pose`.
    pub fn quad(&self, pose: &Pose, to: &Quad) -> Quad {
        // First up, out of the others.
        let out = smooth(self.time / 0.38);
        let up = -self.from.down * 1.02 * out;
        let from = pose.quad(&Quad {
            centre: self.from.centre + up - Vec3::Z * 0.02 * out,
            ..self.from
        });
        let share = self.share();
        let rise = pose.up.normalize_or(Vec3::Y) * (share * std::f32::consts::PI).sin() * 0.012;
        Quad {
            centre: from.centre.lerp(to.centre, share) + rise,
            across: from.across.lerp(to.across, share),
            down: from.down.lerp(to.down, share),
        }
    }
}

const _: () = assert!(NEARER * 0.6 < BODY);

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, what: &str) -> Entry {
        Entry {
            id: name.to_lowercase(),
            name: name.into(),
            what: what.into(),
            keywords: vec!["thing".into()],
            exec: vec!["x".into()],
            ..Entry::default()
        }
    }

    fn filled(names: &[(&str, &str)]) -> Rolodex {
        let mut rolodex = Rolodex::default();
        rolodex.fill(names.iter().map(|(n, w)| entry(n, w)).collect());
        rolodex
    }

    fn many(count: usize) -> Rolodex {
        let names: Vec<_> = (0..count).map(|i| format!("App {i:03}")).collect();
        filled(&names.iter().map(|n| (&n[..], "")).collect::<Vec<_>>())
    }

    fn typed(rolodex: &mut Rolodex, text: &str) -> Vec<String> {
        rolodex.reset();
        text.chars().for_each(|c| rolodex.put(c));
        let (count, _) = rolodex.count();
        (0..count)
            .map(|i| rolodex.entry(i).unwrap().name.clone())
            .collect()
    }

    fn eye() -> Camera {
        Camera {
            at: vec3(1.0, 1.65, -2.0),
            yaw: 2.3,
            pitch: 0.4,
        }
    }

    const VIEW: Vec2 = vec2(1280.0, 800.0);

    #[test]
    fn the_best_match_comes_first() {
        let mut rolodex = filled(&[
            ("Calculator", ""),
            ("Credits", ""),
            ("Files", "Edit nothing"),
            ("Text Editor", ""),
            ("Editor", ""),
        ]);
        assert_eq!(
            typed(&mut rolodex, "ed"),
            ["Editor", "Text Editor", "Credits", "Files"]
        );
        let found: Vec<_> = rolodex.cards().map(|card| card.found).collect();
        assert_eq!(found, [Some(0..2), Some(5..7), Some(2..4), None]);
        assert_eq!(typed(&mut rolodex, "THING").len(), 5);
        assert!(typed(&mut rolodex, "zz").is_empty());
        assert!(rolodex.entry(rolodex.picked()).is_none());
        rolodex.erase();
        rolodex.erase();
        assert_eq!(rolodex.count(), (5, 5));
    }

    #[test]
    fn starts_over_at_what_you_opened_last() {
        let mut rolodex = many(40);
        rolodex.step(30);
        rolodex.used(30);
        assert_eq!(typed(&mut rolodex, "00").len(), 10);
        assert!(rolodex.clear());
        assert_eq!(rolodex.picked(), 30);
        assert!(!rolodex.clear());
        rolodex.fill(vec![entry("Only", "")]);
        assert_eq!(rolodex.picked(), 0, "it is gone");
    }

    #[test]
    fn flips_by_card_and_by_letter() {
        let names = ["Ape", "ant", "Bee", "Cat", "cow", "Cub"];
        let mut rolodex = filled(&names.map(|name| (name, "")));
        let mut at = |on| {
            rolodex.letter(on);
            rolodex.picked()
        };
        assert_eq!([at(true), at(true), at(true)], [2, 3, 3]);
        assert_eq!([at(false), at(false), at(false)], [2, 0, 0]);
        rolodex.step(isize::MAX);
        assert_eq!(rolodex.picked(), 5);
        rolodex.step(isize::MIN);
        assert_eq!(rolodex.picked(), 0);
        let mut empty = Rolodex::default();
        empty.step(1);
        empty.letter(true);
        empty.letter(false);
        assert_eq!(empty.cards().count(), 0);
    }

    #[test]
    fn a_few_cards_show_and_come_to_rest() {
        let mut rolodex = many(300);
        assert_eq!(rolodex.cards().count(), 8);
        rolodex.step(200);
        for _ in 0..90 {
            rolodex.advance(1.0 / 60.0);
            assert!(rolodex.cards().count() <= 9);
        }
        assert!(!rolodex.flipping());
        let front = rolodex.cards().next().unwrap();
        assert_eq!((front.index, front.depth), (200, 0.0));
    }

    #[test]
    fn you_can_point_at_every_card_you_see() {
        let mut rolodex = many(30);
        rolodex.step(10);
        rolodex.advance(5.0);
        let camera = eye();
        let pose = Arms::default().hold_rolodex(&camera, 1.0, VIEW);
        for (i, card) in rolodex.cards().enumerate() {
            // Its top edge sticks out above the one before.
            let quad = pose.quad(&card.quad(false, 1.0));
            let at = quad.centre - quad.down * 0.45;
            let pointed = rolodex.pointed(&pose, camera.at, at - camera.at);
            assert_eq!(pointed, Some(10 + i));
        }
        let beside = pose.point(FOOT + Vec3::X * 0.2);
        assert_eq!(rolodex.pointed(&pose, camera.at, beside - camera.at), None);
    }

    #[test]
    fn all_of_it_shows_and_stays_out_of_the_walls() {
        for view in [VIEW, vec2(1000.0, 1000.0), vec2(3440.0, 1440.0)] {
            let camera = eye();
            let rolodex = many(30);
            let pose = Arms::default().hold_rolodex(&camera, 1.0, view);
            let seen = |at| camera.view_projection(view).project_point3(at);
            for card in rolodex.cards() {
                let quad = pose.quad(&card.quad(false, 1.0));
                for (x, y) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
                    let at = quad.centre + quad.across * x + quad.down * y;
                    assert!(at.distance(camera.at) < BODY);
                    assert!(seen(at).abs().cmplt(Vec3::ONE).all(), "{}", seen(at));
                }
            }
            let label = seen(pose.point(vec3(0.0, LOWEST, FOOT.z)));
            assert!(label.y > -1.01, "{label}");
        }
    }

    #[test]
    fn you_hold_it_low_on_the_right_and_lower_it_out_of_view() {
        let camera = eye();
        let seen = |arms: &Arms, own| {
            let pose = arms.hold_rolodex(&camera, 0.0, VIEW);
            camera.view_projection(VIEW).project_point3(pose.point(own))
        };
        let mut arms = Arms::default();
        let middle = seen(&arms, front().centre);
        assert!(
            middle.x > 0.3 && middle.x < 1.0 && middle.y < -0.2,
            "{middle}"
        );
        arms.lower(true, 1.0);
        let top = seen(
            &arms,
            place(BEHIND, 0.0, TOGETHER).centre + Vec3::Y * CARD.y,
        );
        assert!(top.y < -1.0, "still in view: {top}");
        // Once sunk it is gone too.
        let pose = Arms::default().hold_rolodex(&camera, 1.0, VIEW);
        let sunk = pose.sinking(0.69).unwrap();
        let top = place(BEHIND, 0.0, 1.0);
        let top = sunk.point(top.centre - top.down / 2.0);
        let top = camera.view_projection(VIEW).project_point3(top);
        assert!(top.y < -1.0, "still in view: {top}");
        assert!(pose.sinking(0.7).is_none());
    }

    #[test]
    fn a_card_goes_from_its_place_to_the_window_without_a_jolt() {
        let camera = eye();
        let rolodex = many(5);
        let card = rolodex.cards().nth(2).unwrap();
        let pose = Arms::default().hold_rolodex(&camera, 1.0, VIEW);
        let to = Arms::default().hold(&camera, vec2(3.3, 2.1));
        let mut pull = Pull::new(&card);
        let start = pose.quad(&card.quad(false, 1.0));
        assert!(pull.quad(&pose, &to).centre.distance(start.centre) < 1e-5);
        let mut last = start;
        while pull.advance(1.0 / 60.0) {
            let quad = pull.quad(&pose, &to);
            assert!(quad.centre.distance(last.centre) < 0.02);
            assert!(quad.centre.distance(camera.at) < BODY);
            last = quad;
        }
        assert!(last.centre.distance(to.centre) < 0.001);
        assert!(last.across.distance(to.across) < 0.001);
    }
}
