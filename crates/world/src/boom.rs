//! The boom mic that dips into view while an app listens to your microphone: where it
//! hangs while you look around, when it comes and goes, and what its tag says.
//!
//! It knows nothing of sound servers. Times are counted from any one moment, as long as
//! it is always the same. Angles are in radians, to the right and up from the middle of
//! the picture.

use crate::{
    camera::{Camera, HALF_WIDTH},
    hands::basis,
    room::Quad,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::{f32::consts::PI, time::Duration};

const DEGREE: f32 = PI / 180.0;

/// Where it rests while you walk.
const REST: Vec2 = vec2(25.0 * DEGREE, 15.0 * DEGREE);
/// How far up the picture it may be at most, if that is a flat one.
const HIGHEST: f32 = 0.62;
/// How far it gives when you look away.
const GIVES: f32 = 2.0 * DEGREE;
/// Look this far past it, and you did not mean to look at it.
const PAST: f32 = 8.0 * DEGREE;
/// How long it waits for you to look at it, in seconds.
const WAITS: f32 = 0.9;
/// How fast it swings back: by then it is less than half as far.
const BACK: f32 = 0.13;
/// You look around slowly below this many radians in a second, and it waits for you
/// again after that many seconds.
const SLOWLY: f32 = 20.0 * DEGREE;
const CALM: f32 = 0.3;
/// How near to its middle you have to look to hit it.
const REACH: Vec2 = vec2(5.5 * DEGREE, 4.0 * DEGREE);

/// Where it hangs in front of you while you walk. Look towards it and it stays where it
/// is, so that you can aim at it. Look away and it comes along.
#[derive(Debug, Clone, Copy)]
pub struct Lag {
    /// From its place at rest.
    off: Vec2,
    /// On its way back, rather than waiting.
    back: bool,
    idle: f32,
    calm: f32,
}

impl Default for Lag {
    fn default() -> Lag {
        Lag {
            off: Vec2::ZERO,
            back: false,
            idle: 0.0,
            calm: CALM,
        }
    }
}

impl Lag {
    /// You turned this far in `dt` seconds.
    pub fn turn(&mut self, by: Vec2, dt: f32) {
        self.calm = if by.length() < SLOWLY * dt {
            self.calm + dt
        } else {
            0.0
        };
        if self.back {
            self.off *= (-dt / BACK).exp();
            if self.off.length() < 0.2 * DEGREE {
                self.off = Vec2::ZERO;
                self.back = self.calm < CALM;
                self.idle = 0.0;
            }
            return;
        }
        self.off = (self.off - by).min(Vec2::splat(GIVES));
        let waits = self.off.length() > 0.05 * DEGREE && !self.aimed();
        self.idle = if waits { self.idle + dt } else { 0.0 };
        let past = (REST + self.off).cmplt(Vec2::splat(-PAST)).any();
        self.back = past || self.idle > WAITS;
    }

    /// Something else turned you, so this was no look at it.
    pub fn rest(&mut self) {
        *self = Lag::default();
    }

    /// Whether you look straight at it. Not while it swings, or a quick turn would do.
    pub fn aimed(&self) -> bool {
        self.aimed_after(Vec2::ZERO)
    }

    /// The same once you have also turned this far.
    pub fn aimed_after(&self, by: Vec2) -> bool {
        !self.back && (REST + self.off - by).abs().cmple(REACH).all()
    }

    /// Whether it moves, or is about to.
    pub fn moving(&self) -> bool {
        self.back || (self.off != Vec2::ZERO && !self.aimed())
    }

    /// In pixels of a picture this large.
    fn at(&self, view: Vec2) -> Vec2 {
        let high = HALF_WIDTH * view.y / view.x;
        let rest = vec2(REST.x, REST.y.min((high * HIGHEST).atan()));
        // Aimed at means aimed at, whatever the shape of the picture.
        let share = (rest.y / REST.y).min(1.0);
        let angles = vec2(rest.x + self.off.x, (REST.y + self.off.y) * share);
        let on = vec2(angles.x.tan(), -angles.y.tan()) / HALF_WIDTH;
        view / 2.0 + on * view.x / 2.0
    }
}

/// How long it takes to come in, or to leave, in seconds.
const COMES: f32 = 0.35;
/// The shortest visit, and how long it stays after the last app has stopped.
const STAYS: Duration = Duration::from_secs(3);
const LINGERS: Duration = Duration::from_secs(2);
/// How long it shows that you muted it while nobody listens.
const PEEKS: Duration = Duration::from_secs(2);
/// How long there are words on how to mute it, and the tag shows where there is hardly
/// room for that.
const NEWS: Duration = Duration::from_secs(4);
/// One bob, as the names change.
const BOBS: f32 = 0.5;

/// Its visits, and who they are about.
#[derive(Debug, Clone, Default)]
pub struct Visit {
    /// Those who listen now.
    names: Vec<String>,
    /// The same, or if there are none those who did last.
    last: Vec<String>,
    /// It stays at least until then, whoever listens.
    until: Duration,
    /// It shows until then that you muted it, though nobody listens.
    peeks: Duration,
    /// That is all it is there for, until it has gone.
    peeking: bool,
    hint: Duration,
    tag: Duration,
    /// How far in it is, from 0 to 1.
    up: f32,
    /// Seconds since it began to bob.
    bob: Option<f32>,
    /// What the last picture showed.
    shown: (bool, bool, bool),
}

impl Visit {
    /// These listen from now on.
    pub fn listen(&mut self, names: Vec<String>, now: Duration) {
        if names == self.names {
            return;
        }
        if names.is_empty() {
            self.until = self.until.max(now + LINGERS);
        } else {
            if self.names.is_empty() {
                self.until = self.until.max(now + STAYS);
                self.hint = now + NEWS;
            } else {
                self.bob = Some(0.0);
            }
            self.tag = now + NEWS;
            self.peeking = false;
            self.last.clone_from(&names);
        }
        self.names = names;
    }

    /// It was muted or not: show that, also if nobody listens.
    pub fn touch(&mut self, now: Duration) {
        self.tag = now + NEWS;
        self.peeks = now + PEEKS;
    }

    /// You do not see it where you are now. It comes in again when you do.
    pub fn hide(&mut self) {
        self.up = 0.0;
        self.peeking = false;
        self.bob = None;
    }

    fn wanted(&self, now: Duration) -> bool {
        !self.names.is_empty() || now < self.until || now < self.peeks
    }

    /// Move on by `dt` seconds.
    pub fn work(&mut self, now: Duration, dt: f32) {
        let by = if self.wanted(now) { dt } else { -dt };
        self.up = (self.up + by / COMES).clamp(0.0, 1.0);
        self.peeking = self.up > 0.0 && self.peeks_only(now);
        self.bob = self.bob.map(|time| time + dt).filter(|time| *time < BOBS);
        self.shown = self.shows(now);
    }

    fn shows(&self, now: Duration) -> (bool, bool, bool) {
        (now < self.tag, now < self.hint, self.about(now).is_empty())
    }

    /// Whether the next picture is another than the last.
    pub fn moving(&self, now: Duration) -> bool {
        let to = if self.wanted(now) { 1.0 } else { 0.0 };
        self.up != to || self.bob.is_some() || (to > 0.0 && self.shown != self.shows(now))
    }

    /// Whether there is any of it to see.
    pub fn there(&self) -> bool {
        self.up > 0.0
    }

    /// Whether it has come all the way.
    pub fn settled(&self) -> bool {
        self.up >= 1.0
    }

    /// Whether the names are news, which show even where there is no room for them.
    pub fn is_news(&self, now: Duration) -> bool {
        now < self.tag
    }

    fn peeks_only(&self, now: Duration) -> bool {
        let muted = now >= self.until && now < self.peeks;
        self.names.is_empty() && (muted || self.peeking)
    }

    /// Who it is there for. Nobody, if you only muted it.
    fn about(&self, now: Duration) -> &[String] {
        if self.peeks_only(now) {
            &[]
        } else {
            &self.last
        }
    }

    pub fn tag(&self, now: Duration) -> String {
        match self.about(now) {
            [] => "Nobody is listening".into(),
            names => together(names),
        }
    }

    /// What to say while you may not know yet what it is.
    pub fn hint(&self, now: Duration) -> Option<String> {
        let told = now >= self.hint || self.names.is_empty();
        (!told).then(|| format!("{} can hear you. M mutes", together(&self.names)))
    }

    /// How far it still is from its place, in parts of the picture's width.
    fn away(&self) -> Vec2 {
        let left = 1.0 - self.up * self.up * (3.0 - 2.0 * self.up);
        let dips = self.bob.map_or(0.0, |time| (time / BOBS * PI).sin());
        vec2(left * 0.26, dips * 0.011 - left * 0.19)
    }
}

/// Two names, and how many more there are.
fn together(names: &[String]) -> String {
    match names {
        [a, b, more @ ..] if !more.is_empty() => format!("{a}, {b} and {} more", more.len()),
        names => names.join(", "),
    }
}

/// How much room there is for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Spot {
    /// You walk, and can aim at it.
    #[default]
    Free,
    /// In the corner, clear of what you do.
    Corner,
    /// Only its tip, over what you do.
    Tip,
}

impl Spot {
    /// Its place from the top right corner and how large it is, in a picture 1600 wide.
    fn corner(self) -> Option<(Vec2, f32)> {
        match self {
            Spot::Free => None,
            Spot::Corner => Some((vec2(-148.0, 66.0), 0.85)),
            Spot::Tip => Some((vec2(-70.0, 36.0), 0.6)),
        }
    }

    /// How much of the corner it takes up there with its tag, for a picture that wide.
    pub const ROOM: Vec2 = vec2(262.0, 215.0);
}

/// A picture this wide has lengths as they are written here.
pub const WIDE: f32 = 1600.0;
/// How long it takes to another spot.
const MOVES: f32 = 0.1;

/// Where it is in the picture, in pixels, and how large.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stand {
    at: Vec2,
    scale: f32,
}

/// Its place, on the way from one spot to another.
#[derive(Debug, Clone, Copy, Default)]
pub struct Shift {
    now: Option<Stand>,
    moving: bool,
}

impl Shift {
    /// Move on by `dt` seconds. It is there at once if you did not see it before.
    pub fn work(&mut self, spot: Spot, lag: &Lag, view: Vec2, seen: bool, dt: f32) {
        let unit = view.x / WIDE;
        let to = match spot.corner() {
            None => Stand {
                at: lag.at(view),
                scale: unit,
            },
            Some((at, scale)) => Stand {
                at: vec2(view.x, 0.0) + at * unit,
                scale: scale * unit,
            },
        };
        let from = self.now.filter(|_| seen);
        self.moving = from.is_some_and(|from| {
            // While you look around, only its lag holds it back.
            let changes = (from.scale - to.scale).abs() > 0.002 * unit;
            changes || (self.moving && from.at.distance(to.at) > 0.5)
        });
        let share = if self.moving {
            1.0 - (-dt / MOVES).exp()
        } else {
            1.0
        };
        self.now = Some(from.map_or(to, |from| Stand {
            at: from.at.lerp(to.at, share),
            scale: from.scale + (to.scale - from.scale) * share,
        }));
    }

    pub fn moving(&self) -> bool {
        self.moving
    }

    pub fn stand(&self, visit: &Visit, view: Vec2) -> Option<Stand> {
        let stand = self.now?;
        Some(Stand {
            at: stand.at + visit.away() * view.x,
            ..stand
        })
    }
}

/// How far away it is at its full size: too near to poke into anything.
const AWAY: f32 = 0.6;

/// The boom mic as you see it. Its own lengths are pixels of a picture 1600 wide, from the
/// middle of its windscreen: to the right, up, and towards you.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sight {
    camera: Camera,
    view: Vec2,
    stand: Stand,
}

impl Sight {
    pub fn new(camera: &Camera, view: Vec2, stand: Stand) -> Sight {
        Sight {
            camera: *camera,
            view,
            stand,
        }
    }

    /// Something at this distance straight ahead, seen at this pixel.
    fn on_screen(&self, pixel: Vec2, away: f32) -> Vec3 {
        let [right, up, ahead] = basis(&self.camera);
        let at = (pixel - self.view / 2.0) / (self.view.x / 2.0) * HALF_WIDTH;
        self.camera.at + (ahead + right * at.x - up * at.y) * away
    }

    /// How far away it is. Smaller is farther, as it is the same mic.
    fn away(&self) -> f32 {
        AWAY * self.view.x / WIDE / self.stand.scale
    }

    /// One of its points.
    pub fn point(&self, p: Vec3) -> Vec3 {
        let [right, up, ahead] = basis(&self.camera);
        let unit = AWAY * HALF_WIDTH * 2.0 / WIDE;
        let middle = self.on_screen(self.stand.at, self.away());
        middle + (right * p.x + up * p.y - ahead * p.z) * unit
    }

    /// The tag, this many pixels large, and where its string ends. It is square to you, its
    /// pixels are those of the picture, and all of it is in there.
    pub fn tag(&self, size: Vec2) -> (Quad, Vec3) {
        let scale = self.stand.scale;
        let air = 10.0 * self.view.x / WIDE;
        let most = self.view.x - size.x / 2.0 - air;
        // Below its right half if there is room for that.
        let middle =
            (self.stand.at.x + 130.0 * scale).min(most.max(self.stand.at.x - size.x / 2.0));
        let top = self.stand.at.y + 62.0 * scale;
        let from = vec2(middle - size.x / 2.0, top).round();
        // In front of the rest.
        let away = self.away() * 0.8;
        let at = |p: Vec2| self.on_screen(from + size * p, away);
        let quad = Quad {
            centre: at(Vec2::splat(0.5)),
            across: at(vec2(1.0, 0.5)) - at(vec2(0.0, 0.5)),
            down: at(vec2(0.5, 1.0)) - at(vec2(0.5, 0.0)),
        };
        (quad, at(vec2(0.5, 0.0)))
    }

    /// The pixels to one of its own lengths.
    pub fn scale(&self) -> f32 {
        self.stand.scale
    }
}

/// The way its nose points, and the pole goes.
pub const NOSE: Vec3 = vec3(-0.9, -0.33, 0.28);
pub const POLE: Vec3 = vec3(0.87, 0.46, 0.16);

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;
    const VIEW: Vec2 = vec2(1600.0, 900.0);

    fn secs(time: f32) -> Duration {
        Duration::from_secs_f32(time)
    }

    /// Turn this many degrees in so many seconds.
    fn look(lag: &mut Lag, x: f32, y: f32, time: f32) {
        let steps = (time / DT).round().max(1.0);
        for _ in 0..steps as u32 {
            lag.turn(vec2(x, y) * DEGREE / steps, DT);
        }
    }

    fn names(all: &[&str]) -> Vec<String> {
        all.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn it_waits_while_you_look_at_it() {
        let mut lag = Lag::default();
        assert!(!lag.aimed() && !lag.moving());
        look(&mut lag, 25.0, 15.0, 0.1);
        assert!(lag.aimed());
        assert!(lag.at(VIEW).distance(VIEW / 2.0) < 1.0);
        // For as long as you like.
        look(&mut lag, 0.0, 0.0, 10.0);
        assert!(lag.aimed() && !lag.moving());
        // Beside it, only for a moment.
        look(&mut lag, -10.0, 0.0, 0.1);
        assert!(!lag.aimed() && lag.moving());
        look(&mut lag, 0.0, 0.0, 3.0);
        assert!(!lag.moving());
        assert_eq!(lag.at(VIEW), Lag::default().at(VIEW));
    }

    #[test]
    fn it_never_leaves_the_picture() {
        for view in [
            VIEW,
            vec2(1280.0, 800.0),
            vec2(3440.0, 1440.0),
            vec2(800.0, 900.0),
        ] {
            for turn in 0..16 {
                for time in [0.05, 0.4, 3.0] {
                    let mut lag = Lag::default();
                    let way = Vec2::from_angle(turn as f32 * PI / 8.0) * 170.0;
                    let steps = (time / DT) as u32;
                    for _ in 0..steps {
                        lag.turn(way * DEGREE / steps as f32, DT);
                        // Nobody turns this far in one picture and sees it.
                        if way.length() / (steps as f32) < 8.0 {
                            let at = lag.at(view);
                            assert!(at.cmpgt(Vec2::ZERO).all(), "{at} {way}");
                            assert!(at.cmplt(view).all(), "{at} {way}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_turn_past_it_is_no_look_at_it() {
        let mut lag = Lag::default();
        // In the middle of it you would hit it otherwise.
        look(&mut lag, 40.0, 15.0, 0.15);
        assert!(lag.moving() && !lag.aimed());
        look(&mut lag, 50.0, 0.0, 0.5);
        assert!(!lag.aimed());
        look(&mut lag, 0.0, 0.0, 1.0);
        assert_eq!(lag.at(VIEW), Lag::default().at(VIEW));
        look(&mut lag, 25.0, 15.0, 0.1);
        assert!(lag.aimed(), "it waits again");
    }

    #[test]
    fn looking_away_takes_it_along() {
        let mut lag = Lag::default();
        look(&mut lag, -60.0, -30.0, 0.5);
        let gone = lag.at(VIEW) - Lag::default().at(VIEW);
        assert!(gone.length() < 60.0, "{gone}");
        assert!(gone.x > 0.0 && gone.y < 0.0, "{gone}");
    }

    #[test]
    fn what_hits_it_is_where_it_looks() {
        // A flat picture has it lower, and it still is in the middle once you aim at it.
        let view = vec2(3440.0, 900.0);
        let mut lag = Lag::default();
        assert!(lag.at(view).y > 0.1 * view.y);
        look(&mut lag, 25.0, 15.0, 0.1);
        assert!(lag.at(view).distance(view / 2.0) < 1.0);
    }

    #[test]
    fn short_recordings_are_one_visit() {
        let mut visit = Visit::default();
        let mut now = 10.0;
        let mut seen = Vec::new();
        for step in 0..900 {
            // A fifth of a second in every one, five times.
            let on = step < 300 && step % 60 < 12;
            visit.listen(names(if on { &["Recorder"] } else { &[] }), secs(now));
            visit.work(secs(now), DT);
            seen.push(visit.settled());
            assert_eq!(visit.tag(secs(now)), "Recorder");
            now += DT;
        }
        assert!(seen[30..380].iter().all(|settled| *settled));
        assert!(!visit.there() && !visit.moving(secs(now)));
    }

    #[test]
    fn however_short_it_is_seen_for_three_seconds() {
        let mut visit = Visit::default();
        visit.listen(names(&["Recorder"]), secs(5.0));
        visit.listen(Vec::new(), secs(5.01));
        assert!(visit.moving(secs(5.01)));
        visit.work(secs(5.02), 1.0);
        assert!(visit.settled() && !visit.moving(secs(7.9)));
        assert!(visit.moving(secs(8.01)));
    }

    #[test]
    fn says_who_it_is() {
        let now = secs(1.0);
        let mut visit = Visit::default();
        visit.listen(names(&["Firefox"]), now);
        assert_eq!(visit.tag(now), "Firefox");
        assert_eq!(visit.hint(now).unwrap(), "Firefox can hear you. M mutes");
        visit.work(now, 1.0);
        assert!(visit.bob.is_none());
        visit.listen(names(&["Firefox", "OBS"]), now);
        assert!(visit.bob.is_some(), "somebody joined");
        assert_eq!(visit.tag(now), "Firefox, OBS");
        visit.listen(names(&["Firefox", "OBS", "A", "B"]), now);
        assert_eq!(visit.tag(now), "Firefox, OBS and 2 more");
        assert_eq!(visit.hint(secs(5.1)), None);
    }

    #[test]
    fn peeks_in_if_you_mute_it_for_nobody() {
        let mut visit = Visit::default();
        visit.touch(secs(1.0));
        assert_eq!(visit.tag(secs(1.0)), "Nobody is listening");
        assert!(visit.moving(secs(1.0)));
        visit.work(secs(1.1), 1.0);
        assert!(visit.settled());
        assert!(visit.moving(secs(3.1)), "two seconds are enough");
        // That of the last visit is no news.
        visit.listen(names(&["Firefox"]), secs(10.0));
        visit.listen(Vec::new(), secs(20.0));
        assert_eq!(visit.tag(secs(21.0)), "Firefox");
        visit.work(secs(25.0), 1.0);
        visit.touch(secs(30.0));
        assert_eq!(visit.tag(secs(30.0)), "Nobody is listening");
        visit.work(secs(30.0), 1.0);
        // Also on its way out.
        visit.work(secs(32.1), 0.1);
        assert!(visit.there());
        assert_eq!(visit.tag(secs(32.1)), "Nobody is listening");
        visit.listen(names(&["OBS"]), secs(32.2));
        assert_eq!(visit.tag(secs(32.2)), "OBS");
    }

    #[test]
    fn the_tag_is_pixel_for_pixel_and_all_there() {
        for view in [VIEW, vec2(1281.0, 801.0), vec2(3840.0, 2160.0)] {
            let camera = Camera {
                at: vec3(1.0, 1.65, -2.0),
                yaw: 4.0,
                pitch: 0.7,
            };
            for spot in [Spot::Free, Spot::Corner, Spot::Tip] {
                let (mut shift, visit) = (
                    Shift::default(),
                    Visit {
                        up: 1.0,
                        ..Visit::default()
                    },
                );
                shift.work(spot, &Lag::default(), view, false, DT);
                let sight = Sight::new(&camera, view, shift.stand(&visit, view).unwrap());
                let size = (vec2(300.0, 76.0) * sight.scale()).round();
                let (quad, _) = sight.tag(size);
                let seen = camera.view_projection(view);
                let pixel = |at: Vec3| {
                    let ndc = seen.project_point3(at);
                    vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0 * view
                };
                let from = pixel(quad.centre - (quad.across + quad.down) / 2.0);
                let to = pixel(quad.centre + (quad.across + quad.down) / 2.0);
                assert!(
                    (to - from - size).length() < 0.02,
                    "{from} {to}, want {size}"
                );
                assert!((from - from.round()).length() < 0.02, "{from}");
                assert!(
                    from.cmpgt(Vec2::ZERO).all() && to.cmplt(view).all(),
                    "{spot:?}"
                );
                // And the mic is where it should be.
                let middle = pixel(sight.point(Vec3::ZERO));
                assert!(middle.distance(sight.stand.at) < 0.1);
            }
        }
    }
}
