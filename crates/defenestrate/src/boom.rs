//! The boom mic that hangs in view while an app listens to your microphone, and the ways
//! to mute it.
//!
//! Its light shows what the sound server says, not what you asked for. It never claims
//! that nobody hears you while somebody may.

use crate::{
    app::App,
    files::parent_of,
    launcher::app_id,
    lock::Stage,
    microphone::{Hearing, Listener, Microphone, Mood, News, Order, Pretence},
    render::{Contents, boom as draw},
    sound::Noise,
};
use anyhow::{Result, anyhow};
use defenestrate_world::{
    apps::{self, Entry},
    boom::{Lag, Shift, Sight, Spot, Visit, WIDE},
    camera::Camera,
};
use glam::{Vec2, vec2};
use smithay::reexports::calloop::{
    LoopHandle,
    channel::{self, Event},
};
use std::{
    f32::consts::{PI, TAU},
    path::PathBuf,
};

pub const KEY_M: u32 = 50;
/// Keyboards send either for the key with a microphone on it.
const KEY_F20: u32 = 190;
const KEY_MICMUTE: u32 = 248;

pub fn mic_key(code: u32) -> bool {
    matches!(code, KEY_F20 | KEY_MICMUTE)
}

pub struct Boom {
    microphone: Microphone,
    /// None if there is no server to say.
    hearing: Option<Hearing>,
    /// What to call those.
    names: Vec<(Listener, String)>,
    /// What you want, until it is so.
    goal: Option<Order>,
    visit: Visit,
    lag: Lag,
    shift: Shift,
    /// Which way you looked when it last moved.
    looked: Vec2,
}

impl Boom {
    /// With the computer's own microphones, unless it should only pretend.
    pub fn new(pretend: Option<Mood>, events: LoopHandle<'static, App>) -> Result<Boom> {
        let (news, inbox) = channel::channel();
        events
            .insert_source(inbox, |event, _, app| {
                if let Event::Msg(news) = event {
                    app.mic_news(news);
                }
            })
            .map_err(|e| anyhow!("event loop: {}", e.error))?;
        let microphone = match pretend {
            Some(mood) => Microphone::pretend(news, mood),
            None => Microphone::server(news)?,
        };
        Ok(Boom {
            microphone,
            hearing: None,
            names: Vec::new(),
            goal: None,
            visit: Visit::default(),
            lag: Lag::default(),
            shift: Shift::default(),
            looked: Vec2::ZERO,
        })
    }

    /// Whether we know that nobody can hear you.
    pub fn muted(&self) -> bool {
        self.hearing.as_ref().is_some_and(|hearing| hearing.muted)
    }

    /// The one that `--mic` gives, for tests.
    pub fn pretence(&mut self) -> Option<&mut Pretence> {
        match &mut self.microphone {
            Microphone::Pretend(pretence) if pretence.mood != Mood::Gone => Some(pretence),
            _ => None,
        }
    }
}

/// The program that a process runs, if we may know.
pub fn program(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

/// The process and those that started it, as far as they are the same program: a browser
/// records in another one than its windows are from.
fn same_program(listener: &Listener) -> Vec<u32> {
    const MOST: usize = 8;
    let Some(pid) = listener.pid else {
        return Vec::new();
    };
    let Some(exe) = program(pid) else {
        return Vec::new();
    };
    // In a sandbox it has another number than out here, where that is somebody else's.
    let named = exe.file_name().and_then(|name| name.to_str());
    if (listener.binary.as_deref()).is_some_and(|binary| named != Some(binary)) {
        return Vec::new();
    }
    let parents = std::iter::successors(Some(pid), |pid| parent_of(*pid));
    let same = parents.take_while(|pid| program(*pid).as_ref() == Some(&exe));
    same.take(MOST).collect()
}

/// The only app that calls itself this.
fn entry_called<'a>(entries: &'a [Entry], name: &str) -> Option<&'a Entry> {
    let mut all = entries.iter().filter(|entry| entry.calls_itself(name));
    all.next().filter(|_| all.next().is_none())
}

/// What an app is called, by what it says of itself.
fn entry_of<'a>(entries: &'a [Entry], listener: &Listener) -> Option<&'a Entry> {
    // NixOS has `.firefox-wrapped` for what you know as `firefox`.
    let binary = listener.binary.as_deref().map(|binary| {
        let inner = binary.strip_prefix('.');
        inner
            .and_then(|b| b.strip_suffix("-wrapped"))
            .unwrap_or(binary)
    });
    let names = [listener.id.as_deref(), binary];
    let mut names = names.into_iter().flatten();
    names.find_map(|name| entry_called(entries, name))
}

/// Who listens.
impl App {
    fn mic_news(&mut self, news: News) {
        match news {
            News::Is(hearing) => {
                let muted = self.boom.muted();
                self.name_listeners(&hearing.listeners);
                let goal = self.boom.goal;
                let done = goal.is_some_and(|goal| (goal == Order::Mute) == hearing.muted);
                if done {
                    self.boom.goal = None;
                }
                // What others do shows only on one that is there.
                if done || (hearing.muted != muted && !hearing.listeners.is_empty()) {
                    let now = self.time();
                    self.boom.visit.touch(now);
                }
                self.boom.hearing = Some(hearing);
            }
            News::Gone => {
                self.boom.hearing = None;
                self.boom.goal = None;
                self.name_listeners(&[]);
            }
            News::Failed(why) => {
                self.boom.goal = None;
                if !self.outside() {
                    self.notice(why);
                }
            }
        }
        self.stale = true;
    }

    fn name_listeners(&mut self, listeners: &[Listener]) {
        let known = std::mem::take(&mut self.boom.names);
        let mut entries = None;
        for listener in listeners {
            if self.boom.names.iter().any(|(other, _)| other == listener) {
                continue;
            }
            let name = known.iter().find(|(other, _)| other == listener);
            let name = name.map(|(_, name)| name.clone()).unwrap_or_else(|| {
                let installed = || apps::installed(&apps::data_dirs(), &apps::languages());
                self.name_listener(listener, entries.get_or_insert_with(installed))
            });
            self.boom.names.push((listener.clone(), name));
        }
        let mut names: Vec<String> = Vec::new();
        for (_, name) in &self.boom.names {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        let now = self.time();
        self.boom.visit.listen(names, now);
    }

    /// Its window knows best, then its entry among the apps. What it calls itself to the
    /// sound server may be the name of some library.
    fn name_listener(&self, listener: &Listener, entries: &[Entry]) -> String {
        let by_window = || {
            let pids = same_program(listener);
            let windows = pids
                .iter()
                .flat_map(|pid| self.windows.iter().filter(|w| w.pid == Some(*pid)));
            windows
                .filter_map(app_id)
                .find_map(|id| entries.iter().find(|entry| entry.calls_itself(&id)))
        };
        let entry = by_window().or_else(|| entry_of(entries, listener));
        let name = entry.map_or(&listener.called, |entry| &entry.name);
        if name.trim().is_empty() {
            "An app".into()
        } else {
            name.clone()
        }
    }

    /// The other way round than what you see. Out on the porch anybody may mute it, but
    /// nobody may turn it on.
    pub fn press_mic(&mut self) {
        let order = if self.boom.muted() {
            Order::Open
        } else {
            Order::Mute
        };
        if order == Order::Open && self.outside() {
            return;
        }
        self.sounds.play(Noise::Button);
        self.boom.goal = Some(order);
        self.boom.microphone.send(order);
        self.stale = true;
    }
}

/// How it looks.
impl App {
    /// Whether it may be in view where you are now.
    fn boom_shows(&self) -> bool {
        match &self.porch.stage {
            Some(Stage::Asleep(_)) => self.alarm_clock_shows(),
            Some(Stage::Gone { .. }) => false,
            // The first picture out there is plain dark.
            Some(_) => self.porch.dark < 1.0,
            None => !self.ending() && !self.asleep(),
        }
    }

    /// How much room there is beside the window you type in, in pixels: to the left and
    /// below, and to the right and above.
    pub fn room_around_window(&self) -> Option<(Vec2, Vec2)> {
        let window = self.focused()?;
        // Where it will be, if you are on your way.
        let eye = if self.focus.snapped() {
            self.facing(window)
        } else {
            self.eye()
        };
        let (place, view) = (self.face(window), self.view_size());
        let seen = eye.view_projection(view);
        let corners = [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE];
        let corners = corners.map(|uv| seen.project_point3(place.point(uv)).truncate());
        let least = corners.into_iter().fold(Vec2::MAX, Vec2::min);
        let most = corners.into_iter().fold(Vec2::MIN, Vec2::max);
        Some(((1.0 + least) * view / 2.0, (1.0 - most) * view / 2.0))
    }

    fn boom_spot(&self) -> Spot {
        if self.outside() {
            return Spot::Corner;
        }
        if self.filling().is_some() {
            return Spot::Tip;
        }
        if let Some((_, above)) = self.room_around_window() {
            let room = above * WIDE / self.view_size().x;
            return if room.cmpge(Spot::ROOM).any() {
                Spot::Corner
            } else {
                Spot::Tip
            };
        }
        if self.focus.on().is_some() || self.holding_up() {
            Spot::Corner
        } else {
            Spot::Free
        }
    }

    /// How far you have turned since it last moved.
    fn turned(&self) -> Vec2 {
        let by = vec2(self.camera.yaw, self.camera.pitch) - self.boom.looked;
        vec2((by.x + PI).rem_euclid(TAU) - PI, by.y)
    }

    /// Move it on by `dt` seconds.
    pub fn work_boom(&mut self, dt: f32) {
        let (shows, spot, turned) = (self.boom_shows(), self.boom_spot(), self.turned());
        let (now, view) = (self.time(), self.view_size());
        let free = spot == Spot::Free && self.walking();
        let boom = &mut self.boom;
        boom.looked = vec2(self.camera.yaw, self.camera.pitch);
        if free && boom.visit.there() {
            boom.lag.turn(turned, dt);
        } else {
            // Something else turns you.
            boom.lag.rest();
        }
        let seen = shows && boom.visit.there();
        boom.shift.work(spot, &boom.lag, view, seen, dt);
        if shows {
            boom.visit.work(now, dt);
        } else {
            boom.visit.hide();
        }
    }

    pub fn boom_moving(&self) -> bool {
        let boom = &self.boom;
        let moving = boom.visit.moving(self.time())
            || (boom.visit.there() && (boom.shift.moving() || boom.lag.moving()));
        moving && self.boom_shows()
    }

    /// Whether a click hits it. Not while it swings, or you could not help it.
    pub fn boom_aimed(&self) -> bool {
        let boom = &self.boom;
        self.boom_shows()
            && self.boom_spot() == Spot::Free
            && boom.visit.settled()
            && !boom.shift.moving()
            && boom.lag.aimed_after(self.turned())
    }

    pub fn mic_hint(&self) -> &'static str {
        if self.boom.muted() {
            "Click to unmute"
        } else {
            "Click to mute"
        }
    }

    /// What it is there for, while it is new.
    pub fn listening_hint(&self) -> Option<String> {
        let walking = self.walking() && !self.holding_up() && !self.boom.muted();
        let hint = self.boom.visit.hint(self.time());
        hint.filter(|_| walking && self.boom_shows())
    }

    /// `dim` is how much of the light is left.
    pub fn boom_contents(&self, contents: &mut Contents, camera: &Camera, dim: f32) {
        let (boom, view, now) = (&self.boom, self.view_size(), self.time());
        if !self.boom_shows() || !boom.visit.there() {
            return;
        }
        let Some(stand) = boom.shift.stand(&boom.visit, view) else {
            return;
        };
        let muted = boom.muted();
        // Over a window it is in the way, so only while it is news.
        let tagged = self.boom_spot() != Spot::Tip || boom.visit.is_news(now);
        let says = match self.outside() {
            false => boom.visit.tag(now),
            // Anybody could read names out there.
            true if muted => "Microphone".into(),
            true => "Microphone on".into(),
        };
        contents.boom = Some(draw::Boom {
            sight: Sight::new(camera, view, stand),
            muted,
            aimed: self.walking() && self.boom_aimed() && !self.holding_up(),
            tag: tagged.then_some(says),
            dim,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, name: &str, exec: &str) -> Entry {
        Entry {
            id: id.into(),
            name: name.into(),
            exec: vec![exec.into()],
            ..Entry::default()
        }
    }

    fn listener(id: Option<&str>, binary: &str) -> Listener {
        Listener {
            id: id.map(str::to_owned),
            binary: Some(binary.into()),
            called: "WEBRTC VoiceEngine".into(),
            ..Listener::default()
        }
    }

    #[test]
    fn finds_who_it_is_among_the_apps() {
        let entries = [
            entry("firefox", "Firefox", "/run/current-system/sw/bin/firefox"),
            entry("discord", "Discord", "Discord"),
            entry("one", "One", "electron"),
            entry("two", "Two", "electron"),
        ];
        let named = |listener| entry_of(&entries, &listener).map(|entry| &*entry.name);
        assert_eq!(named(listener(None, ".firefox-wrapped")), Some("Firefox"));
        assert_eq!(named(listener(None, "Discord")), Some("Discord"));
        assert_eq!(named(listener(None, "electron")), None, "either of two");
        assert_eq!(named(listener(Some("two"), "electron")), Some("Two"));
        assert_eq!(named(listener(None, "arecord")), None);
    }

    #[test]
    fn a_number_from_a_sandbox_is_nobody_out_here() {
        let own = std::process::id();
        let exe = program(own).unwrap();
        let exe = exe.file_name().unwrap().to_str().unwrap();
        let with = |binary: &str| Listener {
            pid: Some(own),
            ..listener(None, binary)
        };
        assert_eq!(same_program(&with(exe)).first(), Some(&own));
        assert!(same_program(&with("firefox")).is_empty());
    }
}
