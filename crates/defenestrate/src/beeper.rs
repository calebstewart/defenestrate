//! The beeper on your belt, where the apps' notifications come in.
//!
//! It never takes the keyboard by itself: you lift it to read. On the porch it
//! only collects, and neither shows nor sounds.

use crate::{
    app::{App, Id, Subject},
    backend::tty::userbus::{Answer, Claim, Claimed},
    bus::{Bus, NOWHERE, Which},
    launcher::{app_id, descends},
    notify::{DEFAULT, News, Origin, Reason, Service},
    render::{Contents, beeper as draw, rolodex::Face},
    sound::Noise,
    ticks,
    windows::{AppWindow, Spot},
};
use anyhow::{Result, anyhow};
use defenestrate_world::{
    beeper::{
        ALL_LINES, Beeper, Button, Choice, LIGHT, Message, Pressed, SCREEN, Space, THING, TIP,
        button_at, top,
    },
    belt::{HIDDEN, Sight, belt_dot, towards},
    camera::{Camera, EYE},
    hands::Item,
    room::{Place, Quad, Room},
    travel::{Journey, Trip},
};
use glam::{Vec2, vec2};
use smithay::reexports::calloop::{
    LoopHandle,
    channel::{self, Event},
};
use std::{
    collections::HashMap,
    process::Command,
    time::{Duration, Instant},
};

const KEY_ESC: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const KEY_TAB: u32 = 15;
pub const KEY_R: u32 = 19;
const KEY_ENTER: u32 = 28;
const KEY_KEYPAD_ENTER: u32 = 96;
const KEY_UP: u32 = 103;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_DOWN: u32 = 108;
const KEY_DELETE: u32 = 111;

/// Seconds to lift it in front of you, or to put it back.
const LIFT: f32 = 0.25;
/// How long a button stays down.
const PUSH: Duration = Duration::from_millis(120);
/// How long an app has to say which of its windows it means.
const PATIENCE: Duration = Duration::from_secs(1);
/// How far from a window you stand to look at it, in metres.
const LOOK: f32 = 1.5;
/// How much room there is between it and what you type in, in pixels to a dot.
const AIR: f32 = 16.0;

/// What there is to talk to apps with.
pub struct Line {
    pub which: Which,
    /// These end when this does.
    _bus: Option<Bus>,
    _claimed: Option<Claimed>,
    /// What you should know about it.
    notice: Option<String>,
    address: Option<String>,
    service: Option<Service>,
}

impl Line {
    /// Before any app starts, as they look for it only then. A session has a `claim` to
    /// your bus, and `socket` is where our display is. If we cannot make a bus, it is to
    /// be the one from `otherwise`.
    pub fn open(
        which: Which,
        claim: Option<Claim>,
        otherwise: Which,
        socket: &str,
        events: &LoopHandle<'static, App>,
    ) -> Result<Line> {
        let mut line = Line {
            which,
            _bus: None,
            _claimed: None,
            notice: None,
            address: None,
            service: None,
        };
        if let (Which::User, Some(claim)) = (which, claim) {
            match claim.make(socket) {
                Ok(Answer::Yes(claimed)) => {
                    line.share(claimed, socket, events)?;
                    return Ok(line);
                }
                Ok(Answer::Taken) => {
                    tracing::info!("another desktop of yours has the bus");
                    line.notice = Some(
                        "Your other desktop has the bus. No portals or keyring in here".into(),
                    );
                }
                Err(error) => {
                    tracing::warn!("apps get a bus of their own: {error:#}");
                    line.notice =
                        Some("Your bus does not answer. No portals or keyring in here".into());
                }
            }
            line.which = Which::Own;
        }
        if line.which != Which::Own {
            return Ok(line);
        }
        let bus = match Bus::start() {
            Ok(bus) => bus,
            Err(error) => {
                tracing::warn!("apps cannot reach the beeper: {error:#}");
                line.which = otherwise;
                return Ok(line);
            }
        };
        line.listen(&bus.address, events)?;
        line.address = Some(bus.address.clone());
        line._bus = Some(bus);
        Ok(line)
    }

    /// Put the beeper on your own bus.
    fn share(
        &mut self,
        mut claimed: Claimed,
        socket: &str,
        events: &LoopHandle<'static, App>,
    ) -> Result<()> {
        // First, or the bus could start something else for notifications.
        self.listen(&claimed.address, events)?;
        if let Some(rival) = self.service.as_ref().and_then(|s| s.rival.as_ref()) {
            tracing::info!("{rival} has the notifications, and we are next");
            self.notice = Some(format!("{rival} shows the notifications"));
        }
        if let Err(error) = claimed.open(socket) {
            tracing::warn!("portals may not work: {error:#}");
        }
        self.address = Some(claimed.address.clone());
        self._claimed = Some(claimed);
        Ok(())
    }

    fn listen(&mut self, address: &str, events: &LoopHandle<'static, App>) -> Result<()> {
        let (news, inbox) = channel::channel();
        match Service::start(address, news) {
            Ok(service) => self.service = Some(service),
            Err(error) => tracing::warn!("the beeper hears nothing: {error}"),
        }
        events
            .insert_source(inbox, |event, _, app| {
                if let Event::Msg(news) = event {
                    app.news(news);
                }
            })
            .map_err(|e| anyhow!("event loop: {}", e.error))?;
        Ok(())
    }

    /// Your own bus, if it is ours to use.
    pub fn users_bus(&self) -> Option<&str> {
        self._claimed
            .as_ref()
            .map(|claimed| claimed.address.as_str())
    }

    /// Show a program which bus to use.
    pub fn connect(&self, command: &mut Command) {
        const NAME: &str = "DBUS_SESSION_BUS_ADDRESS";
        match (self.which, &self.address) {
            (_, Some(address)) => command.env(NAME, address),
            (Which::None, _) => command.env(NAME, NOWHERE),
            _ => command,
        };
    }
}

/// You want to see the window of an app that has several, and it has yet to say
/// which.
struct Errand {
    token: String,
    choice: Choice,
    /// The best guess.
    window: Id,
    until: Instant,
}

pub struct Belt {
    beeper: Beeper,
    line: Line,
    timers: LoopHandle<'static, App>,
    origins: HashMap<u32, Origin>,
    /// How far up it is on your belt, and how far lifted, from 0 to 1.
    level: f32,
    up: f32,
    /// What its screen said last, and whether its light was on.
    lines: [String; 4],
    lit: bool,
    pushed: Option<(Button, Instant)>,
    /// The part of a notch that the wheel has turned.
    wheel: f64,
    errand: Option<Errand>,
    /// The number of the last message that came from no app.
    made_up: u32,
}

impl Belt {
    /// Your own bus, if it is ours to use.
    pub fn users_bus(&self) -> Option<&str> {
        self.line.users_bus()
    }

    pub fn new(line: Line, timers: LoopHandle<'static, App>) -> Belt {
        Belt {
            beeper: Beeper::default(),
            line,
            timers,
            origins: HashMap::new(),
            level: HIDDEN,
            up: 0.0,
            lines: Default::default(),
            lit: false,
            pushed: None,
            wheel: 0.0,
            errand: None,
            made_up: u32::MAX,
        }
    }

    /// What you should know about the bus, once.
    pub fn about_bus(&mut self) -> Option<String> {
        self.line.notice.take()
    }

    pub fn connect(&self, command: &mut Command) {
        self.line.connect(command);
    }

    /// Have the messages on this bus.
    #[cfg(test)]
    pub fn answer_on(&mut self, address: &str) {
        self.line.listen(address, &self.timers.clone()).unwrap();
        assert!(self.line.service.is_some(), "nobody answers on {address}");
    }

    /// Whether its app waits for nothing any more.
    #[cfg(test)]
    pub fn is_over(&self, id: u32) -> bool {
        self.beeper.message(id).is_some_and(|message| message.over)
    }

    fn close(&mut self, id: u32, why: Reason) {
        if let Some(service) = &self.line.service {
            service.close(id, why);
        }
        if self.beeper.message(id).is_none() {
            self.origins.remove(&id);
        }
    }
}

/// What comes in.
impl App {
    fn news(&mut self, news: News) {
        match news {
            News::Message {
                message,
                origin,
                lasts,
                quiet,
            } => self.message(*message, origin, lasts, quiet),
            News::Withdrawn(id) => self.take_back(id),
            News::Left(ids) => {
                for id in ids {
                    self.belt.beeper.end(id);
                }
                self.repaint();
            }
        }
    }

    /// The next picture may be different, unless nobody may see that.
    pub fn repaint(&mut self) {
        if !self.outside() {
            self.stale = true;
        }
    }

    /// A message from nobody, to see what it looks like.
    pub fn pretend(&mut self, message: Message) {
        self.beep(message, true);
    }

    /// A message that came over no bus, and from no window. Returns its number.
    pub fn beep(&mut self, message: Message, quiet: bool) -> u32 {
        self.belt.made_up -= 1;
        let id = self.belt.made_up;
        self.message(Message { id, ..message }, Origin::default(), None, quiet);
        id
    }

    /// Read `new` instead, if you are reading `old`.
    pub fn turn_message(&mut self, old: u32, new: u32) {
        self.belt.beeper.turn(old, new);
    }

    /// This one no longer matters.
    pub fn take_back(&mut self, id: u32) {
        self.belt.beeper.remove(id);
        self.belt.origins.remove(&id);
        self.repaint();
    }

    fn message(&mut self, message: Message, origin: Origin, lasts: Option<Duration>, quiet: bool) {
        let (now, id) = (self.time(), message.id);
        let message = Message {
            time: self.clock.written("%H:%M"),
            expires: lasts.map(|lasts| now + lasts),
            ..message
        };
        self.belt.origins.insert(id, origin);
        let seen = !self.outside();
        let (dropped, shakes) = self.belt.beeper.receive(message, now, seen);
        for id in dropped {
            self.belt.close(id, Reason::Dropped);
        }
        if shakes && !quiet {
            self.sounds.play(Noise::Beep);
        }
        if shakes {
            self.miss_message();
        }
        if shakes && self.walking() && self.notice.is_none() {
            self.notice_for("R to read", Duration::from_secs(4));
        }
        if let Some(lasts) = lasts {
            // If it is replaced meanwhile, this finds nothing to do.
            let soon = lasts + Duration::from_millis(1);
            let set = ticks::after(&self.belt.timers, soon, |app| {
                app.expire();
                None
            });
            if let Err(error) = set {
                tracing::warn!("a notification will not expire: {error}");
            }
        }
        self.repaint();
    }

    pub fn messages(&self) -> usize {
        self.belt.beeper.count()
    }

    fn expire(&mut self) {
        let now = self.time();
        for id in self.belt.beeper.expire(now) {
            self.belt.close(id, Reason::Expired);
        }
        self.repaint();
    }

    /// You are back from the porch.
    pub fn check_beeper(&mut self) {
        self.belt.level = HIDDEN;
        let now = self.time();
        if self.belt.beeper.back(now) {
            self.sounds.play(Noise::Beep);
            self.miss_message();
        }
    }
}

/// Holding it up.
impl App {
    /// It comes up for what came while a window filled the screen.
    pub fn raise_beeper(&mut self) {
        let now = self.time();
        self.belt.beeper.raise(now);
    }

    /// You see it again, after you did not since then.
    pub fn beeper_again(&mut self, since: Duration) {
        let now = self.time();
        self.belt.level = HIDDEN;
        self.belt.beeper.seen_again(since, now);
    }

    pub fn lift_beeper(&mut self) {
        self.belt.beeper.open();
        self.belt.wheel = 0.0;
        self.focus.stand(Subject::Beeper);
        self.cursor = vec2(0.5, 0.5);
        self.notice = None;
        if self.belt.beeper.open_message().is_some() {
            let hint = "Enter reads on, Delete deletes, Esc puts it away";
            self.notice_for(hint, Duration::from_secs(4));
        }
        self.stale = true;
    }

    /// Whatever else you turn to, you no longer read.
    pub fn drop_beeper(&mut self) {
        if !self.belt.beeper.is_open() {
            return;
        }
        // It was about the keys.
        self.notice = None;
        self.belt.beeper.close();
        // On the way out that has to wait until you are back.
        let now = self.time();
        if !self.outside() && self.belt.beeper.insist(now) {
            self.sounds.play(Noise::Beep);
        }
    }

    pub fn beeper_key(&mut self, code: u32) {
        let button = match code {
            KEY_ESC | KEY_R | KEY_TAB => return self.release(),
            KEY_ENTER | KEY_KEYPAD_ENTER => Button::Green,
            KEY_DELETE | KEY_BACKSPACE => Button::Red,
            KEY_UP => Button::Up,
            KEY_DOWN => Button::Down,
            KEY_LEFT => Button::Left,
            KEY_RIGHT => Button::Right,
            _ => return,
        };
        self.push(button);
    }

    pub fn beeper_wheel(&mut self, y: f64) {
        self.belt.wheel += y;
        while self.belt.wheel.abs() >= 1.0 {
            let by = self.belt.wheel.signum();
            self.belt.wheel -= by;
            self.push(if by > 0.0 { Button::Down } else { Button::Up });
        }
    }

    pub fn click_beeper(&mut self) {
        let sight = self.lifted_beeper();
        let at = sight.dot_at(self.cursor * self.view_size());
        if let Some(button) = button_at(at) {
            self.push(button);
        } else if at.cmplt(Vec2::ZERO).any() || at.cmpgt(defenestrate_world::beeper::SIZE).any() {
            self.release();
        }
    }

    fn push(&mut self, button: Button) {
        self.sounds.play(Noise::Button);
        self.belt.pushed = Some((button, ticks::now()));
        let choices = self.choices();
        match self.belt.beeper.press(button, &choices) {
            Pressed::Nothing => {}
            Pressed::Deleted(id) => self.belt.close(id, Reason::Dismissed),
            Pressed::Chose(id, choice) => self.act_on(id, choice),
            Pressed::Done => self.release(),
        }
        self.stale = true;
    }

    /// What you can do about the message in front of you.
    fn choices(&self) -> Vec<Choice> {
        let Some(message) = self.belt.beeper.open_message() else {
            return Vec::new();
        };
        let mut all = Vec::new();
        if !message.over {
            all.extend((0..message.actions.len()).map(Choice::App));
        }
        let window = self.sender_windows(message).first().copied();
        match window.and_then(|id| self.window(id)) {
            Some(window) if matches!(window.spot, Spot::Wall(_) | Spot::Display(_)) => {
                all.extend([Choice::Go, Choice::Fetch]);
            }
            Some(window) => {
                let item = match window.spot {
                    Spot::Tablet => Item::Tablet,
                    _ => Item::Window(window.id),
                };
                if self.hands.held() != item {
                    all.push(Choice::Fetch);
                }
            }
            None if !message.over && message.default.is_some() => all.push(Choice::Open),
            None => {}
        }
        all
    }

    /// The windows that a message may come from, the likeliest first. Only the
    /// best kind of evidence there is counts.
    fn sender_windows(&self, message: &Message) -> Vec<Id> {
        let Some(origin) = self.belt.origins.get(&message.id) else {
            return Vec::new();
        };
        let whole = |w: &&AppWindow| !matches!(w.spot, Spot::Over(_)) && w.thrown.is_none();
        let windows: Vec<&AppWindow> = self.windows.iter().filter(whole).collect();
        let sorted = |mut found: Vec<&AppWindow>| -> Vec<Id> {
            found.sort_by_key(|w| std::cmp::Reverse(w.used));
            found.iter().map(|w| w.id).collect()
        };
        let which = |matches: &dyn Fn(&AppWindow) -> bool| {
            let found = windows.iter().copied().filter(|w| matches(w)).collect();
            sorted(found)
        };
        // Its own, or that of what started it: a terminal, say.
        for pid in &origin.pids {
            let found = which(&|w| w.pid == Some(*pid));
            if !found.is_empty() {
                return found;
            }
        }
        // Or it started one that has. Its number may be another's once it ends.
        if let Some(pid) = origin.pids.first().filter(|_| !message.over) {
            let found = which(&|w| w.pid.is_some_and(|own| descends(own, *pid)));
            if !found.is_empty() {
                return found;
            }
        }
        let Some(entry) = &origin.entry else {
            return Vec::new();
        };
        which(&|w| app_id(w).is_some_and(|id| id.eq_ignore_ascii_case(entry)))
    }

    fn act_on(&mut self, id: u32, choice: Choice) {
        let Some(message) = self.belt.beeper.message(id).cloned() else {
            return;
        };
        let windows = self.sender_windows(&message);
        let key = match &choice {
            Choice::App(index) => message.actions.get(*index).map(|a| a.key.as_str()),
            _ => message.default.as_deref().map(|_| DEFAULT),
        };
        let key = key.filter(|_| !message.over);
        let token = self.protocols.token();
        if let (Some(key), Some(service)) = (key, &self.belt.line.service) {
            service.invoke(id, key, &token);
            if !message.resident {
                self.belt.close(id, Reason::Dismissed);
                self.belt.beeper.end(id);
            }
        }
        self.release();
        match (choice, windows.first()) {
            (Choice::Go | Choice::Fetch, None) => {
                self.protocols.forget(&token);
                self.notice("That window is gone");
            }
            // The app may know better which one it is about.
            (choice @ (Choice::Go | Choice::Fetch), Some(window))
                if windows.len() > 1 && key.is_some() =>
            {
                self.belt.errand = Some(Errand {
                    token,
                    choice,
                    window: *window,
                    until: ticks::now() + PATIENCE,
                });
            }
            (choice @ (Choice::Go | Choice::Fetch), Some(window)) => {
                self.protocols.forget(&token);
                self.see(*window, choice);
            }
            (Choice::App(_) | Choice::Open, _) => {
                // If it opens a window, you asked for that.
                let origin = self.belt.origins.get(&id);
                match origin.and_then(|origin| origin.pids.first().copied()) {
                    Some(pid) => self.expect(pid, token),
                    None => self.protocols.forget(&token),
                }
            }
        }
    }

    /// An app shows the token it got for a window you want to see. False if it
    /// is about something else.
    pub fn runs_errand(&mut self, token: &str, window: Id) -> bool {
        let errand = self.belt.errand.take_if(|errand| errand.token == token);
        let Some(errand) = errand else {
            return false;
        };
        self.protocols.forget(&errand.token);
        self.see(window, errand.choice);
        true
    }

    /// Have this window in your hands, or go to it.
    fn see(&mut self, id: Id, choice: Choice) {
        if self.outside() || self.ending() || self.trip.is_some() || self.focus.on().is_some() {
            // You have found something else to do.
            return;
        }
        let Some(window) = self.window(id) else {
            self.notice("That window is gone");
            return;
        };
        let window = self.root(window);
        let (id, room) = (window.id, window.room.clone());
        match window.spot {
            Spot::Tablet => self.take(Item::Tablet),
            Spot::Wall(slot) if choice == Choice::Go => match self.look_into(&room) {
                Ok(there) => {
                    let landing = before_spot(&there, slot);
                    self.land(there, landing);
                }
                Err(why) => self.notice(why),
            },
            Spot::Display(id) if choice == Choice::Go => match self.look_into(&room) {
                Ok(there) => {
                    let screen = self.displays.place(id);
                    let home = there.home.as_ref();
                    let landing = home.zip(screen).map(|(home, at)| home.behind_chair(&at));
                    if let Some(landing) = landing {
                        self.land(there, landing);
                    }
                }
                Err(why) => self.notice(why),
            },
            _ => {
                let here = self.room.id.clone();
                let family: Vec<Id> = (self.windows.iter())
                    .filter(|w| self.root(w).id == id)
                    .map(|w| w.id)
                    .collect();
                for window in &mut self.windows {
                    if family.contains(&window.id) {
                        window.room = here.clone();
                        window.changed = true;
                        window.seen = true;
                    }
                }
                self.hand_over(id);
                self.close_ranks();
            }
        }
    }

    /// Be in `room`, with this view.
    pub fn land(&mut self, room: Room, landing: Camera) {
        // On the spot, but not in mid-air.
        let here = if self.hop.in_air() {
            self.camera.landed()
        } else {
            self.camera
        };
        if room.id != self.room.id {
            self.remember(here);
        }
        let mut trip = Trip::towards(&self.camera, here, room);
        trip.landing = Some(landing);
        self.trip = Some(Journey::Walk(trip));
        self.stale = true;
    }
}

/// The view of one of a room's spots, from close by.
fn before_spot(room: &Room, slot: usize) -> Camera {
    let place: Place = room.slots[slot % room.slots.len()];
    let mut at = place.centre + place.normal() * LOOK;
    at.y = EYE;
    let mut landing = Camera {
        at,
        yaw: (-place.angle).rem_euclid(std::f32::consts::TAU),
        pitch: 0.0,
    };
    landing.settle(room);
    landing
}

/// How it looks.
impl App {
    fn beeper_space(&self) -> Space {
        let looking = self.looking_through().is_some();
        if self.ending() || self.asleep() || self.outside() || looking {
            return Space::None;
        }
        match self.focus.on() {
            None => Space::Full,
            Some(Subject::Beeper) => Space::None,
            Some(Subject::Window(_)) if self.filling().is_some() => Space::Covered,
            Some(Subject::Window(_)) => {
                let view = self.view_size();
                let dot = belt_dot(view);
                let below = self.below_window();
                let fits = |level: f32| {
                    let high = (level * dot + AIR) * 1280.0 / view.x;
                    below.is_none_or(|(_, below)| below > high)
                };
                if fits(ALL_LINES) {
                    Space::Beside
                } else if fits(TIP + LIGHT) {
                    Space::Low
                } else {
                    Space::Tight
                }
            }
            Some(_) => Space::Half,
        }
    }

    fn beeper_level(&self) -> f32 {
        // One beeper at a time.
        if self.belt.up > 0.0 {
            return HIDDEN;
        }
        self.belt.beeper.level(self.time(), self.beeper_space())
    }

    fn lifted_beeper(&self) -> Sight {
        Sight::lifted(&self.camera, self.view_size(), &THING, self.belt.up)
    }

    /// Move it on by `dt` seconds.
    pub fn work_beeper(&mut self, dt: f32) {
        if let Some(errand) = (self.belt.errand).take_if(|e| ticks::now() >= e.until) {
            self.protocols.forget(&errand.token);
            self.see(errand.window, errand.choice);
        }
        let (now, open) = (self.time(), self.belt.beeper.is_open());
        let to = self.beeper_level();
        if to > TIP {
            self.belt.lines = self.belt.beeper.arrival(self.beeper_space());
        }
        // Out of the way faster if you are waiting for it.
        let hurry = if open { 2.0 } else { 1.0 };
        self.belt.level = towards(self.belt.level, to, dt * hurry);
        if self.belt.level <= HIDDEN || self.belt.up > 0.0 {
            let by = if open { dt } else { -dt } / LIFT;
            self.belt.up = (self.belt.up + by).clamp(0.0, 1.0);
            if open {
                self.belt.lines = self.belt.beeper.page(&self.choices());
            }
        }
        self.belt.pushed.take_if(|(_, at)| ticks::since(*at) > PUSH);
        self.belt.lit = self.belt.beeper.light(now);
    }

    pub fn beeping(&self) -> bool {
        let (belt, now) = (&self.belt, self.time());
        let open = belt.beeper.is_open();
        let lifting = if open { belt.up < 1.0 } else { belt.up > 0.0 };
        let shown = open || belt.level > HIDDEN;
        lifting
            || belt.level != self.beeper_level()
            || belt.pushed.is_some()
            || belt.errand.is_some()
            || (shown && belt.beeper.shaken(now).is_some())
            || (shown && belt.lit != belt.beeper.light(now))
    }

    /// How much of the picture the things on your belt take up from below, in pixels,
    /// so that captions can stay clear of them. The beeper's light counts too. On the
    /// porch there is only the Walkman.
    pub fn above_belt(&self) -> f32 {
        let beeper = if self.outside() {
            HIDDEN
        } else {
            self.belt.level + LIGHT
        };
        let highest = beeper.max(self.walkman.level());
        highest.max(0.0) * belt_dot(self.view_size())
    }

    pub fn beeper_contents(&self, contents: &mut Contents) {
        let belt = &self.belt;
        let sight = if belt.up > 0.0 {
            self.lifted_beeper()
        } else if belt.level > HIDDEN {
            let shaken = belt.beeper.shaken(self.time()).unwrap_or_default();
            Sight::belt(&self.camera, self.view_size(), &THING, belt.level, shaken)
        } else {
            return;
        };
        let pushed = belt.pushed.map(|(button, _)| button);
        let battery = self.battery.charge;
        let props = &mut contents.props;
        draw::body(props, &sight, belt.lit, pushed, battery.is_some());
        let time = vec![self.clock.line()];
        for ((from, size), glass, lines, battery) in [
            (SCREEN, draw::Glass::Screen, belt.lines.to_vec(), None),
            (top(battery.is_some()), draw::Glass::Top, time, battery),
        ] {
            let at = |x: f32, y: f32| sight.point(from + size * vec2(x, y), draw::ON_GLASS);
            let quad = Quad {
                centre: at(0.5, 0.5),
                across: at(1.0, 0.5) - at(0.0, 0.5),
                down: at(0.5, 1.0) - at(0.5, 0.0),
            };
            let lines = draw::Lines {
                glass,
                lines,
                battery,
                dot: sight.dot as u8,
            };
            contents.faces.push((quad, Face::Beeper(lines)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::reexports::calloop::EventLoop;

    /// With the real bus, as far as an app's first look at it.
    #[test]
    fn apps_find_the_beeper_on_a_bus_of_their_own() {
        let events = EventLoop::<App>::try_new().unwrap();
        let line = Line::open(Which::Own, None, Which::None, "", &events.handle()).unwrap();
        let must = std::env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_some();
        if line.which == Which::None && !must {
            // Elsewhere than in `nix develop` there may be no dbus-daemon.
            return;
        }
        let mut command = Command::new("app");
        line.connect(&mut command);
        let (name, address) = command.get_envs().next().unwrap();
        assert_eq!(name, "DBUS_SESSION_BUS_ADDRESS");
        let address = address.unwrap().to_str().unwrap();
        let has_name = zbus::block_on(async {
            let app = zbus::connection::Builder::address(address).build().await?;
            let bus = zbus::fdo::DBusProxy::new(&app).await?;
            let name = "org.freedesktop.Notifications".try_into()?;
            zbus::Result::Ok(bus.name_has_owner(name).await?)
        });
        assert!(has_name.unwrap());
    }
}
