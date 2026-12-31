//! How full the computer's battery is, how the things that show it do so, and when
//! it is worth a warning.
//!
//! Times are counted from any one moment, as long as it is always the same.

use std::time::Duration;

/// How full it is when each warning comes, in percent.
const LOW: u8 = 15;
const EMPTY: u8 = 5;
/// With this much it is another battery, or was charged while nobody looked.
const PLENTY: u8 = 25;
/// Plugged in for this long, it may warn again. A loose cable is not.
const CHARGED: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Charge {
    /// Up to 100.
    pub percent: u8,
    /// It does not run down.
    pub plugged: bool,
}

impl Charge {
    /// Bars in the camcorder's battery, out of three. There are none once the beeper
    /// has warned you.
    pub fn bars(self) -> u8 {
        match self.percent {
            67.. => 3,
            34.. => 2,
            p if p > LOW => 1,
            _ => 0,
        }
    }

    /// How much of the beeper's battery is dark, out of four.
    pub fn filling(self) -> u8 {
        (self.percent.min(100) + 12) / 25
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Warning {
    Low,
    Empty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Advice {
    /// Whatever it said last stands.
    Nothing,
    /// This, and no longer what it said before.
    Warn(Warning),
    /// There is nothing to warn of any more.
    TakeBack,
}

/// Each warning comes once until you charge it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Warnings {
    /// The worst so far.
    given: Option<Warning>,
    plugged: Option<Duration>,
}

impl Warnings {
    /// It is this full now, or there is none.
    pub fn hear(&mut self, charge: Option<Charge>, now: Duration) -> Advice {
        let Some(charge) = charge else {
            return Advice::TakeBack;
        };
        if charge.percent >= PLENTY {
            self.given = None;
        }
        if charge.plugged {
            self.plugged.get_or_insert(now);
            return Advice::TakeBack;
        }
        if let Some(since) = self.plugged.take()
            && now.saturating_sub(since) >= CHARGED
        {
            self.given = None;
        }
        let warning = if charge.percent <= EMPTY {
            Warning::Empty
        } else if charge.percent <= LOW {
            Warning::Low
        } else {
            return Advice::Nothing;
        };
        if self.given >= Some(warning) {
            return Advice::Nothing;
        }
        self.given = Some(warning);
        Advice::Warn(warning)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Advice::{Nothing, TakeBack, Warn};

    fn at(percent: u8) -> Option<Charge> {
        Some(Charge {
            percent,
            plugged: false,
        })
    }

    fn plugged(percent: u8) -> Option<Charge> {
        at(percent).map(|charge| Charge {
            plugged: true,
            ..charge
        })
    }

    /// What it advises at each of these seconds.
    fn heard<const N: usize>(news: [(u64, Option<Charge>); N]) -> [Advice; N] {
        let mut warnings = Warnings::default();
        news.map(|(at, charge)| warnings.hear(charge, Duration::from_secs(at)))
    }

    #[test]
    fn shows_as_much_as_there_is() {
        let bars = [100, 67, 66, 34, 33, 16, 15, 0].map(|p| at(p).unwrap().bars());
        assert_eq!(bars, [3, 3, 2, 2, 1, 1, 0, 0]);
        let dark = [100, 72, 50, 30, 13, 12, 5, 0].map(|p| at(p).unwrap().filling());
        assert_eq!(dark, [4, 3, 2, 1, 1, 0, 0, 0]);
    }

    #[test]
    fn warns_once_at_each_level() {
        let news = [16, 15, 16, 15, 14, 6, 5, 6, 5, 1].map(|p| (0, at(p)));
        let mut wanted = [Nothing; 10];
        wanted[1] = Warn(Warning::Low);
        wanted[6] = Warn(Warning::Empty);
        assert_eq!(heard(news), wanted);
    }

    #[test]
    fn says_only_the_worst() {
        // It starts nearly empty, or slept meanwhile.
        assert_eq!(heard([(0, at(4))]), [Warn(Warning::Empty)]);
        let slept = heard([(0, at(20)), (9, at(4)), (9, at(8))]);
        assert_eq!(slept, [Nothing, Warn(Warning::Empty), Nothing]);
    }

    #[test]
    fn a_minute_on_the_charger_makes_it_warn_again() {
        let low = Warn(Warning::Low);
        let loose = heard([(0, at(15)), (10, plugged(15)), (69, at(15))]);
        assert_eq!(loose, [low, TakeBack, Nothing]);
        let news = [
            (0, at(12)),
            (10, plugged(12)),
            (40, plugged(13)),
            (70, at(13)),
        ];
        assert_eq!(heard(news), [low, TakeBack, TakeBack, low]);
    }

    #[test]
    fn another_battery_starts_over() {
        let low = Warn(Warning::Low);
        let news = heard([(0, at(9)), (5, None), (9, at(9)), (20, at(90)), (99, at(9))]);
        assert_eq!(news, [low, TakeBack, Nothing, Nothing, low]);
    }
}
