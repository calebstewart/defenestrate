//! The directory board in a lift: every place it goes, narrowed by typing.

use crate::room::{Look, Place, Stop};
use glam::{Vec2, vec2, vec3};
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    ops::Range,
    path::PathBuf,
};

/// How many names show at once.
pub const ROWS: usize = 14;
/// Its size on the wall, in metres.
pub const BOARD: Vec2 = vec2(1.1, 1.0);
/// The height of its middle, and of your eyes in front of it.
pub const LEVEL: f32 = 1.5;
/// Where the first name starts and how much each takes, as shares of the
/// board's height.
pub const FIRST_ROW: f32 = 0.13;
pub const ROW: f32 = 0.052;
/// The names' left and right ends, as shares of its width.
pub const LEFT: f32 = 0.036;
pub const RIGHT: f32 = 0.946;

/// The board on the panel at the end of a car.
pub fn on_panel(panel: &Place) -> Place {
    let raised = panel.raised(0.02);
    Place {
        centre: vec3(raised.centre.x, LEVEL, raised.centre.z),
        size: BOARD,
        ..raised
    }
}

#[derive(Debug, Clone, Default)]
pub struct Board {
    query: String,
    /// The stops that match, by number.
    shown: Vec<usize>,
    /// Which of those is highlighted, and which is at the top.
    picked: usize,
    first: usize,
    /// Why the lift is not moving.
    refusal: Option<String>,
    /// Directories that turned out to be locked.
    locked: HashSet<OsString>,
}

/// What there is to see on the board.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub query: String,
    /// How many names match, and how many there are.
    pub matching: usize,
    pub all: usize,
    pub rows: Vec<Row>,
    pub refusal: Option<String>,
    /// The part of the names in view, from 0 to 1, unless all are.
    pub part: Option<(f32, f32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// With a slash after a directory.
    pub name: String,
    /// The part of the name that was typed, in bytes.
    pub found: Option<Range<usize>>,
    /// A symlink's target.
    pub to: Option<PathBuf>,
    pub look: Look,
    pub picked: bool,
    pub locked: bool,
}

impl Board {
    /// The board as you find it, with `last` highlighted if it is there.
    pub fn new(stops: &[Stop], last: Option<&OsStr>) -> Board {
        let mut board = Board::default();
        board.search(stops);
        board.highlight(stops, last);
        board
    }

    /// The directory changed: keep what was typed and highlighted.
    pub fn follow(&mut self, old: &[Stop], stops: &[Stop]) {
        let name = self.picked(old).map(|stop| stop.name.clone());
        self.refusal = None;
        self.search(stops);
        self.highlight(stops, name.as_deref());
    }

    fn highlight(&mut self, stops: &[Stop], name: Option<&OsStr>) {
        let find = |name| self.shown.iter().position(|i| stops[*i].name == name);
        if let Some(at) = name.and_then(find) {
            self.picked = at;
            // In the middle, to show what it is among.
            self.scroll_to(at.saturating_sub(ROWS / 2));
        }
    }

    /// The highlighted stop.
    pub fn picked<'a>(&self, stops: &'a [Stop]) -> Option<&'a Stop> {
        stops.get(*self.shown.get(self.picked)?)
    }

    pub fn put(&mut self, c: char, stops: &[Stop]) {
        if !c.is_control() {
            self.query.push(c);
            self.search(stops);
        }
    }

    pub fn erase(&mut self, stops: &[Stop]) {
        if self.query.pop().is_some() {
            self.search(stops);
        }
    }

    /// Start over. False if there was nothing to clear.
    pub fn clear(&mut self, stops: &[Stop]) -> bool {
        let typed = !self.query.is_empty();
        self.query.clear();
        self.search(stops);
        typed
    }

    fn search(&mut self, stops: &[Stop]) {
        self.refusal = None;
        (self.picked, self.first) = (0, 0);
        if self.query.is_empty() {
            self.shown = (0..stops.len()).collect();
            return;
        }
        let query = lowercase(&self.query);
        let found = |i: &usize| find(&stops[*i].name.to_string_lossy(), &query);
        let matches = (0..stops.len()).filter_map(|i| Some((i, found(&i)?.start)));
        // Names that start with it first, otherwise in order.
        let (starting, containing): (Vec<_>, Vec<_>) = matches.partition(|(_, at)| *at == 0);
        self.shown = starting
            .into_iter()
            .chain(containing)
            .map(|m| m.0)
            .collect();
    }

    /// Move the highlight, bringing it into view.
    pub fn step(&mut self, by: isize) {
        self.refusal = None;
        let last = self.shown.len().saturating_sub(1);
        self.picked = self.picked.saturating_add_signed(by).min(last);
        let lowest = (self.picked + 1).saturating_sub(ROWS);
        self.scroll_to(self.first.clamp(lowest, self.picked));
    }

    /// Scroll, taking the highlight along if it would go out of view.
    pub fn scroll(&mut self, by: isize) {
        self.scroll_to(self.first.saturating_add_signed(by));
        let last = self.shown.len().min(self.first + ROWS).saturating_sub(1);
        self.picked = self.picked.clamp(self.first.min(last), last);
    }

    fn scroll_to(&mut self, first: usize) {
        self.first = first.min(self.shown.len().saturating_sub(ROWS));
    }

    /// Highlight the name at this point of the board. False if none is there.
    pub fn point(&mut self, at: Vec2) -> bool {
        let row = (at.y - FIRST_ROW) / ROW;
        if !(0.0..ROWS as f32).contains(&row) || !(LEFT..=RIGHT).contains(&at.x) {
            return false;
        }
        let index = self.first + row as usize;
        let there = index < self.shown.len();
        if there && index != self.picked {
            self.refusal = None;
            self.picked = index;
        }
        there
    }

    /// The highlighted stop cannot be reached, and this is why.
    pub fn refuse(&mut self, stops: &[Stop], why: String, locked: bool) {
        self.refusal = Some(why);
        if let Some(stop) = self.picked(stops).filter(|_| locked) {
            self.locked.insert(stop.name.clone());
        }
    }

    pub fn page(&self, stops: &[Stop]) -> Page {
        let query = lowercase(&self.query);
        let matching = self.shown.len();
        let shown = self.first..matching.min(self.first + ROWS);
        let row = |at: usize| {
            let stop = stops.get(self.shown[at])?;
            let mut name = stop.name.to_string_lossy().into_owned();
            let found = find(&name, &query).filter(|found| !found.is_empty());
            let directory = stop.look == Look::Plain;
            if directory {
                name.push('/');
            }
            Some(Row {
                name,
                found,
                to: (!directory).then(|| stop.to.clone()),
                look: stop.look,
                picked: at == self.picked,
                locked: self.locked.contains(&stop.name),
            })
        };
        let share = |at: usize| at as f32 / matching as f32;
        Page {
            query: self.query.clone(),
            matching,
            all: stops.len(),
            part: (matching > ROWS).then(|| (share(shown.start), share(shown.end))),
            rows: shown.filter_map(row).collect(),
            refusal: self.refusal.clone(),
        }
    }
}

fn lowercase(text: &str) -> Vec<char> {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// Where `query`, in lower case, first is in `name`, in any case. In bytes.
fn find(name: &str, query: &[char]) -> Option<Range<usize>> {
    let ends_at = |start: usize| {
        let mut left = query;
        for (at, c) in name[start..].char_indices() {
            if left.is_empty() {
                return Some(start + at);
            }
            for lower in c.to_lowercase() {
                // The end of the query may be only part of what one letter
                // becomes in lower case.
                match left.split_first() {
                    Some((first, rest)) if *first == lower => left = rest,
                    None => break,
                    _ => return None,
                }
            }
        }
        left.is_empty().then_some(name.len())
    };
    let mut starts = name.char_indices().map(|(at, _)| at);
    starts.find_map(|start| Some(start..ends_at(start)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stops(names: &[&str]) -> Vec<Stop> {
        let stop = |name: &&str| Stop {
            name: name.into(),
            to: format!("/x/{name}").into(),
            look: Look::Plain,
        };
        names.iter().map(stop).collect()
    }

    fn many(count: usize) -> Vec<Stop> {
        let names: Vec<String> = (0..count).map(|i| format!("d{i:04}")).collect();
        stops(&names.iter().map(String::as_str).collect::<Vec<_>>())
    }

    fn names(board: &Board, stops: &[Stop]) -> Vec<String> {
        let rows = board.page(stops).rows;
        rows.into_iter().map(|row| row.name).collect()
    }

    fn picked(board: &Board, stops: &[Stop]) -> String {
        let stop = board.picked(stops).unwrap();
        stop.name.to_string_lossy().into_owned()
    }

    #[test]
    fn typing_narrows_the_names() {
        let stops = stops(&["Cargo", "cat", "scare", "zebra"]);
        let mut board = Board::new(&stops, None);
        for c in "CA".chars() {
            board.put(c, &stops);
        }
        assert_eq!(names(&board, &stops), ["Cargo/", "cat/", "scare/"]);
        let page = board.page(&stops);
        assert_eq!(page.rows[2].found, Some(1..3));
        assert_eq!((page.matching, page.all), (3, 4));
        board.put('t', &stops);
        assert_eq!(names(&board, &stops), ["cat/"]);
        board.put('?', &stops);
        assert!(board.picked(&stops).is_none());
        board.step(1);
        board.erase(&stops);
        assert_eq!(picked(&board, &stops), "cat");
        assert!(board.clear(&stops));
        assert!(!board.clear(&stops));
        assert_eq!(names(&board, &stops).len(), 4);
    }

    #[test]
    fn finds_letters_of_any_length() {
        let find = |name, query| super::find(name, &lowercase(query));
        assert_eq!(find("Große Übung", "üb"), Some(7..10));
        // One letter that becomes two characters in lower case.
        assert_eq!(find("aİb", "i"), Some(1..3));
        assert_eq!(find("abc", "bcd"), None);
        assert_eq!(find("", "a"), None);
        assert_eq!(find("x", ""), Some(0..0));
    }

    #[test]
    fn the_highlight_stays_in_view() {
        let stops = many(100);
        let mut board = Board::new(&stops, None);
        let in_view = |board: &Board| board.page(&stops).rows.iter().any(|r| r.picked);
        for by in [1, 13, 1, 40, -7, isize::MAX, -1, isize::MIN] {
            board.step(by);
            assert!(in_view(&board), "after {by}");
        }
        assert_eq!(picked(&board, &stops), "d0000");
        for by in [3, 500, -4, -500] {
            board.scroll(by);
            assert!(in_view(&board), "after scrolling {by}");
            assert_eq!(board.page(&stops).rows.len(), ROWS);
        }
        // Nothing to scroll or step through.
        let mut empty = Board::new(&[], None);
        empty.step(3);
        empty.scroll(3);
        assert!(empty.page(&[]).rows.is_empty());
    }

    #[test]
    fn remembers_where_you_came_from() {
        let stops = many(100);
        let mut board = Board::new(&stops, Some("d0050".as_ref()));
        assert_eq!(picked(&board, &stops), "d0050");
        assert_eq!(board.page(&stops).rows[ROWS / 2].name, "d0050/");
        board.step(1);
        assert_eq!(picked(&board, &stops), "d0051");

        let fewer = &stops[20..];
        board.follow(&stops, fewer);
        assert_eq!(picked(&board, fewer), "d0051", "though others went");
        board.follow(fewer, &stops[..10]);
        assert_eq!(picked(&board, &stops[..10]), "d0000", "or it did");
    }

    #[test]
    fn pointing_picks_what_is_drawn_there() {
        let stops = many(20);
        let mut board = Board::new(&stops, None);
        board.scroll(2);
        assert!(board.point(vec2(0.5, FIRST_ROW + ROW * 3.5)));
        assert!(board.page(&stops).rows[3].picked);
        for outside in [vec2(0.5, 0.05), vec2(0.5, 0.95), vec2(0.99, 0.5)] {
            assert!(!board.point(outside));
        }
        assert!(board.page(&stops).rows[3].picked);
    }

    #[test]
    fn says_why_it_stays() {
        let stops = many(3);
        let mut board = Board::new(&stops, None);
        board.refuse(&stops, "locked".into(), true);
        assert!(board.page(&stops).refusal.is_some());
        board.step(1);
        let page = board.page(&stops);
        assert!(page.refusal.is_none());
        assert_eq!(page.rows.iter().filter(|r| r.locked).count(), 1);
        assert!(page.rows[0].locked);
    }
}
