//! Lifts: the car, the board in it, and what moves on a ride.

use super::{
    Sign,
    cozy::{self, CREAM, INK},
    mesh::{Colour, Mesh, rgb},
    text::Text,
};
use crate::files::pretty;
use defenestrate_world::{
    board::{BOARD, FIRST_ROW, LEFT, Page, RIGHT, ROW, Row, on_panel},
    lift::{Panel, inside},
    room::{LIFT_DEPTH, Look, Place},
};
use glam::{Vec2, Vec3, vec2};

const BRASS: Colour = rgb(0xe0ad4a);
const FELT: Colour = rgb(0x2c4a42);
const DARK_FELT: Colour = rgb(0x1f3731);
const DIM: Colour = rgb(0xa9c4b8);
const TYPED: Colour = rgb(0xffd27d);
/// Lettering on the board, in pixels to the metre.
const DENSITY: f32 = 1600.0;
/// Rounded up, how wide a letter is for its height.
const LETTER: f32 = 0.56;

/// Everything about a lift that stays put.
pub fn car(m: &mut Mesh, opening: &Place, goes_up: bool) {
    let (w, h) = (opening.size.x / 2.0, opening.size.y);
    let at = |x, y, depth| inside(opening, x, y, depth);
    let level = |m: &mut Mesh, y: f32, inset: f32, up: Vec3, colour| {
        let (w, from, to) = (w - inset, inset, LIFT_DEPTH - inset);
        let corners = [at(-w, y, from), at(w, y, from), at(w, y, to), at(-w, y, to)];
        m.polygon(&corners, up, colour);
    };
    level(m, 0.004, 0.0, Vec3::Y, rgb(0xa8432f));
    level(m, 0.008, 0.12, Vec3::Y, rgb(0xc4523a));
    level(m, h, 0.0, -Vec3::Y, rgb(0xfbe3b4));
    level(m, h - 0.01, 0.3, -Vec3::Y, rgb(0xfffbe8));

    for side in [-1.0, 1.0] {
        let mut panel = |inset: f32, y: [f32; 2], depth: [f32; 2], colour| {
            side_wall(m, opening, side, inset, y, depth, colour);
        };
        panel(0.0, [0.0, h], [0.0, LIFT_DEPTH], rgb(0xc48a5b));
        for depth in [0.08, 0.56, 1.04] {
            panel(0.004, [0.95, h - 0.12], [depth, depth + 0.4], rgb(0xd49d6d));
        }
        panel(0.004, [0.14, 0.82], [0.08, 1.44], rgb(0xa96f47));
        panel(0.05, [0.87, 0.92], [0.06, 1.44], rgb(0xf4c04e));
    }

    // Around the opening, with an arrow for the way it goes.
    let piece = |x: f32, y: f32, size| Place {
        centre: opening.centre + opening.right() * x + Vec3::Y * y,
        size,
        ..*opening
    };
    for x in [-(w + 0.05), w + 0.05] {
        m.slab(&piece(x, 0.0, vec2(0.1, h)), 0.08, BRASS);
    }
    let lintel = h / 2.0 + 0.08;
    m.slab(&piece(0.0, lintel, vec2(2.0 * w + 0.2, 0.16)), 0.08, BRASS);
    let arrow = piece(0.0, lintel, vec2(0.16, 0.1)).raised(0.085);
    let (base, tip) = if goes_up { (1.0, 0.0) } else { (0.0, 1.0) };
    let corners = [vec2(0.0, base), vec2(1.0, base), vec2(0.5, tip)];
    m.on(&arrow, &corners, rgb(0xc4381f));
}

/// Part of a car's side wall, standing `inset` out from it.
fn side_wall(
    m: &mut Mesh,
    opening: &Place,
    side: f32,
    inset: f32,
    y: [f32; 2],
    depth: [f32; 2],
    colour: Colour,
) {
    let x = side * (opening.size.x / 2.0 - inset);
    let corners = [(0, 0), (0, 1), (1, 1), (1, 0)];
    let corners = corners.map(|(i, j)| inside(opening, x, y[i], depth[j]));
    m.polygon(&corners, -opening.right() * side, colour);
}

/// The lights of the shaft passing by.
pub fn passing_lights(m: &mut Mesh, opening: &Place, rounds: f32) {
    const TALL: f32 = 0.42;
    let h = opening.size.y;
    for i in 0..3 {
        let round = (rounds + i as f32 / 3.0).rem_euclid(1.0);
        let y = round * (h + TALL) - TALL;
        let part = [y.max(0.0), (y + TALL).min(h)];
        for side in [-1.0, 1.0] {
            let colour = Colour(0xfff2c0, 0.5);
            side_wall(m, opening, side, 0.055, part, [0.0, LIFT_DEPTH], colour);
        }
    }
}

/// A portal in the shaft, behind the car's far end.
pub fn portal_behind(m: &mut Mesh, opening: &Place) {
    let behind = Place {
        centre: inside(opening, 0.0, 1.5, LIFT_DEPTH + 0.1),
        size: vec2(4.0, 4.0),
        ..*opening
    };
    m.fill(&behind, rgb(0x26262b));
    let place = Place {
        centre: inside(opening, 0.0, 1.16, LIFT_DEPTH + 0.09),
        size: vec2(opening.size.x, 2.0),
        ..*opening
    };
    cozy::portal(m, &place, false);
}

/// One end of a car, and what hangs on it.
pub fn panel(m: &mut Mesh, signs: &mut Vec<Sign>, place: &Place, shows: &Panel) {
    m.fill(place, rgb(0xb67b51));
    let inner = Place {
        size: place.size - vec2(0.1, 0.14),
        ..place.raised(0.002)
    };
    m.fill(&inner, rgb(0xc98f60));
    match shows {
        Panel::Board(page) => board(m, signs, &on_panel(place), page),
        Panel::Up(to) => {
            let mut at = place.raised(0.01);
            at.centre.y = 1.55;
            let text = Text {
                lines: vec![("../".into(), 90), (pretty(to), 60)],
                max_width: 660,
                ..Text::default()
            };
            signs.push(Sign {
                paper: FELT,
                ink: CREAM,
                ..Sign::hung(text, &at, 600.0)
            });
        }
    }
}

/// Lettering on a place, from a point of it. `before` is the share of the text
/// to the left of that point. Heights and widths are in metres.
fn write(on: &Place, at: Vec2, before: f32, mut text: Text, height: f32, width: f32) -> Sign {
    for line in &mut text.lines {
        line.1 = (height * DENSITY) as u16;
    }
    text.max_width = (width * DENSITY) as u16;
    let mut spot = on.raised(0.012);
    spot.centre = spot.point(at);
    Sign {
        before,
        ink: CREAM,
        paper: FELT,
        marker: rgb(0x8a5a1c),
        ..Sign::hung(text, &spot, DENSITY)
    }
}

fn board(m: &mut Mesh, signs: &mut Vec<Sign>, place: &Place, page: &Page) {
    let layer = |i: i32| place.raised(i as f32 * 0.002);
    m.fill(place, cozy::FRAME);
    m.rect(&layer(1), vec2(0.018, 0.02), vec2(0.982, 0.98), FELT);
    let line = |text: &str| Text::line(text, 0, 0);

    // What you typed.
    let middle = 0.076;
    m.rect(
        &layer(2),
        vec2(LEFT, 0.038),
        vec2(1.0 - LEFT, 0.114),
        DARK_FELT,
    );
    let (text, ink) = if page.query.is_empty() {
        ("Type to find a name".to_owned(), DIM)
    } else {
        (format!("{}|", page.query), TYPED)
    };
    signs.push(Sign {
        paper: DARK_FELT,
        ink,
        ..write(
            place,
            vec2(LEFT + 0.008, middle),
            0.0,
            line(&text),
            0.036,
            0.7,
        )
    });
    let count = if page.matching == page.all {
        grouped(page.all)
    } else {
        format!("{} of {}", grouped(page.matching), grouped(page.all))
    };
    signs.push(Sign {
        paper: DARK_FELT,
        ink: DIM,
        ..write(place, vec2(0.956, middle), 1.0, line(&count), 0.032, 0.3)
    });

    for (i, row) in page.rows.iter().enumerate() {
        self::row(m, signs, place, FIRST_ROW + i as f32 * ROW, row);
    }
    if page.rows.is_empty() {
        let text = line("Nothing here has that in its name");
        let at = vec2(0.5, 0.4);
        signs.push(Sign {
            ink: DIM,
            ..write(place, at, 0.5, text, 0.034, 0.9)
        });
    }
    if let Some((from, to)) = page.part {
        let (top, tall) = (FIRST_ROW + 0.002, ROW * 14.0 - 0.004);
        let mut bar = |from: f32, to: f32, i, colour| {
            let (from, to) = (top + tall * from, top + tall * to);
            m.rect(&layer(i), vec2(0.956, from), vec2(0.963, to), colour);
        };
        bar(0.0, 1.0, 2, DARK_FELT);
        // Among thousands it would be too thin to see.
        let length = (to - from).max(0.035);
        let start = from / (1.0 - (to - from)) * (1.0 - length);
        bar(start, start + length, 3, BRASS);
    }
    foot(m, signs, place, page);
}

/// The whole name of what is highlighted, or why you are not going there.
fn foot(m: &mut Mesh, signs: &mut Vec<Sign>, place: &Place, page: &Page) {
    const MIDDLE: f32 = 0.925;
    let layer = |i: i32| place.raised(i as f32 * 0.002);
    m.rect(&layer(2), vec2(0.018, 0.87), vec2(0.982, 0.98), DARK_FELT);
    if let Some(why) = &page.refusal {
        const RED: Colour = rgb(0xc4381f);
        m.rect(&layer(3), vec2(LEFT, 0.88), vec2(1.0 - LEFT, 0.97), RED);
        signs.push(Sign {
            paper: RED,
            ink: cozy::WHITE,
            ..write(
                place,
                vec2(0.5, MIDDLE),
                0.5,
                Text::line(why, 0, 0),
                0.034,
                0.98,
            )
        });
        return;
    }
    let Some(row) = page.rows.iter().find(|row| row.picked) else {
        return;
    };
    let mut name = row.name.clone();
    if let Some(to) = &row.to {
        name += &format!("  → {}", pretty(to));
    }
    if row.look == Look::Broken {
        name += " (missing)";
    }
    let (lines, height) = fold(&name);
    let text = Text {
        lines: lines.into_iter().map(|line| (line, 0)).collect(),
        ..Text::default()
    };
    signs.push(Sign {
        paper: DARK_FELT,
        ..write(place, vec2(0.5, MIDDLE), 0.5, text, height, 1.02)
    });
}

/// Break a name into as few lines as hold it, and say how tall they can be.
fn fold(name: &str) -> (Vec<String>, f32) {
    let letters: Vec<char> = name.chars().collect();
    let fits = |lines: usize| {
        let height = (0.1 / (lines as f32 * 1.25)).min(0.03);
        let each = (0.98 / (height * LETTER)) as usize;
        (each * lines >= letters.len() || lines == 5).then_some((lines, height))
    };
    let (lines, height) = (1..=5).find_map(fits).expect("five will do");
    let each = letters.len().div_ceil(lines).max(1);
    let lines = letters.chunks(each).map(|line| line.iter().collect());
    (lines.collect(), height)
}

fn row(m: &mut Mesh, signs: &mut Vec<Sign>, place: &Place, top: f32, row: &Row) {
    let middle = top + ROW / 2.0;
    let layer = |i: i32| place.raised(i as f32 * 0.002);
    let paper = if row.picked { HIGHLIGHT_ROW } else { FELT };
    let faded = rgb(if row.picked { 0x5a4a40 } else { 0x8f9a94 });
    let ink = match (row.look, row.picked) {
        (Look::Broken, _) => faded,
        (_, true) => INK,
        (_, false) => CREAM,
    };
    if row.picked {
        m.rect(
            &layer(2),
            vec2(LEFT, top),
            vec2(RIGHT, top + ROW - 0.002),
            paper,
        );
    }

    let mut left = LEFT + 0.008;
    if row.look != Look::Plain {
        // Like the tab of a symlink's folder in the cabinet.
        let (from, to) = (
            vec2(left + 0.007, middle - 0.013),
            vec2(left + 0.038, middle + 0.013),
        );
        let (card, _) = cozy::folder_colours(row.look);
        m.rect(&layer(3), from, to, card);
        if row.look == Look::Link {
            for i in 0..4 {
                let x = from.x + i as f32 * 0.0083;
                m.rect(
                    &layer(4),
                    vec2(x, from.y),
                    vec2(x + 0.005, from.y + 0.005),
                    rgb(0x0a6f64),
                );
            }
        }
        left += 0.042;
    }
    let mut right = RIGHT - 0.008;
    if row.locked {
        right -= 0.035;
        padlock(m, &layer(3), vec2(right + 0.02, middle), ink);
    }

    let room = (right - left) * BOARD.x;
    let text = Text {
        lines: vec![(row.name.clone(), 0)],
        marked: row.found.as_ref().map(|found| (found.start, found.end)),
        struck_through: row.look == Look::Broken,
        ..Text::default()
    };
    let share = if row.to.is_some() { 0.55 } else { 1.0 };
    let marker = rgb(if row.picked { 0xffd9a8 } else { 0x8a5a1c });
    signs.push(Sign {
        paper,
        ink,
        marker,
        ..write(place, vec2(left, middle), 0.0, text, 0.032, room * share)
    });
    if let Some(to) = &row.to {
        let text = Text::line(format!("→ {}", pretty(to)), 0, 0);
        signs.push(Sign {
            paper,
            ink: if row.picked { INK } else { DIM },
            ..write(place, vec2(right, middle), 1.0, text, 0.026, room * 0.43)
        });
    }
}

const HIGHLIGHT_ROW: Colour = rgb(0xff9a5c);

fn padlock(m: &mut Mesh, on: &Place, at: Vec2, colour: Colour) {
    let mut part = |x: f32, y: f32, w: f32, h: f32| {
        let corner = at + vec2(x, y);
        m.rect(on, corner, corner + vec2(w, h), colour);
    };
    part(-0.011, -0.002, 0.022, 0.017);
    part(-0.008, -0.013, 0.003, 0.011);
    part(0.005, -0.013, 0.003, 0.011);
    part(-0.008, -0.016, 0.016, 0.004);
}

/// 12099 as 12,099.
pub fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_digits() {
        let all = [0, 999, 1000, 12_099, 1_234_567].map(grouped);
        assert_eq!(all, ["0", "999", "1,000", "12,099", "1,234,567"]);
    }

    #[test]
    fn folds_the_longest_names() {
        assert_eq!(fold("src/").0, ["src/"]);
        for length in [1, 56, 61, 120, 256, 600] {
            let name: String = ('a'..='z').cycle().take(length).collect();
            let (lines, height) = fold(&name);
            assert_eq!(lines.concat(), name);
            assert!(lines.len() as f32 * height * 1.25 <= 0.1001);
        }
        assert!(fold(&"m".repeat(256)).1 > 0.015, "too small to read");
    }
}
