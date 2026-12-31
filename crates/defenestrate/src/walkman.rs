//! The Walkman on your belt, and the volume keys of the keyboard.
//!
//! What it shows is what the sound server says, not what you asked for.

use crate::{
    app::{App, Subject},
    render::{Contents, rolodex::Face, walkman as draw},
    sound::Noise,
    volume::{News, Order, Output, Volume},
};
use anyhow::{Result, anyhow};
use defenestrate_world::{
    belt::{HIDDEN, Sight, towards},
    camera::Camera,
    room::Quad,
    walkman::{LABEL, Peek, Press, SIZE, THING, press_at},
};
use glam::{Vec2, vec2};
use smithay::reexports::calloop::{
    LoopHandle, RegistrationToken,
    channel::{self, Event},
    timer::{TimeoutAction, Timer},
};
use std::time::Duration;

const KEY_ESC: u32 = 1;
const KEY_TAB: u32 = 15;
pub const KEY_V: u32 = 47;
const KEY_M: u32 = 50;
const KEY_UP: u32 = 103;
const KEY_DOWN: u32 = 108;
const KEY_MUTE: u32 = 113;
const KEY_VOLUME_DOWN: u32 = 114;
const KEY_VOLUME_UP: u32 = 115;

/// Seconds to lift it in front of you, or to put it back.
const LIFT: f32 = 0.25;
/// How long a key is held before it repeats, and how often it does then.
const DELAY: Duration = Duration::from_millis(300);
const REPEAT: Duration = Duration::from_millis(80);
/// How often it looks whether there is a sound server again.
const SEEK: Duration = Duration::from_secs(1);

/// What the keyboard's own keys for it do.
pub fn volume_key(code: u32) -> Option<Press> {
    match code {
        KEY_MUTE => Some(Press::Mute),
        KEY_VOLUME_DOWN => Some(Press::Quieter),
        KEY_VOLUME_UP => Some(Press::Louder),
        _ => None,
    }
}

pub struct Walkman {
    volume: Volume,
    /// None if there is nothing to turn up, or nobody asked yet.
    output: Option<Output>,
    timers: LoopHandle<'static, App>,
    /// The key that is held, and what will repeat it.
    turning: Option<(u32, RegistrationToken)>,
    /// It is looking for a sound server while you hold it up.
    seeking: bool,
    peek: Peek,
    /// How far up it is on your belt, and how far lifted, from 0 to 1.
    level: f32,
    up: f32,
    /// The part of a notch that the mouse wheel has turned.
    wheel: f64,
}

impl Walkman {
    /// With the computer's own volume, unless told what else.
    pub fn new(volume: Option<Volume>, events: LoopHandle<'static, App>) -> Result<Walkman> {
        let volume = match volume {
            Some(volume) => volume,
            None => {
                let (news, inbox) = channel::channel();
                events
                    .insert_source(inbox, |event, _, app| {
                        if let Event::Msg(news) = event {
                            app.volume_news(news);
                        }
                    })
                    .map_err(|e| anyhow!("event loop: {}", e.error))?;
                Volume::server(news)
            }
        };
        Ok(Walkman {
            volume,
            output: None,
            timers: events,
            turning: None,
            seeking: false,
            peek: Peek::default(),
            level: HIDDEN,
            up: 0.0,
            wheel: 0.0,
        })
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    pub fn output(&self) -> Option<&Output> {
        self.output.as_ref()
    }

    fn seen(&self) -> bool {
        self.level > HIDDEN || self.up > 0.0
    }
}

/// How loud it is.
impl App {
    fn ask_volume(&mut self, order: Order) {
        if let Some(news) = self.walkman.volume.send(order) {
            self.volume_news(news);
        }
    }

    fn volume_news(&mut self, news: News) {
        let output = match news {
            News::Is(output) => Some(output),
            News::Gone { why, asked } => {
                if asked && !self.outside() {
                    self.notice(why);
                }
                None
            }
        };
        self.walkman.output = output;
        if self.walkman.seen() {
            self.stale = true;
        }
        self.seek_volume();
    }

    /// While you hold it up with nothing to turn, it goes on looking.
    fn seek_volume(&mut self) {
        let wanted = |app: &App| app.holds_walkman() && app.walkman.output.is_none();
        if self.walkman.seeking || !wanted(self) {
            return;
        }
        let timer = Timer::from_duration(SEEK);
        let set = self.walkman.timers.insert_source(timer, move |_, _, app| {
            app.walkman.seeking = wanted(app);
            if !app.walkman.seeking {
                return TimeoutAction::Drop;
            }
            app.ask_volume(Order::LookAgain);
            TimeoutAction::ToDuration(SEEK)
        });
        self.walkman.seeking = set.is_ok();
    }

    /// As if another program did this, for tests.
    pub fn pretend_volume(&mut self, change: impl FnOnce(&mut Option<Output>)) {
        if let Some(news) = self.walkman.volume.pretend(change) {
            self.volume_news(news);
        }
    }

    /// One of the keyboard's own keys for it.
    pub fn volume_key(&mut self, code: u32, press: Press, pressed: bool) {
        if pressed {
            // Asleep you stay so, but it can still wake you before that.
            self.stirred();
        }
        self.hold_key(code, press, pressed);
    }

    /// A key that turns it for as long as it is held.
    fn hold_key(&mut self, code: u32, press: Press, pressed: bool) {
        if !pressed {
            // Another one may be held by now.
            if self
                .walkman
                .turning
                .as_ref()
                .is_some_and(|(c, _)| *c == code)
            {
                self.stop_turning();
            }
            return;
        }
        self.stop_turning();
        self.turn(press);
        if press == Press::Mute {
            return;
        }
        let timer = Timer::from_duration(DELAY);
        let set = self.walkman.timers.insert_source(timer, move |_, _, app| {
            // The arrows are only for this while you hold it up.
            if volume_key(code).is_none() && !app.holds_walkman() {
                app.walkman.turning = None;
                return TimeoutAction::Drop;
            }
            app.turn(press);
            TimeoutAction::ToDuration(REPEAT)
        });
        match set {
            Ok(token) => self.walkman.turning = Some((code, token)),
            Err(error) => tracing::warn!("the volume keys do not repeat: {error}"),
        }
    }

    /// The key is up, or nobody will tell when it is.
    pub fn stop_turning(&mut self) {
        if let Some((_, token)) = self.walkman.turning.take() {
            self.walkman.timers.remove(token);
        }
    }

    fn turn(&mut self, press: Press) {
        self.sounds.play(Noise::Button);
        let now = self.time();
        self.walkman.peek.touch(now);
        self.ask_volume(Order::Press(press));
        self.stale = true;
    }
}

/// Holding it up.
impl App {
    pub fn lift_walkman(&mut self) {
        self.focus.stand(Subject::Walkman);
        self.cursor = vec2(0.5, 0.5);
        self.notice = None;
        self.walkman.wheel = 0.0;
        self.ask_volume(Order::Look);
        self.stale = true;
    }

    pub fn walkman_key(&mut self, code: u32, pressed: bool) {
        match code {
            KEY_UP => self.hold_key(code, Press::Louder, pressed),
            KEY_DOWN => self.hold_key(code, Press::Quieter, pressed),
            KEY_ESC | KEY_V | KEY_TAB if pressed => self.release(),
            KEY_M if pressed => self.turn(Press::Mute),
            _ => {}
        }
    }

    pub fn walkman_wheel(&mut self, y: f64) {
        self.walkman.wheel += y;
        while self.walkman.wheel.abs() >= 1.0 {
            let by = self.walkman.wheel.signum();
            self.walkman.wheel -= by;
            self.turn(if by > 0.0 {
                Press::Quieter
            } else {
                Press::Louder
            });
        }
    }

    pub fn click_walkman(&mut self) {
        let sight = self.lifted_walkman(&self.camera);
        let at = sight.dot_at(self.cursor * self.view_size());
        if let Some(press) = press_at(at) {
            self.turn(press);
        } else if at.cmplt(Vec2::ZERO).any() || at.cmpgt(SIZE).any() {
            self.release();
        }
    }
}

/// How it looks.
impl App {
    fn lifted_walkman(&self, camera: &Camera) -> Sight {
        Sight::lifted(camera, self.view_size(), &THING, self.walkman.up)
    }

    fn holds_walkman(&self) -> bool {
        !self.outside() && self.focus.on() == Some(&Subject::Walkman)
    }

    /// How far up it belongs on your belt.
    fn walkman_level(&self) -> f32 {
        let nowhere = if self.outside() {
            self.sleeping()
        } else {
            self.ending() || self.asleep() || self.looking_through().is_some()
        };
        if nowhere || self.holds_walkman() || self.walkman.up > 0.0 {
            return HIDDEN;
        }
        self.walkman.peek.level(self.time())
    }

    /// Move it on by `dt` seconds.
    pub fn work_walkman(&mut self, dt: f32) {
        let (open, to) = (self.holds_walkman(), self.walkman_level());
        let walkman = &mut self.walkman;
        if open {
            walkman.peek.end();
        }
        // Out of the way faster if you are waiting for it.
        let hurry = if open { 2.0 } else { 1.0 };
        walkman.level = towards(walkman.level, to, dt * hurry);
        if walkman.level <= HIDDEN || walkman.up > 0.0 {
            let by = if open { dt } else { -dt } / LIFT;
            walkman.up = (walkman.up + by).clamp(0.0, 1.0);
        }
    }

    pub fn walkman_moving(&self) -> bool {
        let up = self.walkman.up;
        let lifting = if self.holds_walkman() {
            up < 1.0
        } else {
            up > 0.0
        };
        lifting || self.walkman.level != self.walkman_level()
    }

    pub fn walkman_contents(&self, contents: &mut Contents, camera: &Camera) {
        let walkman = &self.walkman;
        let lifted = walkman.up > 0.0;
        let sight = if lifted {
            self.lifted_walkman(camera)
        } else if walkman.level > HIDDEN {
            let still = (0.0, 0.0);
            Sight::belt(camera, self.view_size(), &THING, walkman.level, still)
        } else {
            return;
        };
        let level = walkman.output().map(|output| output.level);
        draw::body(&mut contents.props, &sight, level);
        if !lifted {
            // The rest is below the picture.
            return;
        }
        let (from, size) = LABEL;
        let at = |x: f32, y: f32| sight.point(from + size * vec2(x, y), draw::ON_TAPE);
        let quad = Quad {
            centre: at(0.5, 0.5),
            across: at(1.0, 0.5) - at(0.0, 0.5),
            down: at(0.5, 1.0) - at(0.5, 0.0),
        };
        let name = walkman.output().map_or("", |output| &output.name);
        contents.faces.push((quad, Face::Output(name.to_owned())));
    }
}
