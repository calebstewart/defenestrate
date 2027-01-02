//! Up at the clock on the wall: turning its hands, which sets the computer's time, and
//! pulling its plug, which is whether the computer gets that from the network.
//!
//! The plug shows what the computer says, never what you asked for. Nothing here waits
//! for an answer: somebody may have to type a password first (see `timedate.rs`).

use crate::{
    app::{App, Subject},
    render::{Contents, cozy, ladder as draw},
    sound::{Noise, passed},
    ticks,
    timedate::{Keeper, News, Why, Wish},
};
use defenestrate_world::{
    camera::Camera,
    doze::NODDING,
    hands::Item,
    ladder::{
        self as rules, DOWN, Dial, Ladder as Shape, Part, SOCKET, SWAY, Turning, UP, Whirl,
        climbing, fallen, in_reach, on_wall, part, rungs, swaying, top,
    },
    room::Room,
};
use glam::{Vec2, vec2};
use jiff::{SignedDuration, ZonedDateTime};
use std::time::{Duration, Instant};

const KEY_ESC: u32 = 1;
const KEY_ENTER: u32 = 28;
const KEY_S: u32 = 31;
const KEY_G: u32 = 34;
const KEY_KEYPAD_ENTER: u32 = 96;
const KEY_UP: u32 = 103;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_DOWN: u32 = 108;

/// How often to look at the plug while you are up there. Not all that can happen to it is
/// announced.
const LOOKS: Duration = Duration::from_secs(2);
/// How long to say what came of it.
const TOLD: Duration = Duration::from_secs(6);
/// Seconds for the ladder to stand, and for the plug to go in or out.
const SET: f32 = 0.6;
const PLUGS: f32 = 0.15;
/// How far out the plug is while you pull at it, and while you push it in, until the
/// computer has answered.
const PULLED: f32 = 0.2;
const PUSHED: f32 = 0.35;
/// How far off the wall the hands are, and your fingertips.
const HANDS: f32 = 0.04;

const HELD: &str = "Network time holds the hands. Pull the plug first";

#[derive(Default)]
pub struct Ladder {
    /// Who can set the time, if this is more than a game to the computer.
    pub keeper: Option<Box<dyn Keeper>>,
    /// Whether the time comes from the network, if it could.
    synced: Option<bool>,
    looked: Option<Instant>,
    up: Option<Up>,
    /// How far the ladder has been set down, from 0 to 1.
    set: f32,
    /// How many minutes you have wound the clock on.
    wound: i64,
    grip: Option<Grip>,
    asking: Option<Asking>,
    whirl: Option<Whirl>,
    /// Where the hands were in the last picture.
    seen: Option<Dial>,
    /// How far the plug is out, from 0 to 1.
    plug: f32,
    /// What is left of the last notch of the wheel.
    notch: f64,
    /// What happened while you were out.
    untold: Vec<String>,
}

/// You are on it.
struct Up {
    /// Where you stood before.
    from: Camera,
    time: f32,
}

enum Grip {
    Hand(Turning),
    /// It will not turn.
    Stuck(Turning),
    /// By how much you have moved it, from where you took it.
    Plug {
        from: f32,
        by: f32,
    },
}

struct Asking {
    wish: Wish,
    /// What the clock is to show, and since when it does.
    at: ZonedDateTime,
    since: Instant,
}

impl Ladder {
    /// What you hear of it once you are back.
    pub fn untold(&mut self) -> Vec<String> {
        std::mem::take(&mut self.untold)
    }

    /// Whether the clock waits for the computer to do something.
    pub fn asks(&self) -> bool {
        self.asking.is_some()
    }

    /// The clock was put at another time, which nobody has to see.
    pub fn forget_hands(&mut self) {
        self.seen = None;
    }
}

fn towards(from: f32, to: f32, by: f32) -> f32 {
    from + (to - from).clamp(-by, by)
}

fn minutes(at: &ZonedDateTime) -> f32 {
    f32::from(at.hour()) * 60.0 + f32::from(at.minute())
}

/// Getting up there and down again.
impl App {
    pub fn on_ladder(&self) -> bool {
        self.ladder.up.is_some()
    }

    /// Whether you have arrived, and hold nothing up.
    fn at_clock(&self) -> bool {
        let there = self.ladder.up.as_ref().is_some_and(|up| up.time >= UP);
        there && self.focus.on() == Some(&Subject::Ladder)
    }

    /// Whether a click would take you up.
    pub fn clock_in_reach(&self) -> bool {
        !self.room.is_roof() && in_reach(&self.room.clock(), self.camera.at)
    }

    pub fn climb_ladder(&mut self) {
        let view = top(&self.room.clock());
        self.focus.climb(Subject::Ladder, &self.camera, view);
        self.ladder.up = Some(Up {
            from: self.focus.floor().unwrap_or(self.camera),
            time: 0.0,
        });
        self.ladder.notch = 0.0;
        self.cursor = vec2(0.6, 0.66);
        self.notice = None;
        self.sounds.play(Noise::Ladder);
        self.look_at_plug();
        self.stale = true;
    }

    /// Let go of the keyboard while you are on it. What you held up there goes down first.
    pub fn release_on_ladder(&mut self) {
        if self.focus.on() != Some(&Subject::Ladder) {
            return self.perch();
        }
        self.focus.release_over(&self.camera, DOWN);
        self.sounds.play(Noise::PickUp);
        self.step_off();
        if self.ladder.synced == Some(false) && self.ladder.asking.is_none() {
            self.notice("Network time is still off");
        }
    }

    /// Back to the clock, from a window that you held up.
    fn perch(&mut self) {
        if let Some(up) = &self.ladder.up {
            self.camera = top(&self.room.clock());
            self.focus.perch(Subject::Ladder, up.from);
        }
    }

    /// Whatever moves you now, it is not the ladder.
    fn step_off(&mut self) {
        self.ladder.up = None;
        self.ladder.grip = None;
        if self.ladder.asking.is_none() {
            self.unwind();
        }
    }

    /// The hands go back to the real time, if you moved them.
    fn unwind(&mut self) {
        if std::mem::take(&mut self.ladder.wound) != 0 {
            self.ladder.whirl = self.ladder.seen.map(|seen| Whirl::new(seen, false));
        }
    }

    /// You are in another room.
    pub fn leave_ladder(&mut self) {
        if !self.on_ladder() {
            return;
        }
        if self.focus.on() != Some(&Subject::Ladder) {
            self.release();
        }
        self.step_off();
        self.ladder.set = 0.0;
        self.focus.let_go();
    }

    /// You have nodded off up there. True if you were.
    pub fn fall_off_ladder(&mut self) -> bool {
        if !self.on_ladder() {
            return false;
        }
        self.leave_ladder();
        self.camera = fallen(&self.room.clock());
        self.camera.settle(&self.room);
        self.ladder.untold.push("You fell off the ladder".into());
        true
    }

    /// Use what you hold, if that is a window. It may ask for your password.
    pub fn raise_on_ladder(&mut self) {
        let Item::Window(id) = self.hands.held() else {
            return;
        };
        if !self.at_clock() {
            return;
        }
        self.ladder.grip = None;
        self.focus.let_go();
        self.raise_window(id);
        if self.focus.on().is_none() {
            self.perch();
        }
    }
}

/// What you do with the clock.
impl App {
    /// Where your fingertips are, on the clock.
    fn fingertips(&self) -> Option<Vec2> {
        let way = self.camera.through(self.cursor, self.view_size());
        on_wall(&self.room.clock(), self.camera.at, way, HANDS)
    }

    /// Whether the clock has to be left alone for now.
    fn clock_busy(&self) -> bool {
        let whirls = self.ladder.whirl.as_ref().is_some_and(Whirl::wild);
        !self.at_clock() || self.ladder.asking.is_some() || whirls
    }

    pub fn press_on_ladder(&mut self) {
        let Some(at) = self.fingertips().filter(|_| !self.clock_busy()) else {
            return;
        };
        let ladder = &mut self.ladder;
        let plug = ladder.synced.map(|_| ladder.plug);
        let Some(part) = part(&self.room.clock(), at, plug) else {
            return;
        };
        ladder.grip = match part {
            Part::Middle => return self.set_time(),
            Part::Plug => Some(Grip::Plug {
                from: at.x,
                by: 0.0,
            }),
            Part::Hour | Part::Minute => Turning::new(part, at).map(|turning| {
                if ladder.synced == Some(true) {
                    Grip::Stuck(turning)
                } else {
                    Grip::Hand(turning)
                }
            }),
        };
        self.stale = true;
    }

    pub fn drag_on_ladder(&mut self) {
        let Some(at) = self.fingertips() else {
            return;
        };
        match &mut self.ladder.grip {
            Some(Grip::Hand(turning)) => {
                let by = turning.pull(at);
                self.turn_hands(by);
            }
            Some(Grip::Stuck(turning)) => {
                turning.pull(at);
            }
            Some(Grip::Plug { from, by }) => *by = at.x - *from,
            None => {}
        }
    }

    /// The button came up again.
    pub fn let_go_on_ladder(&mut self) {
        match self.ladder.grip.take() {
            Some(Grip::Stuck(_)) => self.notice(HELD),
            Some(Grip::Plug { .. }) => {
                if let Some(on) = self.ladder.synced {
                    self.unwind();
                    self.ask_for_time(Wish::Sync(!on));
                }
            }
            Some(Grip::Hand(_)) | None => {}
        }
        self.stale = true;
    }

    /// Nobody holds the button any more, and nothing is to come of it.
    pub fn drop_on_ladder(&mut self) {
        self.ladder.grip = None;
    }

    /// Turn the hands by this many minutes.
    fn turn_hands(&mut self, by: i64) {
        if by == 0 || self.clock_busy() {
            return;
        }
        if self.ladder.synced == Some(true) {
            return self.notice(HELD);
        }
        self.ladder.wound += by;
        // It is in the way of the new time.
        self.notice = None;
        self.stale = true;
    }

    pub fn wheel_on_ladder(&mut self, y: f64) {
        self.ladder.notch -= y;
        let whole = self.ladder.notch.trunc();
        self.ladder.notch -= whole;
        self.turn_hands(whole as i64);
    }

    pub fn ladder_key(&mut self, code: u32) {
        match code {
            KEY_ESC | KEY_S => self.release(),
            KEY_ENTER | KEY_KEYPAD_ENTER => self.set_time(),
            KEY_G => self.raise_on_ladder(),
            KEY_LEFT => self.turn_hands(-1),
            KEY_RIGHT => self.turn_hands(1),
            KEY_UP => self.turn_hands(60),
            KEY_DOWN => self.turn_hands(-60),
            _ => {}
        }
    }

    fn set_time(&mut self) {
        if self.clock_busy() {
            return;
        }
        if self.ladder.synced == Some(true) {
            return self.notice(HELD);
        }
        if self.ladder.wound == 0 {
            return self.notice("That is the time already");
        }
        self.ladder.grip = None;
        self.ask_for_time(Wish::Move(SignedDuration::from_mins(self.ladder.wound)));
    }

    fn ask_for_time(&mut self, wish: Wish) {
        self.notice = None;
        self.ladder.asking = Some(Asking {
            wish,
            at: self
                .clock
                .moved(SignedDuration::from_mins(self.ladder.wound)),
            since: ticks::now(),
        });
        match &self.ladder.keeper {
            Some(keeper) => keeper.ask(wish),
            None => self.time_news(News::Failed(wish, Why::Nested)),
        }
    }
}

/// What the computer says.
impl App {
    fn look_at_plug(&mut self) {
        self.ladder.looked = Some(ticks::now());
        if let Some(keeper) = &self.ladder.keeper {
            keeper.look();
        }
    }

    /// See to it that the plug is as it should be. This goes by the clock, as there may be
    /// no pictures.
    pub fn mind_plug(&mut self) {
        let due = |since: Instant| ticks::since(since) >= LOOKS;
        if self.on_ladder() && !self.outside() && self.ladder.looked.is_none_or(due) {
            self.look_at_plug();
        }
    }

    /// You came into a room, with a clock and a plug in it.
    pub fn arrive_at_clock(&mut self) {
        self.leave_ladder();
        self.look_at_plug();
    }

    pub fn time_news(&mut self, news: News) {
        match news {
            News::Synced(synced) => {
                let was = std::mem::replace(&mut self.ladder.synced, synced);
                if was == synced {
                    return;
                }
                tracing::info!("network time: {synced:?}");
                if was.is_none() {
                    // It was not there before.
                    self.ladder.plug = if synced == Some(false) { 1.0 } else { 0.0 };
                } else if synced.is_some() {
                    self.plays_at_clock(Noise::Plug);
                }
                // What you hold is not as you took it.
                self.ladder.grip = None;
                if synced == Some(true) && self.ladder.asking.is_none() {
                    self.unwind();
                }
            }
            News::Done { wish, lasts } => {
                tracing::info!(lasts, "the computer's time: did {wish:?}");
                self.ladder.asking = None;
                let text = match wish {
                    Wish::Move(by) => {
                        self.ladder.wound = 0;
                        self.clock.shift(by);
                        self.plays_at_clock(Noise::Tick);
                        format!("It is {}", self.clock.written("%a %-d %b %H:%M"))
                    }
                    Wish::Sync(true) if lasts => "Network time is on".into(),
                    Wish::Sync(true) => "Network time is on until you restart".into(),
                    Wish::Sync(false) if lasts => "Network time is off. The hands are yours".into(),
                    Wish::Sync(false) => "Network time is off until you restart".into(),
                };
                self.tell_of_time(text);
            }
            News::Failed(wish, why) => {
                tracing::info!("the computer's time: no {wish:?}, {why:?}");
                if let Wish::Move(_) = wish
                    && !self.outside()
                {
                    self.ladder.whirl = Some(Whirl::new(self.dial(), true));
                    self.plays_at_clock(Noise::Whirl);
                    if self.at_clock() {
                        // Off with your hand. In a window that you hold up it is the mouse.
                        self.cursor = (self.cursor + vec2(0.12, 0.16)).min(Vec2::ONE);
                    }
                }
                self.ladder.asking = None;
                self.ladder.wound = 0;
                self.tell_of_time(why.words(wish).into());
            }
        }
        self.stale = true;
    }

    fn tell_of_time(&mut self, text: String) {
        if self.outside() {
            self.ladder.untold.push(text);
        } else {
            self.notice_for(text, TOLD);
        }
    }

    fn plays_at_clock(&self, noise: Noise) {
        if self.room.is_roof() {
            return;
        }
        let away = self.camera.at.distance(self.room.clock().centre);
        self.sounds.play_from(noise, away);
    }
}

/// How it looks.
impl App {
    /// What the clock shows but for its own movements.
    fn shown_time(&self) -> ZonedDateTime {
        match &self.ladder.asking {
            Some(asking) => self.clock.since(&asking.at, asking.since),
            None => self
                .clock
                .moved(SignedDuration::from_mins(self.ladder.wound)),
        }
    }

    /// Where the hands of the clock on the wall are.
    pub fn dial(&self) -> Dial {
        let strain = match &self.ladder.grip {
            Some(Grip::Stuck(turning)) => turning.strain(),
            _ => 0.0,
        };
        let to = Dial::at(minutes(&self.shown_time()) + strain);
        self.ladder.whirl.as_ref().map_or(to, |w| w.dial(to))
    }

    /// Where the plug belongs.
    fn plug_goes(&self) -> f32 {
        match (&self.ladder.asking, self.ladder.synced) {
            (Some(asking), Some(on)) if asking.wish == Wish::Sync(!on) => {
                if on {
                    PULLED
                } else {
                    PUSHED
                }
            }
            (_, Some(false)) => 1.0,
            _ => 0.0,
        }
    }

    /// Move it all on by `dt` seconds.
    pub fn work_ladder(&mut self, dt: f32) {
        if self.on_ladder() && self.focus.on() != Some(&Subject::Ladder) && !self.raised() {
            // Something else has you now.
            self.step_off();
        }
        let clock = self.room.clock();
        let dozing = self.doze.nodding_for().map(|time| time - (NODDING - SWAY));
        let here = self.focus.on() == Some(&Subject::Ladder);
        if let Some(up) = &mut self.ladder.up {
            let climbs = up.time < UP;
            up.time += dt;
            if climbs {
                let time = up.time;
                self.camera = climbing(&clock, &up.from, time / UP);
                if rungs().iter().any(|rung| passed(time, dt, rung * UP)) {
                    self.sounds.play(Noise::Step);
                }
            } else if here {
                self.camera = match dozing {
                    Some(time) if time > 0.0 => swaying(&clock, time),
                    _ => top(&clock),
                };
            }
        }
        let (to, by) = if self.on_ladder() {
            (1.0, dt / SET)
        } else {
            (0.0, dt / DOWN)
        };
        let goes = self.plug_goes();
        let on = self.ladder.synced == Some(true);
        let ladder = &mut self.ladder;
        ladder.set = towards(ladder.set, to, by);
        ladder.plug = match &ladder.grip {
            // It gives a little, and goes as far as the socket.
            Some(Grip::Plug { by, .. }) if on => (-by / 0.07).clamp(0.0, PULLED),
            Some(Grip::Plug { by, .. }) => 1.0 - (by / 0.07).clamp(0.0, 1.0 - PUSHED),
            _ => towards(ladder.plug, goes, dt / PLUGS),
        };
        ladder.whirl.take_if(|whirl| whirl.advance(dt));
        let dial = self.dial();
        let ladder = &mut self.ladder;
        let jumped = ladder.seen.filter(|seen| seen.off(&dial));
        if ladder.grip.is_none() && ladder.whirl.is_none() {
            // Somebody else set it, or the network did. Or you, with a key.
            ladder.whirl = jumped.map(|seen| Whirl::new(seen, false));
        }
        self.ladder.seen = Some(self.dial());
    }

    pub fn ladder_moving(&self) -> bool {
        let ladder = &self.ladder;
        let climbs = ladder.up.as_ref().is_some_and(|up| up.time < UP);
        let set = if ladder.up.is_some() { 1.0 } else { 0.0 };
        let plugs = ladder.grip.is_none() && ladder.plug != self.plug_goes();
        climbs || ladder.set != set || ladder.whirl.is_some() || plugs
    }

    pub fn ladder_hint(&self) -> Option<String> {
        if !self.at_clock() {
            return None;
        }
        Some(
            if self.ladder.asking.is_some() && self.in_hand().is_some() {
                "Asking the computer. Right-click to use what you hold".into()
            } else if self.ladder.asking.is_some() {
                "Asking the computer".into()
            } else if self.ladder.synced == Some(true) {
                "Network time is on. Pull the plug to set the clock yourself".into()
            } else if self.ladder.wound != 0 {
                let to = self.shown_time().strftime("%a %-d %b %H:%M").to_string();
                format!("Click the red middle to make it {to}")
            } else {
                "Turn the hands. Esc to climb down".into()
            },
        )
    }

    /// What moves of the clock on this room's wall, and its cable.
    pub fn clock_on_wall(&self, contents: &mut Contents, room: &Room) {
        cozy::hands(&mut contents.props, room, self.dial());
        if let Some(on) = self.ladder.synced {
            let (m, plug) = (&mut contents.props, self.ladder.plug);
            draw::cable(m, &mut contents.shining, &room.clock(), plug, on);
        }
    }

    /// The same in here, and the ladder with you on it, unless this is a `photo`.
    pub fn clock_contents(&self, contents: &mut Contents, photo: bool) {
        if self.room.is_roof() {
            return;
        }
        self.clock_on_wall(contents, &self.room);
        if photo {
            return;
        }
        let clock = self.room.clock();
        if self.ladder.set > 0.0 {
            draw::ladder(&mut contents.props, &Shape::new(&clock, self.ladder.set));
        }
        if !self.at_clock() || self.doze.nodding_for().is_some() {
            return;
        }
        let asking = self.ladder.asking.as_ref().map(|asking| asking.wish);
        // It stays on what the computer is asked about.
        let at = match asking {
            Some(Wish::Move(_)) => Some(Vec2::ZERO),
            Some(Wish::Sync(_)) => Some(rules::plug_tip(self.ladder.plug) - vec2(0.04, 0.0)),
            None => self.fingertips(),
        };
        if let Some(at) = at {
            let holds = self.ladder.grip.is_some() || matches!(asking, Some(Wish::Sync(_)));
            let at = at.clamp(vec2(-0.5, -0.4), vec2(SOCKET + 0.4, 0.3));
            draw::glove(&mut contents.props, &clock, &self.camera, at, holds);
        }
    }
}
