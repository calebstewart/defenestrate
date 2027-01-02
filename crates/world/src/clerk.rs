//! Pam from the front office, of whom you only ever see an arm, and the permission slip on
//! her clipboard: where the board is, how words fit on the page, and what a password looks
//! like once it is a signature.
//!
//! It knows nothing of polkit. On the board and the page lengths are in units of their
//! own, from the top left and down. In the picture they are in pixels.

use glam::{Vec2, vec2};
use std::f32::consts::TAU;

/// The clipboard, and the page on it: where that begins, and its size.
pub const BOARD: Vec2 = vec2(600.0, 800.0);
pub const PAGE: (Vec2, Vec2) = (vec2(32.0, 62.0), vec2(536.0, 712.0));
/// The line to sign on, from there to there on the page, and how high a signature is.
pub const LINE: (Vec2, f32) = (vec2(36.0, 588.0), 464.0);
const LOOP: f32 = 40.0;
/// Where she holds the board, and which way her arm goes from there.
pub const GRIP: Vec2 = vec2(18.0, 610.0);
pub const ARM: Vec2 = vec2(-0.74, 0.67);

/// How long she takes to hold it out, and to bring it in front of you, in seconds.
const COMES: f32 = 0.35;
const LIFTS: f32 = 0.25;
/// How long a stamp shows before she leaves with it.
pub const STAMPED: f32 = 0.7;

/// How much of the picture's height the board takes while it waits, and up close. And how
/// much of the width it may take.
const WAITING: f32 = 0.42;
const CLOSE: f32 = 0.94;
const WIDEST: f32 = 0.9;
/// How far into the picture it reaches while it waits, in parts of its width.
const REACH: f32 = 0.235;
/// The same over a window that fills the screen, or leaves no room beside it.
const TIP: f32 = 0.018;
/// How askew she holds it out, in radians.
const ASKEW: f32 = -0.1;

/// Where she may hold it out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    Edge,
    /// Beside a window, which leaves this part of the picture's width free.
    Beside(f32),
    /// A window fills the screen.
    Tip,
    Nowhere,
}

impl Spot {
    fn reach(self) -> f32 {
        match self {
            Spot::Edge => REACH,
            Spot::Beside(free) => free.clamp(TIP, REACH),
            Spot::Tip => TIP,
            Spot::Nowhere => 0.0,
        }
    }
}

/// How far her arm is in, and how far up the slip is.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Arm {
    /// How far it reaches, in parts of the picture's width.
    reach: f32,
    /// From 0 to 1, when it is in front of you.
    up: f32,
}

impl Arm {
    /// Move on by `dt` seconds. True if that changed anything.
    pub fn work(&mut self, spot: Spot, up: bool, dt: f32) -> bool {
        let was = *self;
        let (to, by) = (spot.reach(), REACH * dt / COMES);
        self.reach += (to - self.reach).clamp(-by, by);
        let by = dt / LIFTS;
        self.up = (self.up + if up { by } else { -by }).clamp(0.0, 1.0);
        was != *self
    }

    /// Whether it has yet to get there.
    pub fn moving(&self, spot: Spot, up: bool) -> bool {
        self.reach != spot.reach() || self.up != if up { 1.0 } else { 0.0 }
    }

    /// Whether there is any of it to see.
    pub fn there(&self) -> bool {
        self.reach > 0.0 || self.up > 0.0
    }

    /// How far up it is, smoothly.
    pub fn up(&self) -> f32 {
        self.up * self.up * (3.0 - 2.0 * self.up)
    }

    /// You see nothing of her where you are now.
    pub fn hide(&mut self) {
        *self = Arm::default();
    }

    pub fn pose(&self, view: Vec2) -> Pose {
        let waits = view.y * WAITING / BOARD.y;
        let close = (view.y * CLOSE / BOARD.y).min(view.x * WIDEST / BOARD.x);
        // Its right corner, however askew it is, is as far in as she reaches.
        let half = Vec2::from_angle(ASKEW.abs()).dot(BOARD) / 2.0 * waits;
        let from = vec2(self.reach * view.x - half, view.y * 0.56);
        let up = self.up();
        Pose {
            middle: from.lerp(view / 2.0, up),
            scale: waits + (close - waits) * up,
            turn: ASKEW * (1.0 - up),
        }
    }
}

/// Where the board is in the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub middle: Vec2,
    /// Pixels to a unit.
    pub scale: f32,
    pub turn: f32,
}

impl Pose {
    /// A place on the board, in pixels.
    pub fn point(&self, on: Vec2) -> Vec2 {
        let off = (on - BOARD / 2.0) * self.scale;
        self.middle + Vec2::from_angle(self.turn).rotate(off)
    }

    /// The same for one on the page.
    pub fn on_page(&self, on: Vec2) -> Vec2 {
        self.point(PAGE.0 + on)
    }
}

/// What you typed, as a signature on the page's line: a loop for each character, which say
/// nothing of which those are.
pub fn scrawl(count: usize) -> Vec<Vec2> {
    const STEPS: usize = 10;
    let (from, wide) = LINE;
    let apart = (wide / (count as f32 + 1.0)).min(27.0);
    let mut line = Vec::with_capacity(count * STEPS + 1);
    for i in 0..count {
        // No two in a row are alike.
        let odd = (i * 7919 + 13) % 17;
        let high = LOOP * (0.45 + odd as f32 / 17.0 * 0.55);
        let round = apart * 0.62;
        for step in 0..STEPS {
            let share = step as f32 / STEPS as f32;
            let turn = TAU * share;
            line.push(vec2(
                from.x + 8.0 + (i as f32 + share) * apart + turn.sin() * round,
                from.y - 6.0 - (1.0 - turn.cos()) / 2.0 * high,
            ));
        }
    }
    if count > 0 {
        line.push(vec2(from.x + 8.0 + count as f32 * apart, from.y - 6.0));
    }
    line
}

/// Whether a character is not there to see, or turns the direction of writing.
pub fn hidden(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{feff}'
        | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// Something from elsewhere, without anything that could make it read as something else:
/// what controls a terminal, turns the direction of writing or is not there to see.
pub fn plain(text: &str, longest: usize) -> String {
    let words = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .map(|word| word.replace(hidden, ""));
    let words: Vec<String> = words.filter(|word| !word.is_empty()).collect();
    let text = words.join(" ");
    match text.char_indices().nth(longest) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

/// How much room a character takes, next to an ordinary one.
pub(crate) fn width(c: char) -> usize {
    // Those of East Asia, and pictures.
    let wide = matches!(c as u32, 0x1100..=0x11ff | 0x2e80..=0xa4cf | 0xac00..=0xd7a3
        | 0xf900..=0xfaff | 0xfe30..=0xfe6f | 0xff00..=0xff60 | 0x1f000..=0x3ffff);
    if wide { 2 } else { 1 }
}

/// Break plain text into lines of at most so many characters, between words if it can.
pub fn wrap(text: &str, columns: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let (mut line, mut used) = (String::new(), 0);
    for word in text.split(' ') {
        let long: usize = word.chars().map(width).sum();
        if used > 0 && used + 1 + long <= columns {
            line.push(' ');
            used += 1;
        } else if used > 0 {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        for c in word.chars() {
            if used + width(c) > columns {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            line.push(c);
            used += width(c);
        }
    }
    if used > 0 {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWS: [Vec2; 4] = [
        vec2(1280.0, 800.0),
        vec2(1920.0, 1080.0),
        vec2(800.0, 500.0),
        vec2(900.0, 1600.0),
    ];

    fn arm(spot: Spot, up: bool) -> Arm {
        let mut arm = Arm::default();
        while arm.moving(spot, up) {
            arm.work(spot, up, 0.016);
        }
        arm
    }

    fn corners(pose: &Pose) -> [Vec2; 4] {
        let (x, y) = (BOARD.x, BOARD.y);
        [vec2(0.0, 0.0), vec2(x, 0.0), BOARD, vec2(0.0, y)].map(|at| pose.point(at))
    }

    #[test]
    fn up_close_all_of_it_shows() {
        for view in VIEWS {
            let pose = arm(Spot::Edge, true).pose(view);
            for corner in corners(&pose) {
                assert!(corner.cmpge(Vec2::ZERO).all() && corner.cmple(view).all());
            }
        }
    }

    /// It may not cover more than its tip of the window you type in.
    #[test]
    fn it_reaches_no_farther_than_there_is_room() {
        for view in VIEWS {
            for (spot, free) in [
                (Spot::Edge, REACH),
                (Spot::Beside(0.1), 0.1),
                (Spot::Beside(0.9), REACH),
                (Spot::Tip, TIP),
            ] {
                let pose = arm(spot, false).pose(view);
                let right = corners(&pose)
                    .iter()
                    .map(|at| at.x)
                    .fold(f32::MIN, f32::max);
                assert!((right - free * view.x).abs() < 1.0, "{spot:?}: {right}");
            }
        }
        // However little that is, you see that she is there.
        assert!(arm(Spot::Beside(-0.01), false).there());
        assert!(!arm(Spot::Nowhere, false).there());
    }

    #[test]
    fn a_signature_stays_on_its_line() {
        assert!(scrawl(0).is_empty());
        for count in [1, 2, 8, 40, 600] {
            for at in scrawl(count) {
                assert!(at.x > LINE.0.x - 12.0 && at.x < LINE.0.x + LINE.1 + 12.0);
                assert!(at.y < LINE.0.y && at.y > LINE.0.y - LOOP - 7.0);
            }
        }
    }

    #[test]
    fn what_others_say_is_made_plain() {
        for (text, wanted) in [
            (" Set\tthe  time\n", "Set the time"),
            ("a\u{202e}b\u{2066}c\u{200b}", "abc"),
            ("\u{1b}[2Jfine\0", "[2Jfine"),
            ("\u{200f} \u{feff}", ""),
            ("Zeit ändern 時刻", "Zeit ändern 時刻"),
        ] {
            assert_eq!(plain(text, 100), wanted);
        }
        assert_eq!(plain(&"é".repeat(9), 4), "éééé…");
    }

    #[test]
    fn all_of_it_is_on_some_line() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("abcdefgh ij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("時刻を 変更", 4), ["時刻", "を", "変更"]);
        assert!(wrap("", 4).is_empty());
        let text = "a bb ccc dddd eeeee ffffff ggggggg hhhhhhhh";
        for columns in 2..30 {
            let lines = wrap(text, columns);
            assert!(lines.iter().all(|line| line.chars().count() <= columns));
            assert_eq!(lines.concat().replace(' ', ""), text.replace(' ', ""));
        }
    }
}
