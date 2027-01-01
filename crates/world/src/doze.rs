//! Nodding off, and the alarm clock that wakes you: how far your eyes are open,
//! and how the clock is wound.
//!
//! How open they are goes from 0 to 1, and all times are in seconds.

use crate::porch::share;

/// From the first time your head drops until you are asleep.
pub const NODDING: f32 = 12.0;
/// When you are told how to stay awake.
pub const WARNED: f32 = 4.6;
/// For your eyes to fly open.
pub const JARRED: f32 = 0.25;
/// For them to close when you want to sleep.
pub const CLOSING: f32 = 0.75;

/// How long the alarm rings.
pub const RINGING: f32 = 0.7;
/// From then until you are up, with your eyes shut again for a moment.
pub const RISING: f32 = 0.8;
/// When the springs of the bed creak.
pub const UP: f32 = 0.3;

/// For the clock to find that this does not wake you, and when the hammer hits.
pub const CLUNKING: f32 = 1.3;
pub const CLUNK: f32 = 0.16;
/// When the hammer is back as far as it goes, before that.
pub const COCKED: f32 = CLUNK * 0.7;
/// For the clock to come out of the dark.
pub const GLOWING: f32 = 0.3;
/// For half a turn of its key.
const TURN: f32 = 0.12;
/// For its hammer to be cocked, or let down.
const COCKING: f32 = 0.08;

/// How open your eyes are, and when. They sink three times, and jerk up twice.
const DIPS: [(f32, f32); 11] = [
    (0.0, 1.0),
    (2.2, 0.52),
    (2.7, 0.5),
    (3.2, 0.96),
    (4.6, 0.92),
    (7.0, 0.27),
    (7.6, 0.25),
    (8.1, 0.84),
    (9.0, 0.74),
    (11.2, 0.08),
    (NODDING, 0.0),
];

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How open your eyes are this long after you began to nod off.
pub fn nodding(time: f32) -> f32 {
    let mut ways = DIPS.windows(2);
    let way = ways.find(|way| time < way[1].0);
    way.map_or(0.0, |way| {
        let ((from, was), (to, is)) = (way[0], way[1]);
        was + (is - was) * ease((time - from) / (to - from))
    })
}

/// How open they are this long after something woke you, from as far as they
/// were.
pub fn jarred(from: f32, time: f32) -> f32 {
    from + (1.0 - from) * ease(time / JARRED)
}

pub fn closing(time: f32) -> f32 {
    1.0 - ease(time / CLOSING)
}

/// How open they are once the alarm has rung, and how far you are up.
pub fn rising(time: f32) -> (f32, f32) {
    let open = ease(time / 0.35).min(1.0 - ease(share(time, RISING - 0.15, 0.15)));
    (open, share(time, UP, RISING - UP))
}

/// The key at the clock's side, and its hammer.
///
/// Half a turn looks like none, so that a picture of it does not say how much
/// was typed. Nor does how long it goes on: what comes too fast is one turn.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Winding {
    /// Half turns still to go.
    left: f32,
    /// How far the hammer is back, from 0 to 1, and where it is going.
    pub cocked: f32,
    cock: bool,
}

impl Winding {
    /// Half a turn, or half a turn back.
    pub fn wind(&mut self, back: bool) {
        let by = if back { -1.0 } else { 1.0 };
        if (self.left + by).abs() <= 2.0 {
            self.left += by;
        }
    }

    /// Whether there is anything to ring for.
    pub fn cock(&mut self, on: bool) {
        self.cock = on;
    }

    /// How far the key is from where it looks as it does at rest: half turns.
    pub fn turned(&self) -> f32 {
        self.left
    }

    pub fn moving(&self) -> bool {
        self.left != 0.0 || self.cocked != f32::from(self.cock)
    }

    pub fn advance(&mut self, dt: f32) {
        let by = dt / TURN;
        self.left -= self.left.clamp(-by, by);
        let by = dt / COCKING;
        self.cocked += (f32::from(self.cock) - self.cocked).clamp(-by, by);
    }
}

/// How far the hammer is to the left (-1) or right (1) when it only clunks:
/// back, against the bell, and to rest.
pub fn clunking(time: f32) -> f32 {
    let back = share(time, 0.0, COCKED);
    let hit = share(time, COCKED, CLUNK - COCKED);
    let rest = share(time, CLUNK, 0.2);
    -back + 2.0 * hit - rest
}

/// The same while it rings.
pub fn ringing(time: f32) -> f32 {
    (time * 95.0).sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(to: f32) -> impl Iterator<Item = f32> {
        (0..=(to * 100.0) as i32).map(|i| i as f32 / 100.0)
    }

    /// No faster than this much in a hundredth of a second.
    fn smooth(what: &str, to: f32, most: f32, at: impl Fn(f32) -> f32) {
        for time in times(to) {
            let by = (at(time + 0.01) - at(time)).abs();
            assert!(by <= most, "{what} jumps by {by} at {time} s");
        }
    }

    #[test]
    fn your_eyes_never_jump() {
        smooth("nodding", NODDING, 0.03, nodding);
        smooth("jarred", JARRED, 0.07, |time| jarred(0.0, time));
        smooth("closing", CLOSING, 0.03, closing);
        smooth("rising", RISING, 0.11, |time| rising(time).0);
        smooth("getting up", RISING, 0.03, |time| rising(time).1);
    }

    #[test]
    fn each_dip_is_lower_and_the_last_is_sleep() {
        let dip = |from: f32, to: f32| {
            let within = times(to).filter(|time| *time >= from);
            within.map(nodding).fold(1.0, f32::min)
        };
        let (one, two, three) = (dip(0.0, 4.0), dip(4.0, 9.0), dip(9.0, 13.0));
        assert!(one > two && two > three, "{one} {two} {three}");
        assert!((0.4..0.6).contains(&one));
        assert_eq!(three, 0.0);
        assert_eq!((nodding(0.0), nodding(NODDING)), (1.0, 0.0));
        // Never shut before you are asleep, when it is not locked yet.
        assert!(times(NODDING - 0.05).all(|time| nodding(time) > 0.0));
        assert!(nodding(WARNED) > 0.9, "you can still read");
    }

    #[test]
    fn they_end_up_open_or_shut() {
        assert_eq!((jarred(0.3, 0.0), jarred(0.3, JARRED)), (0.3, 1.0));
        assert_eq!((closing(0.0), closing(CLOSING)), (1.0, 0.0));
        assert_eq!((rising(0.0), rising(RISING)), ((0.0, 0.0), (0.0, 1.0)));
        assert!(times(RISING).any(|time| rising(time).0 > 0.95));
    }

    #[test]
    fn the_key_looks_the_same_however_much_it_was_wound() {
        let wound = |count: usize, apart: f32| {
            let mut key = Winding::default();
            for _ in 0..count {
                key.wind(false);
                key.cock(true);
                key.advance(apart);
            }
            let mut time = 0.0;
            while key.moving() {
                key.advance(0.01);
                time += 0.01;
            }
            (key, time)
        };
        assert_eq!(wound(1, 0.5).0, wound(30, 0.01).0);
        assert_eq!(wound(1, 0.5).0.turned(), 0.0);
        // Typed at once, it stops as soon whatever the length.
        let (few, many) = (wound(4, 0.01).1, wound(30, 0.01).1);
        assert!(few <= 0.25 && many <= 0.25, "{few} s and {many} s");
    }

    #[test]
    fn the_hammer_comes_to_rest() {
        assert_eq!(clunking(0.0), 0.0);
        assert!((clunking(CLUNK) - 1.0).abs() < 1e-5);
        assert!(clunking(CLUNKING).abs() < 1e-5);
        let mut key = Winding::default();
        key.cock(true);
        key.advance(1.0);
        assert_eq!(key.cocked, 1.0);
        key.cock(false);
        key.advance(1.0);
        assert_eq!(key, Winding::default());
    }
}
