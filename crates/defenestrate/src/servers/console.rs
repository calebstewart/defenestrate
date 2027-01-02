//! The console in each rack: its drawer, and the log of one server at a time.
//!
//! Nothing in here reads a log. Whoever tells us of the units does, for as long as the drawer
//! is out and not a moment longer.

use super::Servers;
use crate::{
    app::{App, Subject},
    render::{Contents, console as draw, console::Screen, rolodex::Face},
    sound::Noise,
};
use defenestrate_world::{
    camera::Camera,
    console::{Bar, Drawer, Level, Line, Log, OPENS, ROWS, When, pixels},
    front::writes,
    hall::{CONSOLE, Holds, Rack, Span},
    room::{Place, Quad},
    units::{Kind, Side, State, Unit, UnitId},
};
use glam::vec2;
use jiff::{SignedDuration, civil::DateTime};
use std::rc::Rc;

const KEY_ESC: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const KEY_ENTER: u32 = 28;
const KEY_SPACE: u32 = 57;
const KEY_KEYPAD_ENTER: u32 = 96;
const KEY_HOME: u32 = 102;
const KEY_UP: u32 = 103;
const KEY_PAGE_UP: u32 = 104;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_END: u32 = 107;
const KEY_DOWN: u32 = 108;
const KEY_PAGE_DOWN: u32 = 109;

/// So many rows for each notch of the wheel.
const NOTCH: isize = 3;
const PAGE: isize = ROWS as isize - 2;

/// What somebody has read for us.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    /// The newest lines, or none so far.
    New(Vec<Line>),
    /// Those right before the one at this place, and whether that is all.
    Older {
        before: String,
        lines: Vec<Line>,
        whole: bool,
    },
    Barred(Barred),
}

/// Why there is nothing to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Barred {
    /// Your account may not.
    NotAllowed,
    /// The program that does is not there.
    NoProgram,
    /// It has ended.
    Broken,
}

impl Barred {
    fn says(self) -> Vec<String> {
        let lines: &[&str] = match self {
            Barred::NotAllowed => &[
                "Your account may not read the log of the system",
                "Members of the group systemd-journal may",
            ],
            Barred::NoProgram => &["There is no journalctl to read the log with"],
            Barred::Broken => &["The log cannot be read", "End: try again"],
        };
        lines.iter().map(|line| (*line).to_owned()).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Word {
    Reading,
    Heard,
    Barred(Barred),
}

/// The one drawer that is not shut.
pub(super) struct Console {
    rack: Rack,
    /// Whose log it shows. It may be gone by now.
    unit: Unit,
    /// The server that you came from.
    back: Option<UnitId>,
    log: Log,
    word: Word,
    /// Which reading this is. What comes of earlier ones is ignored.
    round: u32,
    /// Somebody is at it.
    reads: bool,
    /// They look for older lines.
    asked: bool,
    /// How far it is out, from 0 to 1.
    pub(super) open: f32,
}

/// What else the mouse can be on while you are at a rack.
pub(super) enum Beside {
    Server(UnitId),
    Drawer(Rack),
}

impl Servers {
    /// Those in a rack that may have a log, from the top.
    fn with_logs(&self, rack: Rack) -> Vec<&Unit> {
        let slots = self.allot.in_rack(rack).into_iter();
        let units = slots.filter_map(|slot| match &slot.holds {
            Holds::Unit(id) => self.units.get(id),
            _ => None,
        });
        units.filter(|unit| writes(unit)).collect()
    }

    /// The one above or below this one's place.
    fn next_log(&self, rack: Rack, from: &UnitId, by: isize) -> Option<&Unit> {
        let is = |holds: &Holds| matches!(holds, Holds::Unit(id) | Holds::Left(id) if id == from);
        let slots = self.allot.in_rack(rack);
        let at = slots.iter().position(|slot| is(&slot.holds))?;
        let top = slots[at].span.top;
        let all = self.with_logs(rack);
        let place = |unit: &&&Unit| self.allot.slot_of(&unit.id).map(|slot| slot.span.top);
        if by < 0 {
            let mut above = all.iter().filter(|unit| place(unit) < Some(top));
            above.next_back().copied()
        } else {
            all.iter().find(|unit| place(unit) > Some(top)).copied()
        }
    }

    fn screen(&self, wide: u32) -> Option<Screen> {
        let console = self.console.as_ref()?;
        let Console { log, word, .. } = console;
        let unit = self.units.get(&console.unit.id);
        let state = match unit {
            Some(unit) => unit.state.words(unit.kind),
            None => "Gone",
        };
        let says = match word {
            _ if !log.is_empty() => Vec::new(),
            Word::Reading => vec!["Reading the log".into()],
            Word::Heard => vec![
                "It has written nothing so far".into(),
                "Once it does you see it here".into(),
            ],
            Word::Barred(barred) => barred.says(),
        };
        let lost = matches!(word, Word::Barred(Barred::Broken | Barred::NoProgram));
        let bar = match log.bar() {
            Bar::Follows if lost => Bar::Paused(0),
            bar => bar,
        };
        let sought = log.searched().map(|sought| format!("/{sought}"));
        let mut right = Vec::new();
        let left = match bar {
            Bar::Typing => {
                right.extend(["Enter: done", "Esc: clear"].map(String::from));
                sought.unwrap_or_default()
            }
            _ => {
                match sought {
                    Some(sought) => right.extend([sought, "n N: next".into()]),
                    None => right.push("/: search".into()),
                }
                match bar {
                    _ if lost => "NOT FOLLOWING".into(),
                    Bar::Paused(fresh) => {
                        right.push("End: follow".into());
                        match fresh {
                            0 => "PAUSED".into(),
                            fresh => format!("PAUSED, {fresh} new"),
                        }
                    }
                    _ => "FOLLOWING".into(),
                }
            }
        };
        let whose = match console.unit.id.side {
            Side::System => "",
            Side::Yours => " (yours)",
        };
        let demonstration = if self.made_up { "Demonstration   " } else { "" };
        Some(Screen {
            wide,
            name: format!("{}{whose}", console.unit.id.name),
            light: unit.and_then(|unit| unit.state.light()),
            state: format!("{demonstration}{state}   Rack {}", console.rack.name()),
            rows: log.rows(),
            says,
            bar,
            left,
            right: right.join("   "),
            slider: log
                .slider()
                .map(|slider| slider.map(|at| (at * 1000.0) as u16)),
        })
    }
}

impl App {
    pub fn at_console(&self) -> bool {
        self.focus.on() == Some(&Subject::Console)
    }

    /// Where the drawer of a rack is, shut.
    fn drawer_slot(&self, rack: Rack) -> Option<Place> {
        let span = Span {
            top: CONSOLE,
            high: 1,
        };
        Some(self.room.hall.as_ref()?.place(rack, span))
    }

    fn facing_console(&self, rack: Rack) -> Option<Camera> {
        let screen = Drawer::screen(&self.drawer_slot(rack)?);
        Some(self.facing_place(screen, pixels(self.view_size()), 1.0))
    }

    /// Pull out the drawer of its rack, and show its log.
    pub(super) fn open_console(&mut self, id: &UnitId, back: Option<UnitId>) {
        let servers = &self.servers;
        let (Some(slot), Some(unit)) = (servers.allot.slot_of(id), servers.units.get(id)) else {
            return;
        };
        let (rack, unit) = (slot.rack, unit.clone());
        let Some(view) = self.facing_console(rack) else {
            return;
        };
        let was = servers.console.as_ref();
        let open = was.filter(|was| was.rack == rack).map_or(0.0, |it| it.open);
        self.focus.snap(Subject::Console, &self.camera, view);
        self.servers.console = Some(Console {
            rack,
            unit,
            back,
            log: Log::default(),
            word: Word::Reading,
            round: 0,
            reads: false,
            asked: false,
            open,
        });
        self.cursor = vec2(0.5, 0.5);
        self.notice = None;
        self.sounds.play(Noise::DrawerOpen);
        self.read_log();
    }

    /// The one that it showed last, or the first in the rack.
    pub fn pull_drawer(&mut self, rack: Rack) {
        let back = self.servers.front.as_ref().map(|front| front.id.clone());
        let servers = &self.servers;
        let all = servers.with_logs(rack);
        let last = servers.last_logs.get(&rack);
        let unit = all.iter().find(|unit| Some(&unit.id) == last);
        match unit.or(all.first()).map(|unit| unit.id.clone()) {
            Some(id) => self.open_console(&id, back),
            None => {
                self.sounds.play(Noise::Refused);
                self.notice("No server in this rack has a log");
            }
        }
    }

    /// Have the log read from its end, and followed.
    fn read_log(&mut self) {
        let now = self.clock.now();
        let servers = &mut self.servers;
        let Some(console) = &mut servers.console else {
            return;
        };
        servers.round = servers.round.wrapping_add(1);
        console.round = servers.round;
        console.log = Log::default();
        console.asked = false;
        console.word = Word::Reading;
        servers
            .last_logs
            .insert(console.rack, console.unit.id.clone());
        match &servers.watcher {
            Some(watcher) => {
                console.reads = true;
                watcher.read(&console.unit, console.round, now);
            }
            None => console.word = Word::Barred(Barred::Broken),
        }
        self.stale = true;
    }

    pub(super) fn log_news(&mut self, round: u32, page: Page) {
        let console = self.servers.console.as_mut();
        let Some(console) = console.filter(|console| console.round == round) else {
            return;
        };
        match page {
            Page::New(lines) => {
                console.word = Word::Heard;
                console.log.add(lines);
            }
            Page::Older {
                before,
                lines,
                whole,
            } => {
                console.asked = false;
                console.log.add_older(&before, lines, whole);
            }
            Page::Barred(barred) => console.word = Word::Barred(barred),
        }
        self.look_further();
        self.stale = true;
    }

    /// Have older lines read if you are close to where they are missing, and all of it if there
    /// is a gap before the newest.
    fn look_further(&mut self) {
        let Some(console) = &mut self.servers.console else {
            return;
        };
        if console.log.is_torn() {
            return self.read_log();
        }
        if console.asked || !console.reads {
            return;
        }
        if let (Some(before), Some(watcher)) = (console.log.wants_older(), &self.servers.watcher) {
            watcher.read_older(before);
            console.asked = true;
        }
    }

    /// Back to the server that you came from, or to where you stood.
    pub fn leave_console(&mut self) {
        let console = self.servers.console.as_ref();
        let back = console.and_then(|console| console.back.clone());
        match back.filter(|id| self.servers.units.contains_key(id)) {
            Some(id) => self.use_blade(&id),
            None => self.release(),
        }
    }

    /// Nobody is there to see it shut.
    pub fn forget_console(&mut self) {
        if self.at_console() {
            self.focus.release(&self.camera);
        }
        self.stop_reading();
        self.servers.console = None;
    }

    fn stop_reading(&mut self) -> bool {
        let console = self.servers.console.as_mut();
        let reads = console.is_some_and(|console| std::mem::take(&mut console.reads));
        if let Some(watcher) = self.servers.watcher.as_ref().filter(|_| reads) {
            watcher.read_no_more();
        }
        reads
    }

    /// However you left, it folds up and slides back in.
    pub fn work_console(&mut self, dt: f32) {
        let at = self.at_console();
        if !at && self.stop_reading() {
            self.sounds.play(Noise::DrawerShut);
        }
        let Some(console) = &mut self.servers.console else {
            return;
        };
        let by = if at { dt } else { -dt } / OPENS;
        console.open = (console.open + by).clamp(0.0, 1.0);
        if !at && console.open == 0.0 {
            self.servers.console = None;
            self.stale = true;
        }
    }

    pub(super) fn console_moving(&self) -> bool {
        let console = self.servers.console.as_ref();
        console.is_some_and(|console| console.open != f32::from(self.at_console()))
    }

    pub fn keep_at_console(&mut self) {
        let rack = self.servers.console.as_ref().map(|console| console.rack);
        if let Some(view) = rack.and_then(|rack| self.facing_console(rack)) {
            self.focus.resnap(&self.camera, view);
        }
    }

    /// The server or the shut drawer that the mouse is on.
    pub(super) fn beside(&self) -> Option<Beside> {
        let hall = self.room.hall.as_ref()?;
        let way = self.camera.through(self.cursor, self.view_size());
        let (rack, down, _) = hall.aimed_along(self.camera.at, way)?;
        match self.servers.allot.at(rack, down).map(|slot| &slot.holds) {
            Some(Holds::Unit(id)) => {
                let unit = self.servers.units.get(id)?;
                (unit.state != State::Template).then(|| Beside::Server(id.clone()))
            }
            None if down == CONSOLE => Some(Beside::Drawer(rack)),
            _ => None,
        }
    }

    /// Whether the mouse is on the console itself: its screen, its keys or what they are on.
    fn on_console(&self) -> bool {
        let Some(console) = &self.servers.console else {
            return false;
        };
        let way = self.camera.through(self.cursor, self.view_size());
        self.drawer_slot(console.rack)
            .is_some_and(|slot| Drawer::of(&slot, console.open).is_met(&slot, self.camera.at, way))
    }

    pub fn click_console(&mut self) {
        // Nor does the second half of a double click do anything.
        if self.focus.gliding() || self.on_console() {
            return;
        }
        let own = self.servers.console.as_ref().map(|console| console.rack);
        match self.beside() {
            Some(Beside::Server(id)) => self.use_blade(&id),
            Some(Beside::Drawer(rack)) if Some(rack) != own => self.pull_drawer(rack),
            _ => self.leave_console(),
        }
    }

    /// Do this with the log, and make a noise if nothing came of it.
    fn with_log(&mut self, does: impl FnOnce(&mut Log) -> bool) {
        let Some(console) = &mut self.servers.console else {
            return;
        };
        if !does(&mut console.log) {
            self.sounds.play(Noise::Refused);
        }
        self.look_further();
        self.stale = true;
    }

    fn scroll_log(&mut self, by: isize) {
        // That it ends there you see.
        self.with_log(|log| {
            log.scroll(by);
            true
        });
    }

    pub fn console_press(&mut self, code: u32, typed: Option<char>) {
        let Some(console) = &self.servers.console else {
            return;
        };
        let broken = console.word == Word::Barred(Barred::Broken);
        if console.log.is_typing() {
            let letter = typed.filter(|c| !c.is_control());
            return self.with_log(|log| {
                match (code, letter) {
                    (KEY_ESC, _) => {
                        log.stop_search();
                    }
                    (KEY_ENTER | KEY_KEYPAD_ENTER, _) => log.done_typing(),
                    (KEY_BACKSPACE, _) => log.rub_out(),
                    (_, Some(letter)) => log.type_letter(letter),
                    _ => {}
                }
                true
            });
        }
        match (code, typed) {
            (KEY_ESC, _) => {
                let mut searched = false;
                self.with_log(|log| {
                    searched = log.stop_search();
                    true
                });
                if !searched {
                    self.leave_console();
                }
            }
            (KEY_UP, _) => self.scroll_log(-1),
            (KEY_DOWN, _) => self.scroll_log(1),
            (KEY_PAGE_UP, _) => self.scroll_log(-PAGE),
            (KEY_PAGE_DOWN | KEY_SPACE, _) => self.scroll_log(PAGE),
            (KEY_HOME, _) => self.with_log(|log| {
                log.to_start();
                true
            }),
            (KEY_END, _) if broken => self.read_log(),
            (KEY_END, _) => self.with_log(|log| {
                log.follow();
                true
            }),
            (KEY_LEFT, _) => self.next_log(-1),
            (KEY_RIGHT, _) => self.next_log(1),
            (_, Some('/')) => self.with_log(|log| {
                log.search();
                true
            }),
            (_, Some('n')) => self.with_log(|log| log.next(true)),
            (_, Some('N')) => self.with_log(|log| log.next(false)),
            _ => {}
        }
    }

    /// Switch to another server in the rack.
    fn next_log(&mut self, by: isize) {
        let servers = &mut self.servers;
        let Some(Console { rack, unit, .. }) = &servers.console else {
            return;
        };
        let next = servers.next_log(*rack, &unit.id, by).cloned();
        match (next, &mut servers.console) {
            (Some(next), Some(console)) => {
                console.unit = next;
                self.sounds.play(Noise::Button);
                self.read_log();
            }
            _ => self.sounds.play(Noise::Refused),
        }
    }

    pub fn console_wheel(&mut self, y: f64) {
        let by = self.hands.turn(y);
        if by != 0 {
            self.scroll_log(by * NOTCH);
        }
    }

    pub fn console_caption(&self) -> Option<String> {
        if let Some((news, _)) = &self.notice {
            return Some(news.clone());
        }
        if !self.focus.gliding() && !self.on_console() {
            let own = self.servers.console.as_ref()?.rack;
            match self.beside() {
                Some(Beside::Server(id)) => {
                    return Some(format!("{}. Click to step up to it", self.says(&id)?));
                }
                Some(Beside::Drawer(rack)) if rack != own => {
                    return Some("Click to pull out this console".into());
                }
                _ => {}
            }
        }
        Some("Wheel: scroll. Left, Right: another server. Esc to step back".into())
    }

    pub(super) fn console_contents(&self, contents: &mut Contents) {
        let Some(console) = &self.servers.console else {
            return;
        };
        let Some(slot) = self.drawer_slot(console.rack) else {
            return;
        };
        draw::drawer(&mut contents.props, &slot, console.open);
        let drawer = Drawer::of(&slot, console.open);
        // Until then nobody sees more than its edge.
        if drawer.faces.dot(slot.normal()) < 0.05 {
            return;
        }
        let wide = pixels(self.view_size()).x.max(1.0) as u32;
        if let Some(screen) = self.servers.screen(wide) {
            let quad = Quad {
                centre: drawer.screen.centre + drawer.faces * 0.0008,
                ..drawer.screen
            };
            contents.faces.push((quad, Face::Console(Rc::new(screen))));
        }
    }
}

#[cfg(test)]
impl App {
    /// Everything that the screen of the console says, a row after the other.
    pub fn console_says(&self) -> Vec<String> {
        use defenestrate_world::console::Row;
        let Some(screen) = self.servers.screen(1280) else {
            return Vec::new();
        };
        let mut all = vec![screen.name, screen.state];
        all.extend(screen.rows.into_iter().map(|row| match row {
            Row::Head(head) => head,
            Row::Text { text, .. } => text,
        }));
        all.extend(screen.says);
        all.extend([screen.left, screen.right]);
        all
    }

    /// How far the drawer is out that is not shut.
    pub fn drawer_open(&self) -> Option<f32> {
        self.servers.console.as_ref().map(|console| console.open)
    }
}

/// How long ago something was written, as seconds.
fn ago(now: DateTime, seconds: i64, boot: &str) -> When {
    let then = now.saturating_sub(SignedDuration::from_secs(seconds));
    written(then, boot)
}

/// A time as it is shown.
pub fn written(at: DateTime, boot: &str) -> When {
    When {
        time: at.strftime("%H:%M:%S").to_string(),
        day: at.strftime("%A, %-d %B %Y").to_string(),
        boot: boot.to_owned(),
    }
}

/// Always the same number for the same name.
fn number(name: &str, more: usize) -> usize {
    let bytes = name.bytes().chain(more.to_le_bytes());
    let all = bytes.fold(0x811c_9dc5u32, |all, byte| {
        (all ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    (all ^ (all >> 15)) as usize
}

/// What made-up servers talk about.
const TALK: [(Level, &str); 14] = [
    (Level::Plain, "Ready"),
    (Level::Plain, "Reading the configuration"),
    (Level::Plain, "The configuration is fine"),
    (Level::Plain, "Request took 12 ms"),
    (Level::Plain, "Request took 48 ms"),
    (Level::Plain, "The biscuit tin has 1204 entries"),
    (Level::Warning, "Slow answer: 2310 ms"),
    (Level::Plain, "Cleaning up 3 old entries"),
    (Level::Plain, "Connected"),
    (Level::Plain, "Checking for work: nothing to do"),
    (Level::Error, "Could not reach the garden shed: timed out"),
    (Level::Plain, "Trying again in 30 s"),
    (Level::Plain, "Somebody is at the door"),
    (Level::Plain, "Nobody is at the door"),
];

pub(super) fn talk(unit: &UnitId, count: usize, when: When) -> Line {
    let (level, says) = TALK[number(&unit.name, count) % TALK.len()];
    say(unit, level, says, count, when)
}

pub(super) fn say(unit: &UnitId, level: Level, says: &str, count: usize, when: When) -> Line {
    let stem = unit.name.split('.').next().unwrap_or_default();
    let who = match level {
        Level::Systemd => "systemd[1]".into(),
        _ => format!("{stem}[{}]", 400 + number(&unit.name, 0) % 9000),
    };
    Line::new(when, level, &who, says, count.to_string())
}

/// All that a made-up unit has written so far: services a lot, and others hardly anything.
pub(super) fn made_up(unit: &Unit, now: DateTime) -> Vec<Line> {
    let (id, name) = (&unit.id, &unit.id.name);
    let count = match (unit.kind, unit.state) {
        (Kind::Service | Kind::Scope, State::Running) => 1400,
        (Kind::Service, State::Failed) => 90,
        (Kind::Service, _) => 40,
        _ => 2,
    };
    // Backwards from now, and the computer was off for a while before the last third.
    let started = count * 2 / 3;
    let mut seconds = 4;
    let mut all: Vec<Line> = (0..count)
        .rev()
        .map(|i| {
            let boot = if i < started { "before" } else { "now" };
            let when = ago(now, seconds, boot);
            seconds += 5 + number(name, i) as i64 % 70;
            if i == started {
                seconds += 7 * 3600;
            }
            if i == started || i == 0 {
                let says = format!("Started {name}.");
                say(id, Level::Systemd, &says, i, when)
            } else {
                talk(id, i, when)
            }
        })
        .collect();
    all.reverse();
    if unit.state == State::Failed {
        for says in [
            "Main process exited, code=exited, status=1/FAILURE",
            "Failed with result 'exit-code'.",
        ] {
            let says = format!("{name}: {says}");
            all.push(say(id, Level::Error, &says, all.len(), ago(now, 3, "now")));
        }
    }
    all
}
