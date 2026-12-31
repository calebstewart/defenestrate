//! When it is night, and how far it has fallen.

use std::{fmt, str::FromStr};

const DAY: u32 = 24 * 60;
/// Minutes that dusk takes, and dawn. Both are part of the night.
const TURNING: u32 = 60;

/// From when to when it is night, in minutes since midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hours {
    from: u32,
    to: u32,
}

impl Hours {
    /// How far night has fallen this many minutes after midnight, from 0 to 1.
    pub fn fallen(self, minute: u32) -> f32 {
        let since = |start: u32| (minute + DAY - start) % DAY;
        let long = (self.to + DAY - self.from) % DAY;
        if since(self.from) >= long {
            return 0.0;
        }
        let (gone, left) = (since(self.from), long - since(self.from));
        // Half of a short night is dusk, and the rest dawn.
        let turning = TURNING.min(long / 2).max(1);
        (gone.min(left) as f32 / turning as f32).min(1.0)
    }

    /// When it starts, as the clock has it.
    pub fn start(self) -> String {
        written(self.from)
    }
}

fn written(minute: u32) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// When it is night, if ever.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Nights(pub Option<Hours>);

impl Nights {
    pub fn fallen(self, minute: u32) -> f32 {
        self.0.map_or(0.0, |hours| hours.fallen(minute))
    }
}

impl fmt::Display for Nights {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.0 {
            Some(Hours { from, to }) => write!(f, "{}-{}", written(from), written(to)),
            None => write!(f, "never"),
        }
    }
}

impl FromStr for Nights {
    type Err = String;

    /// `18:00-07:00`, or `never`.
    fn from_str(text: &str) -> Result<Nights, String> {
        if text == "never" {
            return Ok(Nights(None));
        }
        let hours = || {
            let (from, to) = text.split_once('-')?;
            let (from, to) = (minute(from)?, minute(to)?);
            (from != to).then_some(Hours { from, to })
        };
        match hours() {
            Some(hours) => Ok(Nights(Some(hours))),
            None => Err("expected hours such as 18:00-07:00, or never".into()),
        }
    }
}

fn minute(text: &str) -> Option<u32> {
    let (hour, minute) = text.split_once(':')?;
    let number = |text: &str, below: u32| {
        let digits = (1..=2).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
        let number = text.parse::<u32>().ok().filter(|_| digits)?;
        (number < below).then_some(number)
    };
    let minute = number(minute, 60).filter(|_| minute.len() == 2)?;
    Some(number(hour, 24)? * 60 + minute)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hours: &str, time: &str) -> f32 {
        let nights: Nights = hours.parse().unwrap();
        nights.fallen(minute(time).unwrap())
    }

    #[test]
    fn falls_in_an_hour_and_lifts_in_one() {
        for (time, fallen) in [
            ("10:10", 0.0),
            ("17:59", 0.0),
            ("18:00", 0.0),
            ("18:30", 0.5),
            ("19:00", 1.0),
            ("23:59", 1.0),
            ("0:00", 1.0),
            ("06:00", 1.0),
            ("06:45", 0.25),
            ("07:00", 0.0),
        ] {
            assert_eq!(at("18:00-07:00", time), fallen, "{time}");
        }
    }

    #[test]
    fn never_jumps() {
        for hours in ["18:00-07:00", "01:00-05:00", "23:30-00:30", "12:00-11:59"] {
            let nights: Nights = hours.parse().unwrap();
            for minute in 0..DAY {
                let step = nights.fallen(minute) - nights.fallen((minute + 1) % DAY);
                assert!(step.abs() < 0.04, "{hours}: {step} at {minute}");
            }
            let darkest = (0..DAY).map(|m| nights.fallen(m)).fold(0.0, f32::max);
            assert_eq!(darkest, 1.0, "{hours}");
        }
    }

    #[test]
    fn may_never_come() {
        let never: Nights = "never".parse().unwrap();
        assert!((0..DAY).all(|minute| never.fallen(minute) == 0.0));
    }

    #[test]
    fn reads_what_it_writes() {
        for hours in ["18:00-07:00", "00:05-23:59", "never"] {
            assert_eq!(hours.parse::<Nights>().unwrap().to_string(), hours);
        }
        assert_eq!(
            "8:00-9:30".parse::<Nights>().unwrap().to_string(),
            "08:00-09:30"
        );
        for wrong in [
            "",
            "18:00",
            "18-7",
            "18:00-18:00",
            "24:00-07:00",
            "18:60-07:00",
            "18:0-07:00",
            "+8:00-07:00",
            "18:00-07:00-08:00",
        ] {
            assert!(wrong.parse::<Nights>().is_err(), "{wrong}");
        }
    }
}
