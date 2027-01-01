//! What you do at home: lie down. For falling asleep see `doze.rs`, and for
//! leaving `lock.rs`.

use crate::{
    app::{App, Subject},
    render::{
        Contents, Night, home as draw,
        mesh::{Colour, Mesh},
    },
    sound::{Noise, passed},
};
use defenestrate_world::home::Choice;
use glam::vec2;

/// The end of a night that was only a dream, in seconds: when the alarm clock
/// rings, the light starts to come back, you yawn, which goes on as you get up,
/// and you are awake.
const ALARM: f32 = 0.3;
const LIGHT: f32 = 1.3;
const YAWN: f32 = 1.6;
const NIGHT: f32 = 2.2;
/// Seconds for the light to go down when you lie down.
const DUSK: f32 = 0.2;

/// In bed.
#[derive(Default)]
pub struct Rest {
    /// How far the lights are down, from 0 to 1.
    dusk: f32,
    /// How long ago that dream ended, and what you hear on waking up.
    asleep: Option<(f32, String)>,
    /// Whether you heard the springs as you lay down, and not since.
    heard: bool,
}

/// How black it is at this time of the night, from 0 to 1.
fn black(time: f32) -> f32 {
    ((NIGHT - time) / (NIGHT - LIGHT)).clamp(0.0, 1.0)
}

/// When the light comes back if you are woken now: from as black as it is.
fn woken(time: f32) -> f32 {
    time.max(NIGHT - black(time) * (NIGHT - LIGHT))
}

impl App {
    pub fn go_to_bed(&mut self) {
        let Some(home) = &self.room.home else {
            return;
        };
        let view = home.lying();
        self.focus.snap(Subject::Bed, &self.camera, view);
        self.cursor = vec2(0.5, 0.5);
        self.rest = Rest::default();
        self.stale = true;
    }

    /// Whether you can choose anything: not while lying down or asleep.
    pub fn in_bed(&self) -> bool {
        self.focus.on() == Some(&Subject::Bed)
            && !self.focus.gliding()
            && self.rest.asleep.is_none()
            && !self.doze.closing()
    }

    /// The sign the mouse is on.
    pub fn choice(&self) -> Option<Choice> {
        let home = self.room.home.as_ref().filter(|_| self.in_bed())?;
        let way = self.camera.through(self.cursor, self.view_size());
        home.choice(&self.camera, way)
    }

    pub fn choose_in_bed(&mut self) {
        if !self.in_bed() {
            return;
        }
        let choice = self.choice();
        if choice.is_some() {
            self.sounds.play(Noise::Button);
        }
        match choice {
            Some(Choice::Sleep) => self.close_eyes(),
            Some(Choice::GetUp) | None => self.release(),
        }
        self.stale = true;
    }

    /// It is just before the alarm, and what went before was a dream.
    pub fn wake_up(&mut self, waking: impl Into<String>) {
        self.release();
        self.focus.let_go();
        let Some(home) = &self.room.home else {
            // It went while you were on your way out.
            self.camera.settle(&self.room);
            self.notice(waking);
            return;
        };
        self.camera = home.beside_bed();
        self.focus.snap(Subject::Bed, &self.camera, home.lying());
        // You are there already.
        self.focus.advance(&mut self.camera, f32::INFINITY);
        self.cursor = vec2(0.5, 0.5);
        self.rest = Rest {
            dusk: 1.0,
            asleep: Some((0.0, waking.into())),
            heard: true,
        };
    }

    /// Wake up early, if you are not waking up already.
    pub fn stir(&mut self) {
        let Some((time, _)) = &mut self.rest.asleep else {
            return;
        };
        if *time >= LIGHT {
            return;
        }
        *time = woken(*time);
        self.sounds.stop(Noise::Alarm);
        // It had hardly gone dark.
        if *time >= YAWN {
            self.sounds.play(Noise::Waking);
        }
    }

    /// Whether you are still waking up from that dream, and nothing you do matters
    /// but `stir`.
    pub fn asleep(&self) -> bool {
        self.rest.asleep.is_some()
    }

    /// Move whatever you are up to at home on by `dt` seconds.
    pub fn live(&mut self, dt: f32) {
        self.shut_down(dt);
        let lying = self.focus.on() == Some(&Subject::Bed);
        if std::mem::replace(&mut self.rest.heard, lying) != lying {
            self.sounds.play(Noise::Bed);
        }
        let down = self.focus.on() == Some(&Subject::Bed) && !self.focus.gliding();
        let by = if down { dt } else { -dt } / DUSK;
        self.rest.dusk = (self.rest.dusk + by).clamp(0.0, 1.0);
        if let Some((time, waking)) = &mut self.rest.asleep {
            *time += dt;
            let now = |at| passed(*time, dt, at);
            if now(ALARM) {
                self.sounds.play(Noise::Alarm);
            }
            if now(YAWN) {
                self.sounds.play(Noise::Waking);
            }
            if *time >= NIGHT {
                let waking = std::mem::take(waking);
                self.rest.asleep = None;
                self.release();
                self.notice(waking);
            }
        }
    }

    pub fn living(&self) -> bool {
        self.shutdown.moving()
            || self.rest.asleep.is_some()
            || (self.rest.dusk > 0.0 && self.rest.dusk < 1.0)
            // It has only just become time for the lights to go down, or up.
            || (self.in_bed() != (self.rest.dusk > 0.0))
    }

    pub fn home_contents(&self, contents: &mut Contents) {
        if self.rest.dusk > 0.0 {
            let mut night = Night {
                shade: Colour(0x161230, 0.62 * self.rest.dusk),
                props: Mesh::default(),
                signs: Vec::new(),
            };
            if let Some(home) = self.room.home.as_ref().filter(|_| self.in_bed()) {
                let (m, signs) = (&mut night.props, &mut night.signs);
                draw::choices(m, signs, home, self.choice());
            }
            contents.night = Some(night);
        }
        if let Some(black) = self.blackness() {
            contents.veil = Some(black);
        }
    }

    /// How black it is meanwhile.
    pub fn blackness(&self) -> Option<Colour> {
        let (time, _) = self.rest.asleep.as_ref()?;
        let black = black(*time);
        let eased = black * black * (3.0 - 2.0 * black);
        Some(Colour(0x080614, eased))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_black_until_after_the_alarm() {
        assert_eq!(black(NIGHT), 0.0);
        for time in [0.0, ALARM, LIGHT] {
            assert_eq!(black(time), 1.0, "at {time} s");
        }
    }

    #[test]
    fn waking_early_never_jumps_the_light() {
        for step in 0..=22 {
            let time = step as f32 * 0.1;
            let then = woken(time);
            assert!((LIGHT - 1e-4..=NIGHT).contains(&then), "{then}");
            assert!((black(then) - black(time)).abs() < 1e-4, "at {time} s");
        }
    }
}
