//! The beeper on your belt: the messages in it, what its small screen says, and
//! how far it comes up into the picture.
//!
//! Times are counted from any one moment, as long as it is always the same.
//! Lengths are in the dots of its screen.

use crate::{
    camera::{Camera, HALF_WIDTH},
    hands::basis,
};
use glam::{Vec2, Vec3, vec2};
use std::time::Duration;

/// The letters that fit on its screen.
pub const COLUMNS: usize = 20;
pub const ROWS: usize = 4;
/// Of these, one belongs to the arrows that say there is more.
const TEXT: usize = COLUMNS - 1;
/// Below the line that says who it is from.
const LINES: usize = ROWS - 1;

/// How many messages it keeps.
const MEMORY: usize = 50;
/// How much of a message it keeps, in characters. Apps may send anything.
const SUMMARY: usize = 200;
const BODY: usize = 2000;
const LABEL: usize = 60;
const ACTIONS: usize = 8;

const fn secs(secs: u64) -> Duration {
    Duration::from_secs(secs)
}
/// How long it stays up: usually, where it is in the way, and at most, however
/// many messages come one after another.
const STAYS: Duration = secs(6);
const BRIEFLY: Duration = secs(4);
const AT_MOST: Duration = secs(15);
/// How long a critical one stays up while you type.
const URGES: Duration = secs(10);
/// How soon a message may shake it again when its app replaces it.
const AGAIN: Duration = secs(10);
const SHAKES: Duration = Duration::from_millis(700);
const SHAKES_LONG: Duration = Duration::from_millis(1600);
/// Its light goes on and off this often while something is unread.
const BLINK: Duration = secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    Critical,
}

/// Something an app lets you do about its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    /// What the app calls it, and what you see.
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Message {
    pub id: u32,
    pub app: String,
    pub summary: String,
    pub body: String,
    /// The time of day it came, as you read it.
    pub time: String,
    pub urgency: Urgency,
    pub actions: Vec<Action>,
    /// What happens if you just click on it, on desktops where you can.
    pub default: Option<String>,
    /// Keep the actions once you have used one.
    pub resident: bool,
    /// Gone once its time is up.
    pub transient: bool,
    /// When its time is up.
    pub expires: Option<Duration>,
    /// Yes, once you have had it in front of you.
    pub read: bool,
    /// The app no longer waits for you to do anything.
    pub over: bool,
    /// When it last shook the beeper, which keeps count of that itself.
    pub shaken: Option<Duration>,
}

/// Something you can do, listed after the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// One of the message's actions, by number.
    App(usize),
    /// What the app does by default, when it has no window to go to.
    Open,
    /// Go to its window.
    Go,
    /// Have its window in your hands.
    Fetch,
}

/// What an arrival may take up of the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Space {
    /// Nothing.
    None,
    /// You type, and it would cover what you type in.
    Tight,
    /// You type, and there is room for its tip below that, but no more.
    Low,
    /// You type, and there is room for it beside that.
    Beside,
    /// You are at a board, or in your bag.
    Half,
    /// All it needs.
    Full,
}

/// Its buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// Reads on, and chooses.
    Green,
    /// Deletes.
    Red,
    Up,
    Down,
    Left,
    Right,
}

/// What a button did, other than to the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pressed {
    Nothing,
    /// The app should know that you deleted this.
    Deleted(u32),
    Chose(u32, Choice),
    /// There is nothing more to read.
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Reading {
    /// The message, unless there are none.
    id: Option<u32>,
    /// The first line you see.
    top: usize,
    chosen: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct Beeper {
    /// The newest first.
    messages: Vec<Message>,
    reading: Option<Reading>,
    /// The first and the last to raise it, of those that came close together.
    raised: Option<(Duration, Duration)>,
    /// The last critical one.
    urged: Option<Duration>,
    /// The one that raised it.
    latest: Option<u32>,
    shaking: Option<(Duration, Duration)>,
}

impl Beeper {
    pub fn message(&self, id: u32) -> Option<&Message> {
        self.messages.iter().find(|m| m.id == id)
    }

    fn message_mut(&mut self, id: u32) -> Option<&mut Message> {
        self.messages.iter_mut().find(|m| m.id == id)
    }

    pub fn count(&self) -> usize {
        self.messages.len()
    }

    pub fn unread(&self) -> usize {
        self.messages.iter().filter(|m| !m.read).count()
    }

    fn urgent(&self) -> bool {
        let mut unread = self.messages.iter().filter(|m| !m.read);
        unread.any(|m| m.urgency == Urgency::Critical)
    }

    /// A message came, or one that is there already changed. `seen` unless you
    /// are locked out. Returns those that no longer fit, and whether it shakes.
    pub fn receive(&mut self, mut new: Message, now: Duration, seen: bool) -> (Vec<u32>, bool) {
        new.app = tidy(&new.app, LABEL).replace('\n', " ");
        new.summary = tidy(&plain(&new.summary), SUMMARY).replace('\n', " ");
        new.body = tidy(&plain(&new.body), BODY);
        new.actions.truncate(ACTIONS);
        for action in &mut new.actions {
            action.label = tidy(&action.label, LABEL).replace('\n', " ");
        }
        let (id, urgency) = (new.id, new.urgency);
        let open = self.reading.and_then(|reading| reading.id) == Some(id);
        new.read = open && seen;
        if let Some(old) = self.message_mut(id) {
            new.shaken = old.shaken;
            new.time = std::mem::take(&mut old.time);
            *old = new;
            if open && let Some(reading) = &mut self.reading {
                // What you had chosen may be something else now.
                reading.chosen = None;
            }
        } else {
            self.messages.insert(0, new);
        }
        let mut gone = Vec::new();
        while self.messages.len() > MEMORY {
            let open = self.reading.and_then(|reading| reading.id);
            let spare = |m: &Message| m.id != id && Some(m.id) != open;
            let read = self.messages.iter().rposition(|m| m.read && spare(m));
            let old = read.or_else(|| self.messages.iter().rposition(spare));
            let Some(old) = old else { break };
            gone.push(self.messages.remove(old).id);
        }
        // While you read, the count on the screen says so.
        let shakes = seen && self.reading.is_none() && self.shake(id, urgency, now);
        (gone, shakes)
    }

    fn shake(&mut self, id: u32, urgency: Urgency, now: Duration) -> bool {
        let Some(message) = self.message_mut(id) else {
            return false;
        };
        let lately = |at: Duration| now.saturating_sub(at) < AGAIN;
        if urgency == Urgency::Low || message.shaken.is_some_and(lately) {
            return false;
        }
        message.shaken = Some(now);
        self.latest = Some(id);
        let up = |last: &(Duration, Duration)| now < last.1 + STAYS && now < last.0 + AT_MOST;
        let since = self.raised.filter(up).map_or(now, |(since, _)| since);
        self.raised = Some((since, now));
        let long = urgency == Urgency::Critical;
        if long {
            self.urged = Some(now);
        }
        self.shaking = Some((now, now + if long { SHAKES_LONG } else { SHAKES }));
        true
    }

    /// You are back from the porch. It comes up once for all that came while you
    /// were away. True if there was any.
    pub fn back(&mut self, now: Duration) -> bool {
        self.raised = None;
        let new = |m: &&Message| !m.read && m.shaken.is_none() && m.urgency > Urgency::Low;
        let new: Vec<_> = self.messages.iter().filter(new).collect();
        let Some(first) = new.iter().max_by_key(|m| m.urgency == Urgency::Critical) else {
            return false;
        };
        let (id, urgency) = (first.id, first.urgency);
        let all: Vec<u32> = new.iter().map(|m| m.id).collect();
        self.shake(id, urgency, now);
        for message in &mut self.messages {
            if all.contains(&message.id) {
                message.shaken = Some(now);
            }
        }
        true
    }

    /// Its app takes a message back. False if it is not there.
    pub fn remove(&mut self, id: u32) -> bool {
        let Some(index) = self.messages.iter().position(|m| m.id == id) else {
            return false;
        };
        self.messages.remove(index);
        if let Some(reading) = &mut self.reading
            && reading.id == Some(id)
        {
            let next = index.min(self.messages.len().saturating_sub(1));
            self.show(next);
        }
        true
    }

    /// Its app will not answer any more.
    pub fn end(&mut self, id: u32) {
        if let Some(message) = self.message_mut(id) {
            message.over = true;
        }
        if let Some(reading) = &mut self.reading
            && reading.id == Some(id)
        {
            reading.chosen = None;
        }
    }

    /// Those whose time is up. What they said stays, unless they were only
    /// passing.
    pub fn expire(&mut self, now: Duration) -> Vec<u32> {
        let late = |m: &&Message| !m.over && m.expires.is_some_and(|at| at <= now);
        let late: Vec<_> = self.messages.iter().filter(late).collect();
        let late: Vec<_> = late.into_iter().map(|m| (m.id, m.transient)).collect();
        for (id, transient) in &late {
            if *transient {
                self.remove(*id);
            } else {
                self.end(*id);
            }
        }
        late.into_iter().map(|(id, _)| id).collect()
    }
}

/// Holding it up to read.
impl Beeper {
    pub fn is_open(&self) -> bool {
        self.reading.is_some()
    }

    /// The message in front of you.
    pub fn open_message(&self) -> Option<&Message> {
        self.message(self.reading?.id?)
    }

    pub fn open(&mut self) {
        let unread = self.messages.iter().position(|m| !m.read);
        self.raised = None;
        self.urged = None;
        self.show(unread.unwrap_or(0));
    }

    pub fn close(&mut self) {
        self.reading = None;
    }

    fn show(&mut self, index: usize) {
        let message = self.messages.get_mut(index);
        if let Some(message) = message {
            message.read = true;
            self.reading = Some(Reading {
                id: Some(message.id),
                top: 0,
                chosen: None,
            });
        } else {
            self.reading = Some(Reading {
                id: None,
                top: 0,
                chosen: None,
            });
        }
    }

    /// Press a button. The message in front of you offers these `choices`.
    pub fn press(&mut self, button: Button, choices: &[Choice]) -> Pressed {
        let Some(reading) = self.reading else {
            return Pressed::Nothing;
        };
        let index = self.messages.iter().position(|m| Some(m.id) == reading.id);
        let Some(index) = index else {
            // It may have got its first message while you looked.
            return match button {
                Button::Green if self.messages.is_empty() => Pressed::Done,
                _ if self.messages.is_empty() => Pressed::Nothing,
                _ => {
                    self.show(0);
                    Pressed::Nothing
                }
            };
        };
        let message = &self.messages[index];
        let text = message.lines().len();
        let last = (text + choices.len()).saturating_sub(LINES);
        let Reading {
            id,
            mut top,
            chosen,
        } = reading;
        top = top.min(last);
        let mut chosen = chosen.filter(|chosen| *chosen < choices.len());
        let choose = |chosen: usize, top: usize| {
            let line = text + chosen;
            top.clamp((line + 1).saturating_sub(LINES), line).min(last)
        };
        let mut pressed = Pressed::Nothing;
        match (button, chosen) {
            (Button::Left, _) if index > 0 => {
                self.show(index - 1);
                return pressed;
            }
            (Button::Right, _) if index + 1 < self.messages.len() => {
                self.show(index + 1);
                return pressed;
            }
            (Button::Left | Button::Right, _) => {}
            (Button::Red, _) => {
                let id = message.id;
                self.remove(id);
                return Pressed::Deleted(id);
            }
            (Button::Down, Some(at)) => chosen = Some((at + 1).min(choices.len() - 1)),
            // Once you see the first.
            (Button::Down, None) if top + LINES > text && !choices.is_empty() => {
                chosen = Some(0);
            }
            (Button::Down, None) => top = (top + 1).min(last),
            (Button::Up, Some(at)) if at > 0 => chosen = Some(at - 1),
            (Button::Up, Some(_)) => {
                chosen = None;
                top = top.min(text.saturating_sub(LINES));
            }
            (Button::Up, None) => top = top.saturating_sub(1),
            (Button::Green, Some(at)) => {
                pressed = Pressed::Chose(message.id, choices[at].clone());
            }
            (Button::Green, None) if top < last => top = (top + LINES).min(last),
            // Paging never does more than choose the first.
            (Button::Green, None) if !choices.is_empty() => chosen = Some(0),
            (Button::Green, None) => pressed = Pressed::Done,
        }
        if let Some(at) = chosen {
            top = choose(at, top);
        }
        self.reading = Some(Reading { id, top, chosen });
        pressed
    }

    /// What its screen says while you hold it up.
    pub fn page(&self, choices: &[Choice]) -> [String; ROWS] {
        let reading = self.reading.unwrap_or(Reading {
            id: None,
            top: 0,
            chosen: None,
        });
        let index = self.messages.iter().position(|m| Some(m.id) == reading.id);
        let Some(index) = index else {
            let news = match self.messages.len() {
                0 => "No messages",
                _ => "New message",
            };
            return ["", news, "", ""].map(centred);
        };
        let message = &self.messages[index];
        let count = format!("{}/{}", index + 1, self.messages.len());
        let mut lines = message.lines();
        lines.extend(choices.iter().enumerate().map(|(i, choice)| {
            let mark = if reading.chosen == Some(i) {
                '►'
            } else {
                '·'
            };
            fit(&format!("{mark} {}", message.label(choice)), TEXT)
        }));
        let top = reading.top.min(lines.len().saturating_sub(LINES));
        let more = lines.len() > top + LINES;
        let mut shown = lines.into_iter().skip(top);
        let mut line = |row| {
            let arrow = match row {
                0 if top > 0 => "▲",
                _ if row + 1 == LINES && more => "▼",
                _ => " ",
            };
            pad(&shown.next().unwrap_or_default(), TEXT) + arrow
        };
        [message.head(&count), line(0), line(1), line(2)]
    }
}

/// On your belt.
impl Beeper {
    /// What its screen says as it comes up.
    pub fn arrival(&self) -> [String; ROWS] {
        let unread = |m: &&Message| !m.read;
        let latest = self.latest.and_then(|id| self.message(id)).filter(unread);
        let Some(message) = latest.or(self.messages.iter().find(unread)) else {
            return Default::default();
        };
        let count = match self.unread() {
            1 => "NEW".into(),
            count => format!("{count} NEW"),
        };
        let mut lines = message.lines().into_iter();
        let mut line = || pad(&lines.next().unwrap_or_default(), COLUMNS);
        [message.head(&count), line(), line(), line()]
    }

    /// How far up it belongs. Its tip has the time, so that is always out unless
    /// it would be in the way.
    pub fn level(&self, now: Duration, space: Space) -> f32 {
        if space == Space::None || self.reading.is_some() {
            return HIDDEN;
        }
        let rest = if space == Space::Tight { HIDDEN } else { TIP };
        if self.unread() == 0 {
            return rest;
        }
        let typing = matches!(space, Space::Tight | Space::Low | Space::Beside);
        let urged = self.urged.filter(|_| self.urgent());
        let urges = urged.is_some_and(|at| !typing || now < at + URGES);
        if urges || self.is_up(now, space) {
            return match space {
                Space::Tight | Space::Low | Space::Half => TWO_LINES,
                _ => ALL_LINES,
            };
        }
        if self.urgent() { TIP } else { rest }
    }

    /// You see it again after you did not since then. What came meanwhile raises
    /// it as if it came now.
    pub fn seen_again(&mut self, since: Duration, now: Duration) {
        if self.raised.is_some_and(|(_, last)| last >= since) {
            self.raised = Some((now, now));
        }
    }

    fn is_up(&self, now: Duration, space: Space) -> bool {
        let stays = if matches!(space, Space::Tight | Space::Low) {
            BRIEFLY
        } else {
            STAYS
        };
        self.raised
            .is_some_and(|(since, last)| now < last + stays && now < since + AT_MOST)
    }

    /// How far it is shaken to the side and turned, if it is.
    pub fn shaken(&self, now: Duration) -> Option<(f32, f32)> {
        let (from, until) = self.shaking?;
        (from <= now && now < until).then(|| {
            let time = (now - from).as_secs_f32();
            ((time * 110.0).sin() * 1.5, (time * 90.0).sin() * 0.022)
        })
    }

    /// Whether its light is on.
    pub fn light(&self, now: Duration) -> bool {
        self.shaken(now).is_some() || (self.unread() > 0 && blinks(now))
    }
}

fn blinks(now: Duration) -> bool {
    (now.as_millis() / BLINK.as_millis()).is_multiple_of(2)
}

impl Message {
    /// Its text, as wide as the screen.
    fn lines(&self) -> Vec<String> {
        let mut lines = wrap(&self.summary, TEXT);
        lines.extend(wrap(&self.body, TEXT));
        lines
    }

    /// Whatever, then its app and the time.
    fn head(&self, before: &str) -> String {
        let room = COLUMNS.saturating_sub(width(before) + width(&self.time) + 2);
        let app = if self.app.is_empty() {
            "App"
        } else {
            &self.app
        };
        format!("{before} {} {}", pad(&fit(app, room), room), self.time)
    }

    fn label(&self, choice: &Choice) -> &str {
        match choice {
            Choice::App(index) => self.actions.get(*index).map_or("", |a| &a.label),
            Choice::Open => "Open",
            Choice::Go => "Go to window",
            Choice::Fetch => "Fetch window",
        }
    }
}

/// How many letters wide this is: Chinese, Japanese and Korean ones are two, and
/// accents that come on their own are none.
pub fn cells(c: char) -> usize {
    match c as u32 {
        0x300..=0x36f | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f => 0,
        0x20d0..=0x20ff | 0xfe00..=0xfe0f | 0xfeff | 0x1f3fb..=0x1f3ff => 0,
        0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff => 2,
        0xfe30..=0xfe6f | 0xff00..=0xff60 | 0xffe0..=0xffe6 | 0x20000..=0x3ffff => 2,
        _ => 1,
    }
}

fn width(text: &str) -> usize {
    text.chars().map(cells).sum()
}

/// As much as fits, with something to say that there was more.
fn fit(text: &str, room: usize) -> String {
    if width(text) <= room {
        return text.to_owned();
    }
    let mut kept = split(text, room.saturating_sub(1)).0.trim_end().to_owned();
    kept.push('…');
    kept
}

fn pad(text: &str, room: usize) -> String {
    let blank = room.saturating_sub(width(text));
    text.to_owned() + &" ".repeat(blank)
}

fn centred(text: &str) -> String {
    let before = COLUMNS.saturating_sub(width(text)) / 2;
    pad(&(" ".repeat(before) + text), COLUMNS)
}

/// What fits, and the rest.
fn split(text: &str, room: usize) -> (&str, &str) {
    let mut used = 0;
    let end = text.char_indices().find(|(_, c)| {
        used += cells(*c);
        used > room
    });
    text.split_at(end.map_or(text.len(), |(at, _)| at))
}

/// Into lines this wide, between words if they fit on one.
fn wrap(text: &str, room: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for mut word in paragraph.split_whitespace() {
            if !line.is_empty() {
                if width(&line) + 1 + width(word) <= room {
                    line.push(' ');
                    line.push_str(word);
                    continue;
                }
                lines.push(std::mem::take(&mut line));
            }
            while width(word) > room {
                let (start, rest) = split(word, room);
                lines.push(start.to_owned());
                word = rest;
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

/// Without what no screen can show, and not endless.
fn tidy(text: &str, most: usize) -> String {
    let text = text.chars().filter_map(|c| match c {
        '\n' => Some('\n'),
        '\t' | '\u{a0}' | '\u{2028}' | '\u{2029}' => Some(' '),
        c if c.is_control() => None,
        c => Some(c),
    });
    text.take(most).collect::<String>().trim().to_owned()
}

/// Text without the markup apps may put in it. What only looks like it, as in
/// `a < b`, stays.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['<', '&']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let known = if rest.starts_with('<') {
            tag(rest)
        } else {
            entity(rest)
        };
        match known {
            Some((said, length)) => {
                out.extend(said);
                rest = &rest[length..];
            }
            None => {
                out.push_str(&rest[..1]);
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

fn tag(text: &str) -> Option<(Option<char>, usize)> {
    let end = text.find('>')?;
    let name = text[1..end].trim_start_matches('/');
    let name = name.split([' ', '/', '\n']).next()?.to_ascii_lowercase();
    match name.as_str() {
        "b" | "i" | "u" | "a" | "img" => Some((None, end + 1)),
        "br" | "p" => Some((Some('\n'), end + 1)),
        _ => None,
    }
}

fn entity(text: &str) -> Option<(Option<char>, usize)> {
    let end = text.bytes().take(12).position(|b| b == b';')?;
    let name = &text[1..end];
    let c = match name {
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)?
        }
    };
    Some((Some(c), end + 1))
}

/// How large it is.
pub const SIZE: Vec2 = vec2(150.0, 102.0);
/// Its screen, inside the glass: a letter and the gap beside it are six dots, and
/// a line is nine.
pub const SCREEN: (Vec2, Vec2) = (
    vec2(15.0, 23.0),
    vec2(COLUMNS as f32 * 6.0, ROWS as f32 * 9.0),
);
/// The letters on the small display in its top edge, which has the date and the
/// time. They are capitals, so they need no room for tails.
pub const TOP_COLUMNS: usize = 16;
pub const TOP: (Vec2, Vec2) = (vec2(43.0, 2.0), vec2(TOP_COLUMNS as f32 * 6.0, 7.0));
/// Where the green button is, and the pad with the arrows.
pub const GREEN: Vec2 = vec2(14.0, 74.0);
pub const RED: Vec2 = vec2(40.0, 74.0);
pub const KEY: Vec2 = vec2(22.0, 9.0);
pub const PAD: Vec2 = vec2(88.0, 76.0);

/// How far its top is above the bottom of the picture.
pub const HIDDEN: f32 = -12.0;
/// All you see of it most of the time: the edge with the small display.
pub const TIP: f32 = 13.0;
/// How far its light sticks out over its top.
pub const LIGHT: f32 = 3.0;
const TWO_LINES: f32 = 41.0;
pub const ALL_LINES: f32 = 67.0;
/// How far it moves in a second.
const SPEED: f32 = 270.0;
/// Beside the corner of the bag, for a picture 1280 wide.
const LEFT: f32 = 285.0;
/// How far away it is: too near to poke into a wall or anything you hold.
const AWAY: f32 = 0.16;
/// How much nearer each layer of it is.
const LAYER: f32 = 0.0006;

/// Move `level` on towards where it belongs.
pub fn towards(level: f32, to: f32, dt: f32) -> f32 {
    level + (to - level).clamp(-SPEED * dt, SPEED * dt)
}

/// The button there, if any.
pub fn button_at(at: Vec2) -> Option<Button> {
    let within = |from: Vec2, size: Vec2| {
        let at = at - from;
        at.cmpge(Vec2::ZERO).all() && at.cmple(size).all()
    };
    let part = |x, y, w, h| within(PAD + vec2(x, y), vec2(w, h));
    [
        (within(GREEN, KEY), Button::Green),
        (within(RED, KEY), Button::Red),
        (part(0.0, 0.0, 16.0, 22.0), Button::Left),
        (part(38.0, 0.0, 16.0, 22.0), Button::Right),
        (part(16.0, 0.0, 22.0, 11.0), Button::Up),
        (part(16.0, 11.0, 22.0, 11.0), Button::Down),
    ]
    .into_iter()
    .find_map(|(there, button)| there.then_some(button))
}

/// Where it is in the picture. Its dots are whole pixels, so that its letters
/// are sharp.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sight {
    camera: Camera,
    view: Vec2,
    /// Its top left, in pixels from that of the picture.
    pub at: Vec2,
    /// Pixels to a dot.
    pub dot: f32,
    turn: f32,
}

impl Sight {
    /// On your belt, this far up.
    pub fn belt(camera: &Camera, view: Vec2, level: f32, shaken: (f32, f32)) -> Sight {
        let dot = belt_dot(view);
        let left = LEFT * view.x / 1280.0 + shaken.0 * dot;
        Sight {
            camera: *camera,
            view,
            at: vec2(left, view.y - level * dot).round(),
            dot,
            turn: shaken.1,
        }
    }

    /// In front of you, or on its way there: `up` runs from 0 to 1.
    pub fn lifted(camera: &Camera, view: Vec2, up: f32) -> Sight {
        let fits = view * vec2(0.62, 0.66) / SIZE;
        let dot = fits.min_element().floor().max(2.0);
        let up = up * up * (3.0 - 2.0 * up);
        let middle = (view - SIZE * dot) / 2.0;
        let below = view.y + 10.0 * dot;
        let at = vec2(middle.x, below + (middle.y - below) * up);
        Sight {
            camera: *camera,
            view,
            at: at.round(),
            dot,
            turn: 0.0,
        }
    }

    /// One of its dots, this many layers out towards you.
    pub fn point(&self, dots: Vec2, layer: f32) -> Vec3 {
        let middle = SIZE / 2.0;
        let turned = middle + Vec2::from_angle(self.turn).rotate(dots - middle);
        let at = (self.at + turned * self.dot) / self.view * 2.0 - 1.0;
        let [right, up, ahead] = basis(&self.camera);
        let high = HALF_WIDTH * self.view.y / self.view.x;
        let ray = ahead + right * at.x * HALF_WIDTH - up * at.y * high;
        self.camera.at + ray * (AWAY - LAYER * layer)
    }

    /// The dot at this place in the picture.
    pub fn dot_at(&self, pixel: Vec2) -> Vec2 {
        (pixel - self.at) / self.dot
    }
}

/// Pixels to a dot while it is on your belt.
pub fn belt_dot(view: Vec2) -> f32 {
    (view.x / 640.0).round().max(2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::BODY as ROOM;
    use glam::vec3;

    fn message(id: u32, body: &str) -> Message {
        Message {
            id,
            app: "Signal".into(),
            summary: "Ada".into(),
            body: body.into(),
            time: "11:42".into(),
            ..Message::default()
        }
    }

    fn with(count: u32) -> Beeper {
        let mut beeper = Beeper::default();
        for id in 1..=count {
            beeper.receive(message(id, "Lunch?"), secs(0), true);
        }
        beeper
    }

    fn page(beeper: &Beeper, choices: &[Choice]) -> [String; ROWS] {
        beeper.page(choices)
    }

    const FULL: Space = Space::Full;

    #[test]
    fn what_came_while_you_looked_elsewhere_comes_up_later() {
        let mut beeper = with(1);
        beeper.seen_again(secs(5), secs(20));
        assert_eq!(beeper.level(secs(20), FULL), TIP, "that was before");
        beeper.receive(message(2, "Dinner?"), secs(10), true);
        assert_eq!(beeper.level(secs(20), FULL), TIP);
        beeper.seen_again(secs(5), secs(20));
        assert_eq!(beeper.level(secs(20), FULL), ALL_LINES);
    }

    #[test]
    fn comes_up_and_leaves_its_tip_until_you_read_it() {
        let mut beeper = Beeper::default();
        assert_eq!(beeper.level(secs(1), FULL), TIP);
        assert!(!beeper.light(secs(0)));
        let (_, shakes) = beeper.receive(message(1, "Lunch?"), secs(10), true);
        assert!(shakes && beeper.shaken(secs(10)).is_some());
        assert_eq!(beeper.level(secs(11), FULL), ALL_LINES);
        assert_eq!(beeper.level(secs(11), Space::Half), TWO_LINES);
        assert_eq!(beeper.level(secs(17), FULL), TIP);
        assert_eq!(beeper.level(secs(17), Space::None), HIDDEN);
        beeper.open();
        beeper.close();
        assert_eq!(beeper.level(secs(18), FULL), TIP);
        assert_eq!(beeper.unread(), 0);
    }

    #[test]
    fn the_time_shows_wherever_it_covers_nothing() {
        let mut beeper = with(1);
        for read in [false, true] {
            for space in [Space::Low, Space::Beside, Space::Half, Space::Full] {
                assert_eq!(beeper.level(secs(60), space), TIP, "{space:?}, {read}");
            }
            for space in [Space::None, Space::Tight] {
                assert_eq!(beeper.level(secs(60), space), HIDDEN, "{space:?}, {read}");
            }
            beeper.open();
            assert_eq!(
                beeper.level(secs(60), FULL),
                HIDDEN,
                "it is in front of you"
            );
            beeper.close();
        }
        // All of the small display is on the part that shows.
        assert!(TOP.0.y + TOP.1.y < TIP && TOP.0.x + TOP.1.x < SIZE.x);
    }

    #[test]
    fn is_brief_where_it_is_in_the_way() {
        let beeper = with(1);
        assert_eq!(beeper.level(secs(3), Space::Tight), TWO_LINES);
        assert_eq!(beeper.level(secs(5), Space::Tight), HIDDEN);
        assert_eq!(beeper.level(secs(3), Space::Low), TWO_LINES);
        assert_eq!(beeper.level(secs(5), Space::Low), TIP);
        assert_eq!(beeper.level(secs(5), Space::Beside), ALL_LINES);
        assert_eq!(beeper.level(secs(7), Space::Beside), TIP);
    }

    #[test]
    fn many_at_once_are_one_arrival_that_ends() {
        let mut beeper = Beeper::default();
        for time in 0..15 {
            beeper.receive(message(time + 1, ""), secs(time.into()), true);
        }
        assert_eq!(beeper.arrival()[0], "15 NEW Signal  11:42");
        assert_eq!(beeper.level(secs(14), FULL), ALL_LINES);
        assert_eq!(beeper.level(secs(15), FULL), TIP);
    }

    #[test]
    fn urgency_decides_how_much_it_insists() {
        let urgent = |urgency| Message {
            urgency,
            ..message(1, "")
        };
        let mut beeper = Beeper::default();
        assert!(!beeper.receive(urgent(Urgency::Low), secs(0), true).1);
        assert_eq!(beeper.level(secs(1), FULL), TIP);

        beeper.receive(urgent(Urgency::Critical), secs(0), true);
        assert_eq!(beeper.level(secs(3600), FULL), ALL_LINES);
        assert_eq!(beeper.level(secs(9), Space::Tight), TWO_LINES);
        // It no longer covers what you type, but is still there.
        assert_eq!(beeper.level(secs(11), Space::Tight), TIP);
        beeper.open();
        beeper.close();
        assert_eq!(beeper.level(secs(12), FULL), TIP);
        assert_eq!(beeper.level(secs(12), Space::Tight), HIDDEN);
    }

    #[test]
    fn a_progress_bar_does_not_rattle() {
        let mut beeper = Beeper::default();
        let mut shakes = 0;
        for time in 0..25 {
            let new = message(1, &format!("{time}%"));
            shakes += beeper.receive(new, secs(time), true).1 as u32;
        }
        assert_eq!(shakes, 3);
        assert_eq!(beeper.messages.len(), 1);
        assert_eq!(beeper.arrival()[2].trim(), "24%");
    }

    #[test]
    fn nothing_moves_while_you_are_out_and_all_comes_at_once_after() {
        let mut beeper = with(1);
        for id in 2..5 {
            assert!(!beeper.receive(message(id, ""), secs(20), false).1);
        }
        assert_eq!(beeper.level(secs(20), FULL), TIP);
        assert!(beeper.back(secs(30)));
        assert_eq!(beeper.level(secs(31), FULL), ALL_LINES);
        assert_eq!(beeper.arrival()[0], "4 NEW Signal   11:42");
        // Coming back again brings no news.
        assert!(!beeper.back(secs(60)));
        assert_eq!(beeper.level(secs(60), FULL), TIP);
    }

    #[test]
    fn forgets_what_you_have_read_first() {
        let mut beeper = with(MEMORY as u32);
        beeper.open();
        beeper.close();
        let (gone, _) = beeper.receive(message(100, ""), secs(1), true);
        assert_eq!(gone, [MEMORY as u32]);
        let (gone, _) = beeper.receive(message(101, ""), secs(1), true);
        assert_eq!(gone, [1], "then the oldest");
    }

    #[test]
    fn expiring_ends_a_message_but_keeps_what_it_said() {
        let mut beeper = Beeper::default();
        let until = |id, transient| Message {
            expires: Some(secs(5)),
            transient,
            ..message(id, "")
        };
        beeper.receive(until(1, false), secs(0), true);
        beeper.receive(until(2, true), secs(0), true);
        beeper.receive(message(3, ""), secs(0), true);
        assert!(beeper.expire(secs(4)).is_empty());
        assert_eq!(beeper.expire(secs(5)), [2, 1]);
        assert!(beeper.expire(secs(6)).is_empty(), "only once");
        assert!(beeper.message(1).unwrap().over);
        assert!(beeper.message(2).is_none());
        assert!(!beeper.message(3).unwrap().over);
    }

    const CHOICES: [Choice; 3] = [Choice::App(0), Choice::Go, Choice::Fetch];

    fn chatty() -> Beeper {
        let mut beeper = Beeper::default();
        let text = "Lunch at 12? The usual place, by the canal.";
        let reply = Action {
            key: "reply".into(),
            label: "Reply".into(),
        };
        let new = Message {
            actions: vec![reply],
            ..message(7, text)
        };
        beeper.receive(new, secs(0), true);
        beeper.open();
        beeper
    }

    #[test]
    fn reads_like_the_mock_up() {
        let mut beeper = chatty();
        let lines = [
            "1/1 Signal     11:42",
            "Ada                 ",
            "Lunch at 12? The    ",
            "usual place, by the▼",
        ];
        assert_eq!(page(&beeper, &CHOICES), lines);
        for _ in 0..4 {
            assert_eq!(beeper.press(Button::Down, &CHOICES), Pressed::Nothing);
        }
        let lines = [
            "1/1 Signal     11:42",
            "canal.             ▲",
            "· Reply             ",
            "► Go to window     ▼",
        ];
        assert_eq!(page(&beeper, &CHOICES), lines);
        let chose = Pressed::Chose(7, Choice::Go);
        assert_eq!(beeper.press(Button::Green, &CHOICES), chose);
        // And all the way up again.
        for _ in 0..9 {
            beeper.press(Button::Up, &CHOICES);
        }
        assert!(page(&beeper, &CHOICES)[1].starts_with("Ada"));
    }

    #[test]
    fn paging_does_nothing_by_accident() {
        let mut beeper = chatty();
        let mut presses = 0;
        while beeper.press(Button::Green, &CHOICES) == Pressed::Nothing {
            presses += 1;
            let marked = page(&beeper, &CHOICES).iter().any(|l| l.starts_with('►'));
            assert_eq!(marked, presses == 3, "{presses}");
        }
        assert_eq!(presses, 3);
        // With nothing to choose, it is simply done.
        let mut beeper = with(1);
        beeper.open();
        assert_eq!(beeper.press(Button::Green, &[]), Pressed::Done);
    }

    #[test]
    fn goes_from_message_to_message_and_deletes_them() {
        let mut beeper = with(3);
        beeper.open();
        assert!(page(&beeper, &[])[0].starts_with("1/3"));
        beeper.press(Button::Left, &[]);
        beeper.press(Button::Right, &[]);
        assert_eq!(beeper.unread(), 1);
        // One that comes now does not turn the page.
        beeper.receive(message(4, ""), secs(1), true);
        assert!(page(&beeper, &[])[0].starts_with("3/4"));
        assert_eq!(beeper.press(Button::Red, &[]), Pressed::Deleted(2));
        assert_eq!(beeper.open_message().unwrap().id, 1);
        beeper.remove(1);
        assert_eq!(beeper.open_message().unwrap().id, 3);
        for id in [3, 4] {
            assert_eq!(beeper.press(Button::Red, &[]), Pressed::Deleted(id));
        }
        assert_eq!(beeper.press(Button::Red, &[]), Pressed::Nothing);
        assert_eq!(page(&beeper, &[])[1].trim(), "No messages");
        assert_eq!(beeper.press(Button::Green, &[]), Pressed::Done);
    }

    #[test]
    fn every_line_is_as_wide_as_the_screen() {
        let mut beeper = Beeper::default();
        let odd = [
            "",
            "\n\n",
            "a-word-that-is-much-longer-than-the-screen-is-wide",
            "明日の昼ごはんは運河のそばのいつもの店で十二時にどうですか",
            "e\u{301}\u{301}\u{301} 🎉 \u{202e}abc\u{7} \t x",
        ];
        for (id, text) in odd.into_iter().enumerate() {
            let new = Message {
                app: text.into(),
                summary: text.into(),
                actions: vec![Action {
                    key: String::new(),
                    label: text.into(),
                }],
                ..message(id as u32 + 1, text)
            };
            beeper.receive(new, secs(0), true);
            for line in beeper.arrival() {
                assert_eq!(width(&line), COLUMNS, "{line:?}");
            }
            beeper.open();
            for _ in 0..12 {
                for line in page(&beeper, &CHOICES) {
                    assert_eq!(width(&line), COLUMNS, "{line:?}");
                }
                beeper.press(Button::Down, &CHOICES);
            }
            beeper.close();
        }
    }

    #[test]
    fn takes_the_markup_out_and_nothing_else() {
        assert_eq!(plain("<b>Hi</b> <a href=\"x\">you</a>"), "Hi you");
        assert_eq!(plain("one<br/>two"), "one\ntwo");
        assert_eq!(plain("a &lt; b &amp;&amp; &#39;c&#x27;"), "a < b && 'c'");
        for same in ["1 < 2 > 0", "R&D; or", "<unknown>", "&", "<", "x &é;"] {
            assert_eq!(plain(same), same);
        }
    }

    #[test]
    fn its_dots_are_pixels_wherever_you_look() {
        for (x, y) in [
            (1280.0, 800.0),
            (1920.0, 1080.0),
            (801.0, 533.0),
            (3440.0, 1440.0),
        ] {
            let view = vec2(x, y);
            let camera = Camera {
                at: vec3(1.0, 1.65, -2.0),
                yaw: 4.0,
                pitch: 1.2,
            };
            let belt = Sight::belt(&camera, view, ALL_LINES, (0.0, 0.0));
            for sight in [belt, Sight::lifted(&camera, view, 1.0)] {
                assert!(sight.dot >= 2.0 && sight.dot.fract() == 0.0);
                for (dots, layer) in [(SCREEN.0, 0.0), (SCREEN.0 + SCREEN.1, 9.0)] {
                    let at = sight.point(dots, layer);
                    assert!(at.distance(camera.at) < ROOM);
                    let ndc = camera.view_projection(view).project_point3(at);
                    let pixel = vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0 * view;
                    assert!((pixel - pixel.round()).length() < 0.02, "{pixel}");
                    assert!((sight.dot_at(pixel) - dots).length() < 0.02);
                }
            }
            let screen = belt.at.y + (SCREEN.0.y + SCREEN.1.y) * belt.dot;
            assert!(screen < y, "all four lines show");
            let lifted = Sight::lifted(&camera, view, 1.0);
            let end = lifted.at + SIZE * lifted.dot;
            assert!(lifted.at.cmpgt(Vec2::ZERO).all() && end.cmplt(view).all());
        }
    }

    #[test]
    fn finds_its_buttons() {
        assert_eq!(button_at(GREEN + KEY / 2.0), Some(Button::Green));
        assert_eq!(button_at(RED + KEY / 2.0), Some(Button::Red));
        assert_eq!(button_at(PAD + vec2(27.0, 5.0)), Some(Button::Up));
        assert_eq!(button_at(PAD + vec2(27.0, 17.0)), Some(Button::Down));
        assert_eq!(button_at(PAD + vec2(5.0, 11.0)), Some(Button::Left));
        assert_eq!(button_at(PAD + vec2(50.0, 11.0)), Some(Button::Right));
        assert_eq!(button_at(SCREEN.0), None);
    }
}
