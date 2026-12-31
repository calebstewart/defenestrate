//! Night, and the cord on the lamp that chooses between warm and white light.

use crate::{app::App, kept::Kept, render::light::Light, sound::Noise};
use defenestrate_world::night::Nights;
use std::path::Path;

pub struct Lamps {
    pub nights: Nights,
    /// Whether their light is warm. Kept for the next time.
    warm: Kept,
}

impl Lamps {
    /// As you left them, which is kept in this directory.
    pub fn open(nights: Nights, dir: Option<&Path>) -> Lamps {
        Lamps {
            nights,
            warm: Kept::open(dir, "light", ["warm", "white"], true),
        }
    }
}

impl App {
    /// What light there is now.
    pub fn light(&self) -> Light {
        Light {
            night: self.lamps.nights.fallen(self.clock.minutes()),
            warm: self.lamps.warm.yes(),
        }
    }

    pub fn pull_cord(&mut self) {
        if self.lamps.nights.0.is_none() {
            return;
        }
        self.lamps.warm.turn();
        self.sounds.play(Noise::Button);
        self.stale = true;
    }

    /// What pulling it does.
    pub fn cord_hint(&self) -> String {
        let Some(hours) = self.lamps.nights.0 else {
            return "The lamp stays off: it is never night".into();
        };
        let other = if self.lamps.warm.yes() {
            "white"
        } else {
            "warm"
        };
        if self.light().night > 0.0 {
            format!("Click for {other} light")
        } else {
            format!("Click for {other} light from {}", hours.start())
        }
    }
}
