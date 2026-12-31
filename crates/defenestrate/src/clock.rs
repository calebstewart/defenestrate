//! What time it is in here. Everything in the world that tells the time asks this:
//! the beeper, the clock on the wall, the alarm clock and the camcorder.
//!
//! What ends up on disk, such as the name of a photo or when a file was thrown
//! away, has the computer's own time instead.

use crate::app::App;
use anyhow::{Context as _, Result, anyhow};
use defenestrate_world::beeper::TOP_COLUMNS;
use jiff::{
    ZonedDateTime,
    civil::{DateTime, Time, date},
};
use smithay::reexports::calloop::{
    LoopHandle,
    timer::{TimeoutAction, Timer},
};
use std::time::Duration;

const MINUTE: Duration = Duration::from_secs(60);

pub struct Clock {
    /// It stands still at this time, so that pictures can be compared.
    still: Option<DateTime>,
}

impl Clock {
    /// The computer's.
    pub fn real() -> Clock {
        Clock { still: None }
    }

    /// At this time, or as in every shop.
    pub fn standing(at: Option<DateTime>) -> Clock {
        let usual = date(2026, 12, 31).at(10, 10, 0, 0);
        Clock {
            still: Some(at.unwrap_or(usual)),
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

    pub fn written(&self, format: &str) -> String {
        self.now().strftime(format).to_string()
    }

    /// The date and the time, as wide as the display in the beeper's top edge.
    pub fn line(&self) -> String {
        let line = self.written("%a %-d %b %H:%M").to_uppercase();
        format!("{line:>TOP_COLUMNS$}")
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

fn to_next_minute(now: DateTime) -> Duration {
    let gone = Duration::new(now.second() as u64, now.subsec_nanosecond() as u32);
    MINUTE.saturating_sub(gone)
}

/// Have a new picture as each minute begins. Nothing else may be moving, and
/// then there is none.
pub fn tick(events: &LoopHandle<'static, App>) -> Result<()> {
    // Just after it, as a timer may be a little early.
    let next = || to_next_minute(ZonedDateTime::now().datetime()) + Duration::from_millis(1);
    let timer = Timer::from_duration(next());
    events
        .insert_source(timer, move |_, _, app| {
            // The porch has no clock.
            if !app.outside() || app.alarm_clock_shows() {
                app.stale = true;
            }
            TimeoutAction::ToDuration(next())
        })
        .map_err(|e| anyhow!("event loop: {}", e.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_the_next_minute() {
        let after = |second, nano| to_next_minute(date(2026, 12, 31).at(23, 59, second, nano));
        assert_eq!(after(0, 0), MINUTE);
        assert_eq!(after(20, 500_000_000), Duration::from_millis(39_500));
        assert_eq!(after(59, 999_999_999), Duration::from_nanos(1));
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
