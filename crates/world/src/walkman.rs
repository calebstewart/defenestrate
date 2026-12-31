//! The Walkman on your belt, which is how loud the computer is: what its keys and
//! its wheel do to that, what its lights say, and how long it peeks up.
//!
//! It knows nothing of sound servers. Times are counted from any one moment, as
//! long as it is always the same. Lengths are in dots, as in `belt.rs`.

use crate::{
    beeper,
    belt::{HIDDEN, Thing},
};
use glam::{Vec2, vec2};
use std::time::Duration;

/// How much a step changes, in percent.
const STEP: u32 = 5;
/// As loud as it gets from here. Other programs may go further.
const FULL: u32 = 100;
/// How long it stays up after you last touched it.
const STAYS: Duration = Duration::from_secs(2);

/// What you can do to the volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Louder,
    Quieter,
    Mute,
}

/// How loud it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    pub percent: u32,
    pub muted: bool,
}

/// One of its lights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    Off,
    Half,
    On,
    /// Louder than it should be.
    Over,
}

pub const LIGHTS: usize = 10;

impl Level {
    /// What it is after this.
    pub fn after(self, press: Press) -> Level {
        // Some sound cards only come close to what they are told. From there it
        // must not go to the same place again.
        let nearest = (self.percent + STEP / 2) / STEP * STEP;
        let from = if nearest.abs_diff(self.percent) <= 1 {
            nearest
        } else {
            self.percent
        };
        match press {
            Press::Louder => Level {
                percent: ((from / STEP + 1) * STEP).min(FULL).max(self.percent),
                muted: false,
            },
            Press::Quieter => Level {
                percent: from.saturating_sub(1) / STEP * STEP,
                ..self
            },
            Press::Mute => Level {
                muted: !self.muted,
                ..self
            },
        }
    }

    /// What it shows, muted or not. Anything at all is at least half a light.
    pub fn lights(self) -> [Light; LIGHTS] {
        let halves = (self.percent.min(FULL)).div_ceil(STEP);
        std::array::from_fn(|i| match halves.saturating_sub(i as u32 * 2) {
            _ if self.percent > FULL && i + 1 == LIGHTS => Light::Over,
            0 => Light::Off,
            1 => Light::Half,
            _ => Light::On,
        })
    }
}

/// When it peeks up from your belt.
#[derive(Debug, Clone, Copy, Default)]
pub struct Peek {
    until: Option<Duration>,
}

impl Peek {
    pub fn touch(&mut self, now: Duration) {
        self.until = Some(now + STAYS);
    }

    pub fn end(&mut self) {
        self.until = None;
    }

    /// How far up it belongs.
    pub fn level(&self, now: Duration) -> f32 {
        match self.until {
            Some(until) if now < until => PEEKS,
            _ => HIDDEN,
        }
    }
}

/// How large it is.
pub const SIZE: Vec2 = vec2(88.0, 124.0);
/// Beside the beeper.
pub const THING: Thing = Thing {
    size: SIZE,
    along: beeper::SIZE.x + 7.0,
};
/// The strip at its top, with all that matters, and as much as you see of it.
pub const STRIP: f32 = 30.0;
const PEEKS: f32 = STRIP;

/// Where the lights are, and how far it is from one to the next.
pub const LAMPS: Vec2 = vec2(7.3, 12.5);
pub const LAMP: Vec2 = vec2(3.3, 8.0);
pub const NEXT: f32 = 4.5;
/// The orange button.
pub const MUTE: (Vec2, Vec2) = (vec2(57.5, 8.5), vec2(12.0, 14.0));
/// The thumbwheel, which sticks out on the right.
pub const WHEEL: (Vec2, Vec2) = (vec2(73.0, 5.0), vec2(19.0, 22.0));
/// The label on the tape.
pub const LABEL: (Vec2, Vec2) = (vec2(18.0, 47.0), vec2(52.0, 13.0));

/// What a click there does, if anything.
pub fn press_at(at: Vec2) -> Option<Press> {
    let within = |(from, size): (Vec2, Vec2)| {
        let at = at - from;
        at.cmpge(Vec2::ZERO).all() && at.cmple(size).all()
    };
    if within(MUTE) {
        return Some(Press::Mute);
    }
    let middle = WHEEL.0.y + WHEEL.1.y / 2.0;
    within(WHEEL).then_some(if at.y < middle {
        Press::Louder
    } else {
        Press::Quieter
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(percent: u32) -> Level {
        Level {
            percent,
            muted: false,
        }
    }

    #[test]
    fn goes_up_and_down_in_steps() {
        for (from, louder, quieter) in [
            (0, 5, 0),
            (3, 5, 0),
            (45, 50, 40),
            (47, 50, 45),
            (98, 100, 95),
            (100, 100, 95),
        ] {
            assert_eq!(at(from).after(Press::Louder), at(louder), "{from}");
            assert_eq!(at(from).after(Press::Quieter), at(quieter), "{from}");
        }
    }

    #[test]
    fn twenty_steps_are_all_there_is() {
        let mut level = at(0);
        for _ in 0..20 {
            assert!(level.percent < 100);
            level = level.after(Press::Louder);
        }
        assert_eq!(level, at(100));
    }

    #[test]
    fn a_card_that_only_comes_close_does_not_hold_it_up() {
        for wrong in [-1, 1] {
            for step in 1..20_i32 {
                let is = at((step * 5 + wrong) as u32);
                let (up, down) = (is.after(Press::Louder), is.after(Press::Quieter));
                assert_eq!(up.percent as i32, step * 5 + 5);
                assert_eq!(down.percent as i32, step * 5 - 5);
            }
        }
    }

    #[test]
    fn louder_never_makes_it_quieter() {
        for percent in 0..200 {
            assert!(at(percent).after(Press::Louder).percent >= percent);
            assert!(at(percent).after(Press::Quieter).percent <= percent);
        }
        assert_eq!(at(130).after(Press::Louder), at(130));
        assert_eq!(at(130).after(Press::Quieter), at(125));
    }

    #[test]
    fn louder_is_heard_again_and_quieter_stays_silent() {
        let muted = at(45).after(Press::Mute);
        assert!(muted.muted && muted.percent == 45);
        assert_eq!(muted.after(Press::Mute), at(45));
        assert_eq!(muted.after(Press::Louder), at(50));
        let quieter = muted.after(Press::Quieter);
        assert!(quieter.muted && quieter.percent == 40);
    }

    #[test]
    fn a_light_is_ten_percent() {
        use Light::*;
        let count = |percent, light| {
            let lights = at(percent).lights();
            lights.into_iter().filter(|l| *l == light).count()
        };
        assert_eq!((count(0, On), count(0, Half)), (0, 0));
        assert_eq!((count(1, On), count(1, Half)), (0, 1));
        assert_eq!((count(45, On), count(45, Half)), (4, 1));
        assert_eq!((count(50, On), count(50, Half)), (5, 0));
        assert_eq!((count(100, On), count(100, Over)), (10, 0));
        assert_eq!((count(130, On), count(130, Over)), (9, 1));
        assert_eq!(at(45).lights()[4], Half);
    }

    #[test]
    fn peeks_until_you_leave_it_alone() {
        let ms = Duration::from_millis;
        let mut peek = Peek::default();
        assert_eq!(peek.level(ms(0)), HIDDEN);
        peek.touch(ms(1000));
        peek.touch(ms(2500));
        assert_eq!(peek.level(ms(4400)), STRIP);
        assert_eq!(peek.level(ms(4500)), HIDDEN);
        peek.touch(ms(5000));
        peek.end();
        assert_eq!(peek.level(ms(5000)), HIDDEN);
    }

    #[test]
    fn finds_what_you_click() {
        assert_eq!(press_at(MUTE.0 + MUTE.1 / 2.0), Some(Press::Mute));
        let wheel = |y| press_at(WHEEL.0 + vec2(18.0, y));
        assert_eq!(wheel(3.0), Some(Press::Louder));
        assert_eq!(wheel(19.0), Some(Press::Quieter));
        assert_eq!(press_at(LAMPS), None);
        assert_eq!(press_at(LABEL.0), None);
        // All of it shows as it peeks up.
        assert!(WHEEL.0.y + WHEEL.1.y < STRIP && MUTE.0.y + MUTE.1.y < STRIP);
    }
}
