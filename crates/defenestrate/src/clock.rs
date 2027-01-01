//! What time it is in here. Everything in the world that tells the time asks this:
//! the beeper, the clock on the wall, the alarm clock and the camcorder.
//!
//! What ends up on disk, such as the name of a photo or when a file was thrown
//! away, has the computer's own time instead.

use crate::ticks;
use anyhow::{Context as _, Result};
use defenestrate_world::beeper::TOP_COLUMNS;
use jiff::{
    SignedDuration, ZonedDateTime,
    civil::{DateTime, Time, date},
    tz::TimeZone,
};
use std::time::Instant;

pub struct Clock {
    /// It stands still at this time, so that pictures can be compared.
    still: Option<DateTime>,
    /// The minute that the last picture shows.
    shown: Option<DateTime>,
}

impl Clock {
    /// The computer's.
    pub fn real() -> Clock {
        Clock {
            still: None,
            shown: None,
        }
    }

    /// At this time, or as in every shop.
    pub fn standing(at: Option<DateTime>) -> Clock {
        let usual = date(2026, 12, 31).at(10, 10, 0, 0);
        Clock {
            still: Some(at.unwrap_or(usual)),
            shown: None,
        }
    }

    /// Put it at another time of the day, where it stays.
    pub fn set(&mut self, time: Time) {
        self.still = Some(self.now().date().to_datetime(time));
    }

    /// The local time.
    pub fn now(&self) -> DateTime {
        self.still
            .unwrap_or_else(|| ZonedDateTime::now().datetime())
    }

    /// The time so much later. If the clocks change in between, this knows.
    pub fn moved(&self, by: SignedDuration) -> ZonedDateTime {
        let now = match self.still {
            // Where they never do, so that pictures can be compared.
            Some(still) => still.to_zoned_datetime(TimeZone::UTC).unwrap_or_default(),
            None => ZonedDateTime::now(),
        };
        now.saturating_add(by)
    }

    /// What a clock shows by now that was put at this time then, whatever became of the
    /// computer's.
    pub fn since(&self, at: &ZonedDateTime, then: Instant) -> ZonedDateTime {
        match self.still {
            Some(_) => at.clone(),
            None => at.saturating_add(ticks::since(then)),
        }
    }

    /// The computer's time was moved. One that stands still has to be moved with it.
    pub fn shift(&mut self, by: SignedDuration) {
        if let Some(still) = &mut self.still {
            *still = still.saturating_add(by);
        }
    }

    pub fn written(&self, format: &str) -> String {
        self.now().strftime(format).to_string()
    }

    /// The date and the time, as wide as the display in the beeper's top edge.
    pub fn line(&self) -> String {
        let line = self.written("%a %-d %b %H:%M").to_uppercase();
        format!("{line:>TOP_COLUMNS$}")
    }

    fn minute(&self) -> DateTime {
        let now = self.now();
        now.date().at(now.hour(), now.minute(), 0, 0)
    }

    /// Whether it is another minute than the last picture shows, however that came
    /// about: the computer may have been asleep, or its time put right.
    pub fn turned(&self) -> bool {
        self.shown != Some(self.minute())
    }

    /// There is a new picture.
    pub fn shown(&mut self) {
        self.shown = Some(self.minute());
    }

    /// Whole minutes since midnight.
    pub fn minutes(&self) -> u32 {
        let now = self.now();
        now.hour() as u32 * 60 + now.minute() as u32
    }

    /// Hours since midnight, for hands. They move once a minute.
    pub fn hour(&self) -> f32 {
        let now = self.now();
        f32::from(now.hour()) + f32::from(now.minute()) / 60.0
    }
}

/// A date and a time, such as `2026-12-31 17:20`.
pub fn moment(text: &str) -> Result<DateTime> {
    DateTime::strptime("%Y-%m-%d %H:%M", text)
        .context("expected a date and a time such as 2026-12-31 17:20")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_one_picture_a_minute() {
        let mut clock = Clock::standing(Some(moment("2027-01-02 09:05").unwrap()));
        assert!(clock.turned(), "no picture has shown it yet");
        clock.shown();
        assert!(!clock.turned());
        clock.still = Some(date(2027, 1, 2).at(9, 5, 59, 0));
        assert!(!clock.turned(), "nothing shows the seconds");
        clock.set(jiff::civil::time(9, 6, 0, 0));
        assert!(clock.turned());
        // The same time of another day, after a long sleep.
        clock.shown();
        clock.still = Some(date(2027, 1, 3).at(9, 6, 0, 0));
        assert!(clock.turned());
    }

    #[test]
    fn stands_still_where_you_put_it() {
        let mut clock = Clock::standing(Some(moment("2027-01-02 09:05").unwrap()));
        assert_eq!(clock.line(), " SAT 2 JAN 09:05");
        clock.set(jiff::civil::time(17, 30, 0, 0));
        assert_eq!(clock.line(), " SAT 2 JAN 17:30");
        assert_eq!(clock.hour(), 17.5);
        assert_eq!(Clock::standing(None).line(), "THU 31 DEC 10:10");
        for wrong in [
            "",
            "17:20",
            "2026-12-31",
            "2026-13-01 10:00",
            "2026-12-31 25:00",
        ] {
            assert!(moment(wrong).is_err(), "{wrong}");
        }
    }
}
