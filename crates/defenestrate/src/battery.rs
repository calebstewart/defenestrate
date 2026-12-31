//! The computer's battery, which the beeper and the camcorder show.
//!
//! A thread of our own reads it, since some firmware takes its time to answer.

use crate::app::App;
use anyhow::{Context as _, Result, anyhow};
use defenestrate_world::{
    battery::{Advice, Charge, Warning, Warnings},
    beeper::{Message, Urgency},
};
use smithay::reexports::calloop::{
    LoopHandle,
    channel::{self, Event, Sender},
};
use std::{fs, path::Path, thread, time::Duration};

/// Where the kernel lists batteries and chargers.
const SUPPLIES: &str = "/sys/class/power_supply";
/// How often it looks.
const OFTEN: Duration = Duration::from_secs(5);
/// How many times in a row it has to read less than all of them to believe that.
const DOUBTS: u32 = 3;

/// Where to look.
pub enum Source {
    Computer,
    /// For headless runs, which must look the same on every computer.
    Pretend(Option<Charge>),
}

#[derive(Default)]
pub struct Battery {
    /// None if there is no battery.
    pub charge: Option<Charge>,
    warnings: Warnings,
    /// The number of the last warning, unless that was taken back.
    warned: Option<u32>,
}

/// Look every now and then, and tell the program what changed.
pub fn watch(events: &LoopHandle<'static, App>) -> Result<()> {
    let (news, inbox) = channel::channel();
    events
        .insert_source(inbox, |event, _, app| {
            if let Event::Msg(charge) = event {
                app.battery_is(charge);
            }
        })
        .map_err(|e| anyhow!("event loop: {}", e.error))?;
    thread::Builder::new()
        .name("battery".into())
        .spawn(move || look(Path::new(SUPPLIES), &news))
        .context("starting a thread")?;
    Ok(())
}

fn look(supplies: &Path, news: &Sender<Option<Charge>>) {
    let mut sight = Sight::default();
    loop {
        if let Some(charge) = sight.after(read(supplies))
            && news.send(charge).is_err()
        {
            return;
        }
        thread::sleep(OFTEN);
    }
}

/// What it said last, and how often it has been doubtful since.
#[derive(Default)]
struct Sight {
    charge: Option<Charge>,
    doubts: u32,
}

impl Sight {
    /// What there is to tell after this reading.
    fn after(&mut self, Reading { charge, whole }: Reading) -> Option<Option<Charge>> {
        self.doubts = if whole { 0 } else { self.doubts + 1 };
        if (1..DOUBTS).contains(&self.doubts) || charge == self.charge {
            return None;
        }
        self.charge = charge;
        Some(charge)
    }
}

#[derive(Debug, PartialEq)]
struct Reading {
    charge: Option<Charge>,
    /// There is a battery, and each said how full it is.
    whole: bool,
}

struct Cell {
    percent: f64,
    /// How much it holds, in watt hours or in ampere hours.
    energy: Option<f64>,
    charge: Option<f64>,
    status: String,
}

/// All batteries of the computer as one, and whether they run down.
fn read(supplies: &Path) -> Reading {
    let (mut cells, mut whole, mut mains) = (Vec::new(), true, false);
    for entry in fs::read_dir(supplies).into_iter().flatten().flatten() {
        let path = entry.path();
        let word = |name: &str| {
            let text = fs::read_to_string(path.join(name)).ok()?;
            Some(text.trim().to_owned())
        };
        // Those of mice and headsets are devices.
        if word("scope").as_deref() == Some("Device") {
            continue;
        }
        if word("type").as_deref() != Some("Battery") {
            mains |= word("online").is_some_and(|online| online != "0");
            continue;
        }
        // An empty bay.
        if word("present").as_deref() == Some("0") {
            continue;
        }
        let number = |name: &str| word(name)?.parse::<f64>().ok();
        let full = |unit: &str| number(&format!("{unit}_full")).filter(|full| *full > 0.0);
        let share = |unit: &str| Some(number(&format!("{unit}_now"))? / full(unit)? * 100.0);
        let percent = number("capacity")
            .or_else(|| share("energy"))
            .or_else(|| share("charge"));
        let Some(percent) = percent else {
            whole = false;
            continue;
        };
        cells.push(Cell {
            percent,
            energy: full("energy"),
            charge: full("charge"),
            status: word("status").unwrap_or_default(),
        });
    }
    if cells.is_empty() {
        return Reading {
            charge: None,
            whole: false,
        };
    }
    let sizes = |size: fn(&Cell) -> Option<f64>| cells.iter().map(size).collect::<Option<Vec<_>>>();
    let sizes = sizes(|cell| cell.energy)
        .or_else(|| sizes(|cell| cell.charge))
        .unwrap_or_else(|| vec![1.0; cells.len()]);
    let held: f64 = (cells.iter().zip(&sizes))
        .map(|(cell, size)| cell.percent * size)
        .sum();
    let percent = held / sizes.iter().sum::<f64>();
    let says = |status: &str| cells.iter().any(|cell| cell.status == status);
    let resting = |cell: &Cell| matches!(cell.status.as_str(), "Full" | "Not charging");
    let plugged =
        says("Charging") || (!says("Discharging") && (mains || cells.iter().all(resting)));
    Reading {
        charge: Some(Charge {
            percent: percent.round().clamp(0.0, 100.0) as u8,
            plugged,
        }),
        whole,
    }
}

impl App {
    /// It is this full now, or there is none.
    pub fn battery_is(&mut self, charge: Option<Charge>) {
        if self.battery.charge != charge {
            self.battery.charge = charge;
            self.repaint();
        }
        let now = self.time();
        let advice = self.battery.warnings.hear(charge, now);
        if advice == Advice::Nothing {
            return;
        }
        if let Some(id) = self.battery.warned.take() {
            self.take_back(id);
        }
        if let (Advice::Warn(warning), Some(charge)) = (advice, charge) {
            // It comes from us, so it does whatever bus the apps are on.
            let message = says(warning, charge.percent);
            self.battery.warned = Some(self.beep(message, false));
        }
    }
}

/// The number comes first: while you type you see no more than a line.
fn says(warning: Warning, percent: u8) -> Message {
    let (summary, body, urgency) = match warning {
        Warning::Low => (
            format!("Low: {percent}% left"),
            "Plug it in soon.",
            Urgency::Normal,
        ),
        Warning::Empty => (
            format!("Nearly empty: {percent}%"),
            "Plug it in now. Save your work.",
            Urgency::Critical,
        ),
    };
    Message {
        app: "Battery".into(),
        summary,
        body: body.into(),
        urgency,
        ..Message::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What it reads if these are the supplies, with these files in each.
    fn reading(supplies: &[&[(&str, &str)]]) -> Reading {
        let tmp = tempfile::tempdir().unwrap();
        for (i, files) in supplies.iter().enumerate() {
            let dir = tmp.path().join(i.to_string());
            fs::create_dir(&dir).unwrap();
            for (name, text) in *files {
                fs::write(dir.join(name), format!("{text}\n")).unwrap();
            }
        }
        read(tmp.path())
    }

    fn whole(percent: u8, plugged: bool) -> Reading {
        Reading {
            charge: Some(Charge { percent, plugged }),
            whole: true,
        }
    }

    const NONE: Reading = Reading {
        charge: None,
        whole: false,
    };
    const BATTERY: (&str, &str) = ("type", "Battery");
    const MAINS: &[(&str, &str)] = &[("type", "Mains"), ("online", "1")];
    const UNPLUGGED: &[(&str, &str)] = &[("type", "Mains"), ("online", "0")];

    #[test]
    fn finds_only_the_computers_own() {
        let mouse = [BATTERY, ("scope", "Device"), ("capacity", "9")];
        let bay = [BATTERY, ("present", "0"), ("capacity", "0")];
        assert_eq!(reading(&[&mouse, &bay, MAINS]), NONE);
        assert_eq!(read(Path::new("/nowhere/at/all")), NONE);
        let own = [BATTERY, ("capacity", "72"), ("status", "Discharging")];
        assert_eq!(reading(&[&mouse, &bay, &own]), whole(72, false));
    }

    #[test]
    fn knows_whether_it_runs_down() {
        let plugged = |status, mains| {
            let own = [BATTERY, ("capacity", "80"), ("status", status)];
            reading(&[&own, mains]).charge.unwrap().plugged
        };
        for status in ["Charging", "Full", "Not charging", "Unknown"] {
            assert!(plugged(status, MAINS), "{status}");
        }
        // The charger is too weak.
        assert!(!plugged("Discharging", MAINS));
        assert!(!plugged("Discharging", UNPLUGGED));
        assert!(!plugged("Unknown", UNPLUGGED));
    }

    #[test]
    fn does_without_a_percentage() {
        for unit in ["energy", "charge"] {
            let (now, full) = (format!("{unit}_now"), format!("{unit}_full"));
            let own = [
                BATTERY,
                (&now, "21000000"),
                (&full, "50000000"),
                ("status", "Discharging"),
            ];
            assert_eq!(reading(&[&own]), whole(42, false));
        }
        assert_eq!(reading(&[&[BATTERY, ("status", "Discharging")]]), NONE);
    }

    #[test]
    fn two_count_as_one() {
        let small = [
            BATTERY,
            ("capacity", "100"),
            ("energy_full", "20000000"),
            ("status", "Not charging"),
        ];
        let large = [
            BATTERY,
            ("capacity", "25"),
            ("energy_full", "60000000"),
            ("status", "Discharging"),
        ];
        assert_eq!(reading(&[&small, &large]), whole(44, false));
        // How large they are is only known of one.
        assert_eq!(reading(&[&small[..2], &large]), whole(63, false));
        let silent = [BATTERY, ("status", "Discharging")];
        assert!(!reading(&[&small, &silent]).whole);
    }

    #[test]
    fn tells_what_changed_and_believes_no_single_failure() {
        let mut sight = Sight::default();
        let full = whole(90, false).charge;
        assert_eq!(sight.after(NONE), None);
        assert_eq!(sight.after(whole(90, false)), Some(full));
        assert_eq!(sight.after(whole(90, false)), None);
        assert_eq!(sight.after(NONE), None);
        assert_eq!(sight.after(NONE), None);
        assert_eq!(sight.after(whole(90, false)), None);
        assert_eq!(
            [(); 4].map(|()| sight.after(NONE)),
            [None, None, Some(None), None]
        );
    }

    #[test]
    fn a_warning_fits_on_the_screen() {
        for warning in [Warning::Low, Warning::Empty] {
            let message = says(warning, 15);
            assert!(message.summary.len() < defenestrate_world::beeper::COLUMNS);
        }
    }
}
