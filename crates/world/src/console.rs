//! The console of a rack: a drawer with a keyboard and a screen that folds up, and the log on
//! it. All servers in the rack share it, and it shows one at a time.
//!
//! Nothing here reads a log, nor knows who does.

use crate::{
    aim::along,
    clerk::{hidden, width},
    room::{Place, Quad},
};
use glam::{Vec2, Vec3, vec2};
use std::{collections::VecDeque, ops::Range};

/// How many letters fit on a row of the screen, and how many rows there are.
pub const COLUMNS: usize = 104;
pub const ROWS: usize = 27;
/// Before the text: the time.
pub const INDENT: usize = 9;

/// The screen, in metres.
pub const SCREEN: Vec2 = vec2(0.4, 0.225);
/// How much of the view it takes up once you are there.
const SHARE: Vec2 = vec2(0.82, 0.82);

/// As much of a message as anybody wants to read.
const LONGEST: usize = 4000;
/// So many lines are kept while new ones come in.
const MOST: usize = 20_000;
/// And so many if you go back through older ones.
const LIMIT: usize = 60_000;
/// With fewer than these above what you see, there should be more.
const AHEAD: i64 = 100;

// The drawer

/// Seconds for it to slide out and unfold.
pub const OPENS: f32 = 0.7;
/// How far its front comes out, and how far behind that the screen is hinged.
const OUT: f32 = 0.41;
const DEEP: f32 = 0.27;
/// How wide what the keys are on is.
pub const TRAY: f32 = 0.43;
/// What the lid has around the screen, at the sides and above and below.
pub const EDGE: Vec2 = vec2(0.012, 0.008);
/// Between the hinge and the screen.
const RIM: f32 = 0.008;

/// The drawer on its way out or in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawer {
    /// Its front, which is as large as the slot that it is in.
    pub front: Place,
    /// How far that is from there.
    pub out: f32,
    /// What its keys are on.
    pub top: f32,
    /// The screen, and which way is up on it.
    pub screen: Quad,
    /// Out of the screen, towards you.
    pub faces: Vec3,
}

fn eased(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Drawer {
    /// The one in this slot, `open` from 0 to 1. The screen unfolds once it is mostly out.
    pub fn of(slot: &Place, open: f32) -> Drawer {
        let out = OUT * eased(open / 0.55);
        let turned = eased((open - 0.45) / 0.55) * std::f32::consts::FRAC_PI_2;
        let (sin, cos) = turned.sin_cos();
        let normal = slot.normal();
        let top = slot.centre.y - 0.004;
        let hinge = (slot.centre + normal * (out - DEEP)).with_y(top + 0.008);
        let up = normal * cos + Vec3::Y * sin;
        let faces = normal * sin - Vec3::Y * cos;
        Drawer {
            front: slot.raised(out),
            out,
            top,
            screen: Quad {
                centre: hinge + up * (RIM + SCREEN.y / 2.0),
                across: slot.right() * SCREEN.x,
                down: -up * SCREEN.y,
            },
            faces,
        }
    }

    /// Whether this way ends at the drawer, and not at what is behind it.
    pub fn is_met(&self, slot: &Place, from: Vec3, way: Vec3) -> bool {
        let lid = Place {
            centre: self.screen.centre,
            size: SCREEN + EDGE * 2.0,
            ..*slot
        };
        // What the keys are on lies flat.
        let down = (self.top - from.y) / way.y;
        let at = from + way * down - slot.centre;
        let tray = down > 0.0
            && (0.0..=self.out).contains(&at.dot(slot.normal()))
            && at.dot(slot.right()).abs() <= TRAY / 2.0;
        tray || along(from, way, [lid, self.front]).is_some()
    }

    /// The screen once it is open, which is upright.
    pub fn screen(slot: &Place) -> Place {
        Place {
            centre: Drawer::of(slot, 1.0).screen.centre,
            size: SCREEN,
            ..*slot
        }
    }
}

/// How many pixels of a view the screen takes up.
pub fn pixels(view: Vec2) -> Vec2 {
    (SCREEN * (view * SHARE / SCREEN).min_element()).round()
}

// What is in the log

/// How much a line matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Level {
    Plain,
    /// From systemd itself, about the unit.
    Systemd,
    Warning,
    Error,
}

/// When something was written.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct When {
    /// Such as `10:09:12`.
    pub time: String,
    /// Such as `Thursday, 31 December`.
    pub day: String,
    /// Which start of the computer that was after.
    pub boot: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    when: When,
    level: Level,
    /// With the time in front of it.
    text: String,
    /// Its rows, as bytes of the text.
    rows: Vec<Range<usize>>,
    /// Where in the log it is, for whoever reads that.
    pub place: String,
    /// What is above it, if anything is new since the line before.
    head: Option<String>,
}

impl Line {
    /// `who` wrote it. A message may be anything at all.
    pub fn new(when: When, level: Level, who: &str, message: &str, place: String) -> Line {
        let (who, message) = (clean(who).replace('\n', " "), clean(message));
        let who = if who.is_empty() {
            String::new()
        } else {
            format!("{who}: ")
        };
        let mut text = format!("{:<8} {who}", when.time);
        let first = text.len();
        text.push_str(message.trim_end());
        if let Some((end, _)) = text[first..].char_indices().nth(LONGEST) {
            text.truncate(first + end);
            text.push('…');
        }
        let rows = broken(&text);
        Line {
            when,
            level,
            text,
            rows,
            place,
            head: None,
        }
    }

    fn high(&self) -> usize {
        usize::from(self.head.is_some()) + self.rows.len()
    }

    /// What to write above it, after this one.
    fn head_after(&self, before: Option<&Line>) -> Option<String> {
        let When { day, boot, .. } = &self.when;
        match before.map(|before| &before.when) {
            Some(before) if before.boot != *boot => Some(format!("{day}, the computer started")),
            Some(before) if before.day == *day => None,
            _ => Some(day.clone()),
        }
    }

    /// Where this is in it, all of it in lower case.
    fn matches(&self, sought: &str) -> Vec<Range<usize>> {
        let text: String = self.text.chars().map(low).collect();
        let all = text.match_indices(sought);
        all.map(|(at, _)| at..at + sought.len()).collect()
    }

    fn has(&self, sought: &str) -> bool {
        let text: String = self.text.chars().map(low).collect();
        text.contains(sought)
    }
}

/// In lower case, if that takes no more or less room.
fn low(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(one), None) if one.len_utf8() == c.len_utf8() => one,
        _ => c,
    }
}

/// Without what would tell a terminal to do something, or write backwards.
fn clean(text: &str) -> String {
    let mut all = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.peek() {
                // Up to the letter that ends it.
                Some('[') => {
                    chars.next();
                    while chars.next_if(|c| matches!(c, ' '..='?')).is_some() {}
                    chars.next_if(|c| matches!(c, '@'..='~'));
                }
                // A title or a link, up to a bell or another of these.
                Some(']') => {
                    while chars
                        .next_if(|c| !matches!(c, '\u{7}' | '\u{1b}' | '\n'))
                        .is_some()
                    {}
                    if chars.next_if_eq(&'\u{1b}').is_some() {
                        chars.next_if_eq(&'\\');
                    } else {
                        chars.next_if_eq(&'\u{7}');
                    }
                }
                _ => {}
            },
            '\n' => all.push('\n'),
            '\t' => all.push_str("    "),
            c if c.is_control() || hidden(c) => {}
            c => all.push(c),
        }
    }
    all
}

/// Where a text breaks: at the edge of the screen, as columns of numbers should stay together,
/// and where it has an end of line itself.
fn broken(text: &str) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let (mut from, mut used) = (0, 0);
    for (at, c) in text.char_indices() {
        if c == '\n' {
            rows.push(from..at);
            (from, used) = (at + 1, INDENT);
        } else {
            if used + width(c) > COLUMNS {
                rows.push(from..at);
                (from, used) = (at, INDENT);
            }
            used += width(c);
        }
    }
    rows.push(from..text.len());
    rows
}

/// A row of the screen.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Row {
    /// Another day, or another start of the computer.
    Head(String),
    Text {
        /// The first row of a line, which starts with the time.
        first: bool,
        level: Level,
        text: String,
        /// From which column on, and how many, something is that you search for.
        marks: Vec<(usize, usize)>,
        /// It is the line that you have gone to.
        chosen: bool,
    },
}

/// The line with this number, and how far down that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Spot {
    line: i64,
    row: usize,
}

/// What you look for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Find {
    typed: String,
    typing: bool,
    /// The numbers of the lines that have it, the oldest first.
    found: VecDeque<i64>,
    /// The one you are at.
    at: Option<i64>,
    /// None so far, and older lines may have it.
    seeks: bool,
}

/// What the bar at the bottom says.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Bar {
    /// New lines push the others up.
    Follows,
    /// It stands still, and so many have come in since.
    Paused(usize),
    /// You type what to search for.
    Typing,
}

/// The log of one unit, or the part of it that we have, and which rows of it you see.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Log {
    lines: VecDeque<Line>,
    /// The number of the first of them. Older ones have smaller numbers.
    first: i64,
    /// The topmost row, unless it follows.
    top: Option<Spot>,
    /// How many have come in since it stopped following.
    fresh: usize,
    /// There is nothing older.
    whole: bool,
    /// New ones were left out, as there are so many.
    gap: bool,
    find: Option<Find>,
}

impl Log {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    fn end(&self) -> i64 {
        self.first + self.lines.len() as i64
    }

    fn line(&self, number: i64) -> Option<&Line> {
        let at = usize::try_from(number - self.first).ok()?;
        self.lines.get(at)
    }

    fn high(&self, number: i64) -> usize {
        self.line(number).map_or(0, Line::high)
    }

    fn start(&self) -> Spot {
        Spot {
            line: self.first,
            row: 0,
        }
    }

    /// So many rows further down, or up. It ends at the first row and after the last.
    fn step(&self, from: Spot, by: isize) -> Spot {
        let Spot { mut line, mut row } = from;
        let mut left = by.unsigned_abs();
        if by < 0 {
            while left > row {
                if line <= self.first {
                    return self.start();
                }
                left -= row + 1;
                line -= 1;
                row = self.high(line).saturating_sub(1);
            }
            return Spot {
                line,
                row: row - left,
            };
        }
        while line < self.end() {
            let below = self.high(line) - row;
            if left < below {
                return Spot {
                    line,
                    row: row + left,
                };
            }
            left -= below;
            (line, row) = (line + 1, 0);
        }
        Spot { line, row: 0 }
    }

    /// The topmost row if you see the last one.
    fn bottom(&self) -> Spot {
        let end = Spot {
            line: self.end(),
            row: 0,
        };
        self.step(end, -(ROWS as isize))
    }

    fn top(&self) -> Spot {
        self.top.unwrap_or_else(|| self.bottom())
    }

    pub fn follows(&self) -> bool {
        self.top.is_none()
    }

    /// Stand still with this row at the top.
    fn stand(&mut self, at: Spot) {
        if self.top.is_none() {
            self.fresh = 0;
        }
        self.top = Some(at);
    }

    /// Scroll by so many rows. At the end it follows again. Says whether anything moved.
    pub fn scroll(&mut self, by: isize) -> bool {
        let from = self.top();
        let to = self.step(from, by);
        if to >= self.bottom() {
            return self.follow();
        }
        self.stand(to);
        to != from
    }

    /// Go to the oldest line that we have.
    pub fn to_start(&mut self) -> bool {
        self.scroll(isize::MIN / 2)
    }

    /// Go to the newest, and stay there. Says whether it did not yet.
    pub fn follow(&mut self) -> bool {
        self.fresh = 0;
        self.top.take().is_some()
    }

    /// It has to be read again from its end, as you want to follow and there is a gap.
    pub fn is_torn(&self) -> bool {
        self.gap && self.follows()
    }

    /// These have come in.
    pub fn add(&mut self, lines: Vec<Line>) {
        for mut line in lines {
            if self.lines.len() >= LIMIT {
                // What goes now would only be looked for again.
                if let Some(find) = &mut self.find {
                    find.seeks = false;
                }
                self.gap |= !self.shorten();
            }
            self.fresh += usize::from(self.top.is_some());
            if self.gap {
                continue;
            }
            line.head = line.head_after(self.lines.back());
            let number = self.end();
            if let Some(find) = &mut self.find
                && !find.typed.is_empty()
                && line.has(&find.typed)
            {
                find.found.push_back(number);
            }
            self.lines.push_back(line);
        }
        // While it looks further back it needs what it has found so far.
        if self.follows() && !self.is_seeking() && self.lines.len() > MOST {
            self.forget(self.lines.len() - MOST);
        }
    }

    /// Forget what is far above what you see. Says whether there was any.
    fn shorten(&mut self) -> bool {
        let above = (self.top().line - self.first - 2 * AHEAD).max(0) as usize;
        self.forget(above.min(MOST));
        above > 0
    }

    fn forget(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        self.lines.drain(..count);
        self.first += count as i64;
        self.whole = false;
        let first = self.first;
        if let Some(line) = self.lines.front_mut() {
            line.head = line.head_after(None);
        }
        if let Some(find) = &mut self.find {
            while find.found.front().is_some_and(|line| *line < first) {
                find.found.pop_front();
            }
            find.at.take_if(|at| *at < first);
        }
    }

    /// The place before which there may be older lines, if you are close to needing them.
    pub fn wants_older(&self) -> Option<&str> {
        let seeks = self.find.as_ref().is_some_and(|find| find.seeks);
        let near = self.top().line - self.first < AHEAD;
        let room = self.lines.len() < LIMIT;
        let first = self.lines.front()?;
        (!self.whole && room && (seeks || near)).then_some(&*first.place)
    }

    /// These are right before the line that was at this place, and `whole` if there are no
    /// others.
    pub fn add_older(&mut self, before: &str, mut lines: Vec<Line>, whole: bool) {
        // By now another may be the first.
        if self.lines.front().is_none_or(|line| line.place != before) {
            return;
        }
        for at in 0..lines.len() {
            let (done, rest) = lines.split_at_mut(at);
            rest[0].head = rest[0].head_after(done.last());
        }
        self.whole = whole;
        if let Some(last) = lines.last() {
            let old = self.first;
            let front = &mut self.lines[0];
            let was = front.high();
            front.head = front.head_after(Some(last));
            let lost = was - front.high();
            if let Some(top) = self.top.as_mut().filter(|top| top.line == old) {
                top.row = top.row.saturating_sub(lost);
            }
        }
        for line in lines.into_iter().rev() {
            self.first -= 1;
            if let Some(find) = &mut self.find
                && !find.typed.is_empty()
                && line.has(&find.typed)
            {
                find.found.push_front(self.first);
            }
            self.lines.push_front(line);
        }
        let Some(find) = self.find.as_mut().filter(|find| find.seeks) else {
            return;
        };
        // The newest of those that it did not have before.
        let at = find.at.unwrap_or(i64::MAX);
        let next = find.found.iter().rev().find(|line| **line < at).copied();
        find.seeks = next.is_none() && !whole && self.lines.len() < LIMIT;
        if let Some(next) = next {
            self.go_to(next);
        }
    }

    // Searching

    /// Start to type what to look for.
    pub fn search(&mut self) {
        self.find = Some(Find {
            typing: true,
            ..Find::default()
        });
    }

    pub fn is_typing(&self) -> bool {
        self.find.as_ref().is_some_and(|find| find.typing)
    }

    pub fn is_seeking(&self) -> bool {
        self.find.as_ref().is_some_and(|find| find.seeks)
    }

    pub fn type_letter(&mut self, letter: char) {
        if let Some(find) = &mut self.find {
            find.typed.push(low(letter));
            self.look();
        }
    }

    pub fn rub_out(&mut self) {
        if let Some(find) = &mut self.find {
            find.typed.pop();
            self.look();
        }
    }

    /// That is all of it. Nothing at all is no search.
    pub fn done_typing(&mut self) {
        if let Some(find) = &mut self.find {
            find.typing = false;
        }
        self.find.take_if(|find| find.typed.is_empty());
    }

    /// Stop searching. Says whether you were.
    pub fn stop_search(&mut self) -> bool {
        self.find.take().is_some()
    }

    /// Find all that we have, and go to the newest.
    fn look(&mut self) {
        let Some(find) = &mut self.find else {
            return;
        };
        find.at = None;
        find.seeks = false;
        find.found.clear();
        if find.typed.is_empty() {
            return;
        }
        let lines = (self.first..).zip(&self.lines);
        let found = lines.filter(|(_, line)| line.has(&find.typed));
        find.found = found.map(|(number, _)| number).collect();
        match find.found.back().copied() {
            Some(newest) => self.go_to(newest),
            None => find.seeks = !self.whole && !self.lines.is_empty(),
        }
    }

    /// The next older line that has it, or a newer one. Says whether there is one, or may be.
    pub fn next(&mut self, older: bool) -> bool {
        let Some(find) = self.find.as_mut().filter(|find| !find.typed.is_empty()) else {
            return false;
        };
        let mut found = find.found.iter().copied();
        let next = match (find.at, older) {
            (None, _) => found.next_back(),
            (Some(at), true) => found.rfind(|line| *line < at),
            (Some(at), false) => found.find(|line| *line > at),
        };
        if let Some(next) = next {
            self.go_to(next);
            return true;
        }
        find.seeks = older && !self.whole && self.lines.len() < LIMIT;
        find.seeks
    }

    /// Have this line in the middle, and stand still.
    fn go_to(&mut self, line: i64) {
        if let Some(find) = &mut self.find {
            find.at = Some(line);
            find.seeks = false;
        }
        let top = self.step(Spot { line, row: 0 }, -(ROWS as isize / 2));
        self.stand(top.min(self.bottom()));
    }

    // What you see

    pub fn rows(&self) -> Vec<Row> {
        let Spot { line, row } = self.top();
        let find = self.find.as_ref().filter(|find| !find.typed.is_empty());
        let mut all = Vec::new();
        let mut number = line;
        while let Some(line) = self.line(number).filter(|_| all.len() < ROWS + row) {
            let head = line.head.iter().map(|head| Row::Head(head.clone()));
            all.extend(head);
            let matches = find.map_or_else(Vec::new, |find| line.matches(&find.typed));
            let chosen = find.is_some_and(|find| find.at == Some(number));
            for (i, row) in line.rows.iter().enumerate() {
                let text = &line.text[row.clone()];
                let marks = matches.iter().filter_map(|found| {
                    let (from, to) = (found.start.max(row.start), found.end.min(row.end));
                    let wide = |range: Range<usize>| -> usize {
                        line.text[range].chars().map(width).sum()
                    };
                    (from < to).then(|| (wide(row.start..from), wide(from..to)))
                });
                all.push(Row::Text {
                    first: i == 0,
                    level: line.level,
                    text: text.to_owned(),
                    marks: marks.collect(),
                    chosen,
                });
            }
            number += 1;
        }
        all.drain(..row.min(all.len()));
        all.truncate(ROWS);
        all
    }

    pub fn bar(&self) -> Bar {
        match self.top {
            _ if self.is_typing() => Bar::Typing,
            None => Bar::Follows,
            Some(_) => Bar::Paused(self.fresh),
        }
    }

    /// What is searched for, and how that goes.
    pub fn searched(&self) -> Option<String> {
        let find = self.find.as_ref()?;
        let Find { typed, found, .. } = find;
        Some(match find.at {
            _ if typed.is_empty() => String::new(),
            _ if find.seeks => format!("{typed}   looking further back"),
            Some(at) => {
                let number = found.iter().take_while(|line| **line <= at).count();
                format!("{typed}   {number} of {}", found.len())
            }
            None => format!("{typed}   not found"),
        })
    }

    /// From where to where what you see is of what we have, from 0 to 1.
    pub fn slider(&self) -> Option<[f32; 2]> {
        let (top, all) = (self.top(), self.lines.len() as f32);
        if top == self.start() && self.top() >= self.bottom() {
            return None;
        }
        let from = (top.line - self.first) as f32;
        let to = (self.step(top, ROWS as isize).line - self.first) as f32;
        Some([from / all, to / all])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(number: usize, day: &str, boot: &str, text: &str) -> Line {
        let when = When {
            time: format!("10:{:02}:{:02}", number / 60 % 60, number % 60),
            day: day.into(),
            boot: boot.into(),
        };
        Line::new(when, Level::Plain, "tea", text, number.to_string())
    }

    fn line(number: usize) -> Line {
        said(number, "Monday", "a", &format!("cup {number}."))
    }

    fn lines(numbers: Range<usize>) -> Vec<Line> {
        numbers.map(line).collect()
    }

    fn log(numbers: Range<usize>) -> Log {
        let mut log = Log::default();
        log.add(lines(numbers));
        log
    }

    /// What is on the screen, without the times.
    fn shown(log: &Log) -> Vec<String> {
        let text = |row| match row {
            Row::Head(head) => format!("# {head}"),
            Row::Text {
                first: true, text, ..
            } => text[INDENT..].to_owned(),
            Row::Text { text, .. } => text,
        };
        log.rows().into_iter().map(text).collect()
    }

    fn ends(log: &Log) -> [String; 2] {
        let all = shown(log);
        [all[0].clone(), all[all.len() - 1].clone()]
    }

    #[test]
    fn it_follows_until_you_scroll_up() {
        let mut log = log(0..100);
        assert_eq!(ends(&log), ["tea: cup 73.", "tea: cup 99."]);
        log.add(lines(100..101));
        assert_eq!(ends(&log), ["tea: cup 74.", "tea: cup 100."]);
        assert_eq!(log.bar(), Bar::Follows);

        assert!(log.scroll(-3));
        assert_eq!(ends(&log), ["tea: cup 71.", "tea: cup 97."]);
        log.add(lines(101..105));
        assert_eq!(ends(&log), ["tea: cup 71.", "tea: cup 97."]);
        assert_eq!(log.bar(), Bar::Paused(4));
        log.scroll(6);
        assert_eq!(log.bar(), Bar::Paused(4));
        log.scroll(1);
        assert_eq!(log.bar(), Bar::Follows);
        assert_eq!(ends(&log)[1], "tea: cup 104.");

        assert!(log.to_start());
        assert_eq!(ends(&log)[0], "# Monday");
        assert!(!log.to_start() && !log.scroll(-1));
        assert!(log.follow() && !log.follow());
    }

    #[test]
    fn a_short_log_starts_at_the_top() {
        let mut log = log(0..3);
        assert_eq!(shown(&log).len(), 4);
        assert!(!log.scroll(-1) && log.follows() && log.slider().is_none());
        assert!(!log.scroll(5));
        assert!(Log::default().rows().is_empty() && Log::default().wants_older().is_none());
        assert!(!Log::default().scroll(-3));
    }

    #[test]
    fn long_lines_go_on_below() {
        let text = format!("{}\nand  more\n", "x".repeat(200));
        let line = said(0, "Monday", "a", &text);
        let rows: Vec<usize> = line.rows.iter().map(|row| row.len()).collect();
        assert_eq!(rows, [COLUMNS, 95, 15, 9]);
        let endless = said(0, "Monday", "a", &"名".repeat(10_000));
        assert!(endless.text.chars().count() < LONGEST + 20);
        for row in &endless.rows {
            let wide: usize = endless.text[row.clone()].chars().map(width).sum();
            assert!(wide <= COLUMNS);
        }
        // You can stop in the middle of one.
        let mut log = Log::default();
        log.add(vec![said(0, "Monday", "a", &"ab ".repeat(2000))]);
        log.add(lines(1..3));
        assert_eq!(shown(&log).len(), ROWS);
        assert!(log.scroll(-1));
        assert_eq!(ends(&log)[1], "tea: cup 1.");
    }

    #[test]
    fn nothing_in_it_tells_a_terminal_anything() {
        for (odd, expected) in [
            ("\u{1b}[1;31mred\u{1b}[0m!", "red!"),
            ("\u{1b}]0;title\u{7}after", "after"),
            ("\u{1b}]8;;http://a\u{1b}\\link", "link"),
            ("a\tb\r\u{8}", "a    b"),
            ("\u{202e}txt.exe", "txt.exe"),
            ("\u{1b}", ""),
            ("\u{1b}[", ""),
            ("\u{1b}[31", ""),
        ] {
            assert_eq!(clean(odd), expected, "{odd:?}");
        }
    }

    #[test]
    fn older_lines_do_not_move_what_you_see() {
        let mut log = log(1000..1300);
        assert_eq!(log.wants_older(), None);
        log.scroll(-250);
        assert_eq!(log.wants_older(), Some("1000"));
        log.to_start();
        log.scroll(2);
        let seen = shown(&log);
        log.add_older("1000", lines(500..1000), false);
        assert_eq!(shown(&log), seen);
        log.scroll(-1);
        assert_eq!(ends(&log)[0], "tea: cup 1000.");
        // The day was over it only as it was the first.
        log.scroll(-1);
        assert_eq!(ends(&log)[0], "tea: cup 999.");
        // Too late: there are others before that now.
        let same = log.clone();
        log.add_older("1000", lines(0..500), true);
        assert_eq!(log, same);
        log.add_older("500", lines(0..500), true);
        log.to_start();
        assert_eq!(log.wants_older(), None);
        assert_eq!(ends(&log), ["# Monday", "tea: cup 25."]);
    }

    #[test]
    fn it_says_when_a_day_or_the_computer_starts() {
        let mut log = Log::default();
        log.add(vec![
            said(2, "Monday", "a", "two"),
            said(3, "Tuesday", "a", "three"),
            said(4, "Tuesday", "b", "four"),
        ]);
        log.add_older("2", vec![said(1, "Monday", "a", "one")], true);
        let expected = [
            "# Monday",
            "tea: one",
            "tea: two",
            "# Tuesday",
            "tea: three",
            "# Tuesday, the computer started",
            "tea: four",
        ];
        assert_eq!(shown(&log), expected);
    }

    #[test]
    fn it_finds_what_you_type() {
        let mut log = log(0..300);
        log.search();
        assert!(log.is_typing());
        "CUP 1".chars().for_each(|c| log.type_letter(c));
        // 1, 10 to 19 and 100 to 199.
        assert_eq!(log.searched().unwrap(), "cup 1   111 of 111");
        assert!(shown(&log).contains(&"tea: cup 199.".into()));
        assert!(!log.follows());
        log.type_letter('.');
        assert_eq!(log.searched().unwrap(), "cup 1.   1 of 1");
        log.rub_out();
        log.done_typing();
        assert!(log.next(true));
        assert_eq!(log.searched().unwrap(), "cup 1   110 of 111");
        assert!(log.next(false) && !log.next(false));
        let chosen = log.rows().into_iter().find_map(|row| match row {
            Row::Text {
                chosen: true,
                marks,
                text,
                ..
            } => Some((marks, text)),
            _ => None,
        });
        let (marks, text) = chosen.unwrap();
        assert_eq!(text, "10:03:19 tea: cup 199.");
        assert_eq!(marks, [(14, 5)]);
        // What comes in is found, too.
        log.add(vec![said(300, "Monday", "a", "cup 1 again")]);
        assert_eq!(log.searched().unwrap(), "cup 1   111 of 112");
        assert!(log.stop_search() && !log.stop_search());
        assert!(!log.next(true));
    }

    #[test]
    fn it_looks_for_it_in_older_lines() {
        let mut log = log(1000..1100);
        log.search();
        "cup 7.".chars().for_each(|c| log.type_letter(c));
        assert!(log.is_seeking());
        assert_eq!(log.searched().unwrap(), "cup 7.   looking further back");
        assert_eq!(log.wants_older(), Some("1000"));
        log.add_older("1000", lines(500..1000), false);
        assert!(log.is_seeking());
        log.add_older("500", lines(0..500), true);
        assert!(!log.is_seeking() && !log.follows());
        assert!(shown(&log).contains(&"tea: cup 7.".into()));
        assert!(!log.next(true));
        log.type_letter('!');
        assert_eq!(log.searched().unwrap(), "cup 7.!   not found");
    }

    /// What was fetched is not forgotten again because of what comes in meanwhile.
    #[test]
    fn a_search_in_a_busy_log_comes_to_an_end() {
        for (oldest, found) in [(30_000, true), (100_000, false)] {
            let mut log = self::log(oldest..oldest + 500);
            log.search();
            "cup 7.".chars().for_each(|c| log.type_letter(c));
            // The first letters were in the newest line, where it stood still.
            log.follow();
            assert!(log.is_seeking());
            let (mut first, mut last) = (oldest, oldest + 500);
            let mut times = 0;
            while log.is_seeking() {
                let before = log.wants_older().unwrap().to_owned();
                assert_eq!(before, first.to_string());
                log.add(lines(last..last + 1));
                last += 1;
                log.add_older(&before, lines(first - 1000..first), first == 1000);
                first -= 1000;
                times += 1;
                assert!(times < 100 && log.lines.len() <= LIMIT + 1000);
            }
            assert_eq!(shown(&log).contains(&"tea: cup 7.".into()), found);
            log.add(lines(last..last + 1));
            let most = if found { LIMIT } else { MOST };
            assert!(log.lines.len() <= most);
        }
    }

    #[test]
    fn a_match_goes_on_in_the_next_row() {
        let mut log = Log::default();
        log.add(vec![said(0, "Monday", "a", &"ab".repeat(60))]);
        log.search();
        "abab".chars().for_each(|c| log.type_letter(c));
        let marks: Vec<_> = log
            .rows()
            .into_iter()
            .filter_map(|row| match row {
                Row::Text { marks, text, .. } => Some((marks, text)),
                Row::Head(_) => None,
            })
            .collect();
        for (marks, text) in marks {
            let wide = text.chars().count();
            assert!(marks.iter().all(|(from, long)| from + long <= wide));
        }
    }

    #[test]
    fn it_never_keeps_too_many() {
        let mut log = Log::default();
        for start in 0..6 {
            log.add(lines(start * 5000..(start + 1) * 5000));
        }
        assert_eq!(log.lines.len(), MOST);
        assert_eq!(ends(&log)[1], "tea: cup 29999.");
        // Those that are gone can be had again.
        log.to_start();
        assert_eq!(log.wants_older(), Some("10000"));

        // While you stand still they pile up, but not for ever.
        let seen = shown(&log);
        log.add(lines(30_000..90_000));
        assert_eq!(shown(&log), seen);
        assert!(log.lines.len() <= LIMIT && !log.is_torn());
        assert_eq!(log.bar(), Bar::Paused(60_000));
        log.follow();
        assert!(log.is_torn());

        let mut log = self::log(0..MOST);
        log.scroll(-1);
        let seen = shown(&log);
        log.add(lines(MOST..3 * MOST + 10));
        assert!(log.lines.len() <= LIMIT && shown(&log) == seen);
        log.follow();
        assert!(!log.is_torn());
    }

    #[test]
    fn the_screen_folds_up_in_front_of_the_servers() {
        let slot = Place {
            centre: Vec3::new(1.0, 1.1, 0.9),
            angle: 0.0,
            size: vec2(crate::hall::FRONT, crate::hall::UNIT),
        };
        let shut = Drawer::of(&slot, 0.0);
        assert!(shut.out == 0.0 && shut.front == slot);
        assert!(shut.screen.centre.z < slot.centre.z, "it is all inside");
        let open = Drawer::of(&slot, 1.0);
        let screen = Drawer::screen(&slot);
        assert!(open.faces.distance(Vec3::Z) < 1e-5);
        assert!(open.screen.down.distance(screen.quad().down) < 1e-5);
        assert!(open.screen.across.distance(screen.quad().across) < 1e-5);
        // No server that sticks out goes through it.
        assert!(screen.centre.z - slot.centre.z > crate::hall::MARKED + 0.01);
        assert!(screen.centre.y - SCREEN.y / 2.0 > slot.centre.y);
        // You do not see through it, and do see past it.
        let eye = screen.centre + Vec3::Z * 0.4;
        let met = |x: f32, y: f32| {
            let to = screen.centre + Vec3::new(x, y, 0.0);
            open.is_met(&slot, eye, (to - eye).normalize())
        };
        assert!(met(0.0, 0.0) && met(0.0, SCREEN.y / 2.0 + 0.005));
        assert!(met(0.0, -SCREEN.y / 2.0 - 0.02), "its keys");
        assert!(!met(0.0, SCREEN.y / 2.0 + 0.02) && !met(SCREEN.x / 2.0 + 0.03, 0.0));
        // Nor does it take up more than the view.
        for view in [vec2(1920.0, 1080.0), vec2(800.0, 1200.0)] {
            let size = pixels(view);
            assert!(size.cmplt(view).all());
            assert!((size.x / size.y - SCREEN.x / SCREEN.y).abs() < 0.01);
        }
    }
}
