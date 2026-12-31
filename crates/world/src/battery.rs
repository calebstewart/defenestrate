//! How full the computer's battery is, how the things that show it do so, and when
//! it is worth a warning.
//!
//! Times are counted from any one moment, as long as it is always the same.

use std::time::Duration;

/// How full it is when each warning comes, in percent.
const LOW: u8 = 15;
const EMPTY: u8 = 5;
/// This much more than it had, and it was charged while nobody looked, or is another
/// battery.
const MORE: u8 = 5;
/// Plugged in for this long, it may beep again. A loose cable is not.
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
    /// This, and no longer what it said before. `again` if you have heard it already.
    Warn { warning: Warning, again: bool },
    /// There is nothing to warn of any more.
    TakeBack,
}

/// Each warning beeps once until you charge it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Warnings {
    /// The worst so far, and the least there was since.
    given: Option<(Warning, u8)>,
    /// That was taken back.
    taken: bool,
    plugged: Option<Duration>,
}

impl Warnings {
    /// It is this full now, or there is none.
    pub fn hear(&mut self, charge: Option<Charge>, now: Duration) -> Advice {
        // Some say nothing for a while. What was true before that probably still is.
        let Some(Charge { percent, plugged }) = charge else {
            return Advice::Nothing;
        };
        if plugged {
            self.plugged.get_or_insert(now);
            return self.take_back();
        }
        let charged = |since| now.saturating_sub(since) >= CHARGED;
        let rested = self.plugged.take().is_some_and(charged);
        let had = self.given;
        if rested || had.is_some_and(|(_, least)| percent >= least.saturating_add(MORE)) {
            self.given = None;
        }
        let warning = if percent <= EMPTY {
            Warning::Empty
        } else if percent <= LOW {
            Warning::Low
        } else if had.is_some() && self.given.is_none() {
            return self.take_back();
        } else {
            return Advice::Nothing;
        };
        match &mut self.given {
            Some((given, least)) if *given >= warning => {
                *least = percent.min(*least);
                let warning = *given;
                if std::mem::take(&mut self.taken) {
                    Advice::Warn {
                        warning,
                        again: true,
                    }
                } else {
                    Advice::Nothing
                }
            }
            given => {
                *given = Some((warning, percent));
                self.taken = false;
                Advice::Warn {
                    warning,
                    again: false,
                }
            }
        }
    }

    fn take_back(&mut self) -> Advice {
        self.taken = true;
        Advice::TakeBack
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Advice::{Nothing, TakeBack};

    const LOW: Advice = Advice::Warn {
        warning: Warning::Low,
        again: false,
    };
    const EMPTY: Advice = Advice::Warn {
        warning: Warning::Empty,
        again: false,
    };

    fn again(warning: Warning) -> Advice {
        Advice::Warn {
            warning,
            again: true,
        }
    }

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
        wanted[1] = LOW;
        wanted[6] = EMPTY;
        assert_eq!(heard(news), wanted);
    }

    #[test]
    fn says_only_the_worst() {
        // It starts nearly empty, or slept meanwhile.
        assert_eq!(heard([(0, at(4))]), [EMPTY]);
        let slept = heard([(0, at(20)), (9, at(4)), (9, at(8))]);
        assert_eq!(slept, [Nothing, EMPTY, Nothing]);
    }

    #[test]
    fn a_loose_cable_does_not_nag_but_the_warning_stands() {
        let news = [(0, at(4)), (10, plugged(4)), (20, at(4)), (30, at(3))];
        assert_eq!(
            heard(news),
            [EMPTY, TakeBack, again(Warning::Empty), Nothing]
        );
    }

    #[test]
    fn a_minute_on_the_charger_makes_it_warn_again() {
        let news = [
            (0, at(12)),
            (10, plugged(12)),
            (40, plugged(13)),
            (70, at(13)),
        ];
        assert_eq!(heard(news), [LOW, TakeBack, TakeBack, LOW]);
    }

    #[test]
    fn a_battery_that_says_nothing_is_no_better() {
        assert_eq!(
            heard([(0, at(4)), (5, None), (9, at(4))]),
            [EMPTY, Nothing, Nothing]
        );
    }

    #[test]
    fn notices_that_it_was_charged_in_its_sleep() {
        // Time stood still, or it was unplugged before it woke up.
        let news = [
            (0, at(5)),
            (1, plugged(5)),
            (2, at(22)),
            (3, at(15)),
            (4, at(5)),
        ];
        assert_eq!(heard(news), [EMPTY, TakeBack, TakeBack, LOW, EMPTY]);
        assert_eq!(heard([(0, at(5)), (1, at(100))]), [EMPTY, TakeBack]);
        assert_eq!(heard([(0, at(3)), (1, at(9))]), [EMPTY, LOW]);
    }
}
