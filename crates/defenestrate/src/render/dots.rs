//! Letters made of dots, for the beeper's screen.
//!
//! They are the plain 5 by 7 ones of such screens, with a row below for tails.
//! What they lack comes from the system's fonts, made into dots.

use super::text::{Bitmap, Text, Writer};
use defenestrate_world::beeper::cells;

/// Dots from one letter to the next, and from one line to the next.
pub const ACROSS: usize = 6;
pub const DOWN: usize = 9;

/// From the space to the tilde, and then those in `MORE`.
const LETTERS: [[&str; 8]; 7] = [
    [
        "..... ..#.. .#.#. .#.#. ..#.. ##... .#... ..##. ...#. .#... ..#.. ..... ..... ..... ..... .....",
        "..... ..#.. .#.#. .#.#. .#### ##..# #.#.. ..##. ..#.. ..#.. #.#.# ..#.. ..... ..... ..... ....#",
        "..... ..#.. .#.#. ##### #.#.. ...#. #.#.. ..#.. .#... ...#. .###. ..#.. ..... ..... ..... ...#.",
        "..... ..#.. ..... .#.#. .###. ..#.. .#... .#... .#... ...#. ##### ##### ..... ##### ..... ..#..",
        "..... ..#.. ..... ##### ..#.# .#... #.#.# ..... .#... ...#. .###. ..#.. ..##. ..... ..... .#...",
        "..... ..... ..... .#.#. ####. #..## #..#. ..... ..#.. ..#.. #.#.# ..#.. ..##. ..... ..##. #....",
        "..... ..#.. ..... .#.#. ..#.. ...## .##.# ..... ...#. .#... ..#.. ..... ..#.. ..... ..##. .....",
        "..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... .#... ..... ..... .....",
    ],
    [
        ".###. ..#.. .###. ##### ...#. ##### ..### ##### .###. .###. ..... ..... ....# ..... .#... .###.",
        "#...# .##.. #...# ....# ..##. #.... .#... ....# #...# #...# .##.. ..... ...#. ..... ..#.. #...#",
        "#..## ..#.. ....# ...#. .#.#. ####. #.... ....# #...# #...# .##.. ..#.. ..#.. ##### ...#. ....#",
        "#.#.# ..#.. .###. ..##. #..#. ....# ####. ...#. .###. .#### ..... ..... .#... ..... ....# ..##.",
        "##..# ..#.. #.... ....# ##### ....# #...# ..#.. #...# ....# .##.. ..#.. ..#.. ##### ...#. ..#..",
        "#...# ..#.. #.... #...# ...#. #...# #...# .#... #...# ...#. .##.. ..#.. ...#. ..... ..#.. .....",
        ".###. .###. ##### .###. ...#. .###. .###. #.... .###. ###.. ..... .#... ....# ..... .#... ..#..",
        "..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... .....",
    ],
    [
        ".###. ..#.. ####. .###. ####. ##### ##### .#### #...# .###. ..### #...# #.... #...# #...# .###.",
        "#...# .#.#. #...# #...# #...# #.... #.... #...# #...# ..#.. ...#. #..#. #.... ##.## #...# #...#",
        "#.#.# #...# #...# #.... #...# #.... #.... #.... #...# ..#.. ...#. #.#.. #.... #.#.# ##..# #...#",
        "#.### #...# ####. #.... #...# ####. ####. #.... ##### ..#.. ...#. ##... #.... #.#.# #.#.# #...#",
        "#.##. ##### #...# #.... #...# #.... #.... #..## #...# ..#.. ...#. #.#.. #.... #.#.# #..## #...#",
        "#.... #...# #...# #...# #...# #.... #.... #...# #...# ..#.. #..#. #..#. #.... #...# #...# #...#",
        ".#### #...# ####. .###. ####. ##### #.... .#### #...# .###. .##.. #...# ##### #...# #...# .###.",
        "..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... .....",
    ],
    [
        "####. .###. ####. .###. ##### #...# #...# #...# #...# #...# ##### .#### ..... .#### ..#.. .....",
        "#...# #...# #...# #...# #.#.# #...# #...# #...# #...# #...# ....# .#... #.... ....# .#.#. .....",
        "#...# #...# #...# #.... ..#.. #...# #...# #...# .#.#. .#.#. ...#. .#... .#... ....# #...# .....",
        "####. #...# ####. .###. ..#.. #...# #...# #.#.# ..#.. ..#.. .###. .#... ..#.. ....# ..... .....",
        "#.... #.#.# #.#.. ....# ..#.. #...# #...# #.#.# .#.#. ..#.. .#... .#... ...#. ....# ..... .....",
        "#.... #..#. #..#. #...# ..#.. #...# .#.#. #.#.# #...# ..#.. #.... .#... ....# ....# ..... .....",
        "#.... .##.# #...# .###. ..#.. .###. ..#.. .#.#. #...# ..#.. ##### .#### ..... .#### ..... #####",
        "..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... .....",
    ],
    [
        ".##.. ..... #.... ..... ....# ..... ...#. ..... #.... ..#.. ...#. #.... .##.. ..... ..... .....",
        ".##.. ..... #.... ..... ....# ..... ..#.# ..... #.... ..... ..... #.... ..#.. ..... ..... .....",
        "..#.. .##.. #.##. .###. .##.# .###. ..#.. .###. #.##. .##.. ...#. #..#. ..#.. ##.#. #.##. .###.",
        "...#. ...#. ##..# #...# #..## #...# .###. #..## ##..# ..#.. ...#. #.#.. ..#.. #.#.# ##..# #...#",
        "..... .###. #...# #.... #...# ##### ..#.. #..## #...# ..#.. ...#. ##... ..#.. #.#.# #...# #...#",
        "..... #..#. ##..# #...# #..## #.... ..#.. .##.# #...# ..#.. #..#. #.#.. ..#.. #.#.# #...# #...#",
        "..... .#### #.##. .###. .##.# .###. ..#.. ....# #...# .###. .##.. #..#. .###. #.#.# #...# .###.",
        "..... ..... ..... ..... ..... ..... ..... .###. ..... ..... ..... ..... ..... ..... ..... .....",
    ],
    [
        "..... ..... ..... ..... ..#.. ..... ..... ..... ..... ..... ..... ...#. ..#.. .#... .#...",
        "..... ..... ..... ..... ..#.. ..... ..... ..... ..... ..... ..... ..#.. ..#.. ..#.. #.#.#",
        "#.##. .##.# #.##. .#### ##### #...# #...# #...# #...# #...# ##### ..#.. ..#.. ..#.. ...#.",
        "##..# #..## ##..# #.... ..#.. #...# #...# #...# .#.#. #...# ...#. .#... ..... ...#. .....",
        "##..# #..## #.... .###. ..#.. #...# #...# #.#.# ..#.. .#### ..#.. ..#.. ..#.. ..#.. .....",
        "#.##. .##.# #.... ....# ..#.# #..## .#.#. #.#.# .#.#. ....# .#... ..#.. ..#.. ..#.. .....",
        "#.... ....# #.... ####. ...#. .##.# ..#.. .#.#. #...# #...# ##### ...#. ..#.. .#... .....",
        "#.... ....# ..... ..... ..... ..... ..... ..... ..... .###. ..... ..... ..... ..... .....",
    ],
    [
        "..... ..... .###. ..### ..##. .##.. #.... ..... ..... ..... ..... .#.#. ..... ..#.. ..... .##..",
        "..... ..... #...# .#... .#..# #..#. ##... ..... ..... ..... ..... ##### .#.#. ..#.. ..#.. #..#.",
        "##.#. .###. #..#. ####. .#... #..#. ###.. ##### ..#.. ..... ..... ##### ..... ##### ..... #..#.",
        "..#.# #..## #...# .#... ####. .##.. ####. .###. .###. ..... .##.. .###. #...# .###. .##.. .##..",
        ".#### #.#.# #...# ####. .#... ..... ###.. ..#.. ##### ..... .##.. ..#.. .###. .#.#. ..#.. .....",
        "#.#.. ##..# #.##. .#... .#..# ..... ##... ..... ..... ..... ..... ..... ..... #...# ..#.. ####.",
        ".#### .###. #.... ..### #.##. ..... #.... ..... ..... #.#.# ..... ..... ..... ..... .###. .....",
        "..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... ..... .....",
    ],
];
const FIRST: usize = ' ' as usize;
const MORE: &str = "æøß€£°►▼▲…·♥☺★ıº";

/// Cyrillic and Greek letters that look like ours.
const SAME: [(&str, &str); 2] = [
    ("АВЕЅІЈКМНОРСТУХаеѕіјорсухЗз", "ABESIJKMHOPCTYXaesijopcyx33"),
    ("ΑΒΕΖΗΙΚΜΝΟΡΤΥΧοκν", "ABEZHIKMNOPTYXokv"),
];

/// Accents: the letters under them, all they make, and their two rows of dots.
const ACCENTS: [(&str, &str, [&str; 2]); 8] = [
    (
        "aeiouycnszAEIOUYCNSZ",
        "áéíóúýćńśźÁÉÍÓÚÝĆŃŚŹ",
        ["...#.", "..#.."],
    ),
    ("aeiouAEIOU", "àèìòùÀÈÌÒÙ", [".#...", "..#.."]),
    ("aeiouAEIOU", "âêîôûÂÊÎÔÛ", ["..#..", ".#.#."]),
    ("aeiouyAEIOU", "äëïöüÿÄËÏÖÜ", [".#.#.", "....."]),
    ("anoANO", "ãñõÃÑÕ", [".##.#", "#.##."]),
    ("auAU", "åůÅŮ", [".##..", ".##.."]),
    ("cenrszCENRSZ", "čěňřšžČĚŇŘŠŽ", [".#.#.", "..#.."]),
    // These have theirs below.
    ("caesCAES", "çąęşÇĄĘŞ", [".....", "....."]),
];
const BELOW: usize = 7;

/// Rows of dots from the top, the leftmost being the lowest bit.
type Glyph = [u8; 8];

fn row(dots: &str) -> u8 {
    let dots = dots.bytes().enumerate();
    dots.fold(0, |row, (x, dot)| row | (((dot == b'#') as u8) << x))
}

fn glyph(c: char) -> Option<Glyph> {
    let c = match c {
        '\u{2018}' | '\u{2019}' | '\u{b4}' | '\u{2032}' => '\'',
        '\u{201c}' | '\u{201d}' | '\u{201e}' | '«' | '»' => '"',
        '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
        '•' | '‧' | '●' => '·',
        '❤' | '♡' | '💓'..='💟' | '🧡' | '🤍'..='🤎' | '🖤' => '♥',
        // One face for them all is more than most pagers had.
        '😀'..='🙏' | '🤐'..='🤯' | '🥰'..='🥺' | '☹' => '☺',
        '☀'..='➿' | '🌀'..='🫿' if !MORE.contains(c) => '★',
        c => SAME
            .iter()
            .find_map(|(theirs, ours)| {
                let index = theirs.chars().position(|other| other == c)?;
                ours.chars().nth(index)
            })
            .unwrap_or(c),
    };
    let known = MORE.chars().position(|more| more == c);
    let index = match c {
        ' '..='~' => c as usize - FIRST,
        _ => known? + 6 * 16,
    };
    let strip = LETTERS.get(index / 16)?;
    Some(strip.map(|line| row(&line[index % 16 * 6..][..5])))
}

/// A letter with something over or under it.
fn accented(c: char) -> Option<Glyph> {
    let found = ACCENTS
        .iter()
        .enumerate()
        .find_map(|(kind, (under, all, dots))| {
            let index = all.chars().position(|other| other == c)?;
            Some((kind, under.chars().nth(index)?, dots))
        });
    let (kind, under, dots) = found?;
    let mut letter = glyph(if under == 'i' { 'ı' } else { under })?;
    if kind == BELOW {
        letter[7] = row("..#..");
        return Some(letter);
    }
    if under.is_uppercase() {
        // Make it lower, by leaving out rows that look like their neighbours.
        letter = [0, 0, 0, 2, 3, 4, 6, 7].map(|from| letter[from]);
        // One row of accent is all there is room for, and one of air.
        letter[1] = 0;
        letter[0] = row(dots[0]);
        let top = glyph(under)?;
        (letter[2], letter[3]) = (top[0], top[1]);
        return Some(letter);
    }
    letter[0] = row(dots[0]);
    letter[1] |= row(dots[1]);
    Some(letter)
}

/// The same for a line of plain letters, which need no font.
pub fn plain(text: &str) -> impl Iterator<Item = (usize, usize)> {
    let letters = text.chars().enumerate();
    letters.flat_map(|(i, c)| {
        let rows = glyph(c).unwrap_or_default().into_iter().enumerate();
        rows.flat_map(move |(y, row)| {
            let set = (0..5).filter(move |x| row >> x & 1 == 1);
            set.map(move |x| (i * ACROSS + x, y))
        })
    })
}

/// The dots of a line of text, as where they are across and down.
pub fn line(writer: &mut Writer, text: &str) -> Vec<(usize, usize)> {
    let mut dots = Vec::new();
    let mut at = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if cells(c) == 0 {
            continue;
        }
        if let Some(letter) = glyph(c).or_else(|| accented(c)) {
            for (y, row) in letter.into_iter().enumerate() {
                let set = (0..5).filter(|x| row >> x & 1 == 1);
                dots.extend(set.map(|x| (at + x, y)));
            }
            at += ACROSS;
            continue;
        }
        let mut run = String::from(c);
        let mut wide = cells(c);
        let strange = |c: &char| {
            let own = || glyph(*c).or_else(|| accented(*c)).is_some();
            cells(*c) == 0 || (joins(*c) && !own())
        };
        while let Some(c) = chars.next_if(|next| cells(*next) == 0 || (joins(c) && strange(next))) {
            wide += cells(c);
            run.push(c);
        }
        dots.extend(borrowed(writer, run, wide).map(|(x, y)| (at + x, y)));
        at += wide * ACROSS;
    }
    dots
}

/// Whether letters of its script join up, or stack: Arabic, those of India, and
/// so on. The others stand on their own.
fn joins(c: char) -> bool {
    matches!(c as u32, 0x600..=0x10ff | 0x1780..=0x1cff | 0xfb50..=0xfdff | 0xfe70..=0xfeff)
}

/// Text in one of the system's fonts, squeezed into so many letters' room.
fn borrowed(
    writer: &mut Writer,
    text: String,
    wide: usize,
) -> impl Iterator<Item = (usize, usize)> + use<> {
    // Drawn large, and then the ink in each dot weighed.
    const SIZE: u16 = 40;
    const DARK: f32 = 0.42;
    let mut write = |text: String| {
        let thin = Text {
            thin: true,
            ..Text::line(text, SIZE, u16::MAX)
        };
        writer.write(&thin)
    };
    let inked = |bitmap: &Bitmap, along: usize, across: usize, step: (usize, usize)| {
        let ink = |i: usize, j: usize| bitmap.ink[(i * step.0 + j * step.1) * 2];
        let used = (0..along).filter(|i| (0..across).any(|j| ink(*i, j) > 60));
        let used: Vec<usize> = used.collect();
        (
            used.first().copied().unwrap_or(0),
            used.last().map_or(0, |last| last + 1),
        )
    };
    let rows = |bitmap: &Bitmap| {
        let (w, h) = (bitmap.width as usize, bitmap.height as usize);
        inked(bitmap, h, w, (w, 1))
    };
    let square = text.chars().next().is_some_and(|c| cells(c) == 2);
    let bitmap = write(text);
    let (w, h) = (bitmap.width as usize, bitmap.height as usize);
    let (from, to) = inked(&bitmap, w, h, (1, w));
    // Where the top row begins, and how high a dot is.
    let (top, high) = if square {
        let (top, end) = rows(&bitmap);
        let high = f32::from(SIZE) / DOWN as f32;
        let above = (DOWN as f32 * high - (end - top) as f32) / 2.0;
        (top as f32 - above, high)
    } else {
        // Our own capitals are seven dots.
        let (top, end) = rows(&write("H".into()));
        (top as f32, (end - top) as f32 / 7.0)
    };
    let room = wide * ACROSS - 1;
    let across = ((to - from) as f32 / room as f32).max(high);
    let used = ((to - from) as f32 / across).ceil() as usize;
    let before = (room - used.min(room)) / 2;
    // Upright strokes fill less of a dot the more they are squeezed.
    let dark = DARK * high / across;
    let weigh = move |x: usize, y: usize| {
        let part = |at: f32, by: f32, most: usize| {
            let clip = |v: f32| (v.round().max(0.0) as usize).min(most);
            clip(at)..clip(at + by)
        };
        let (mut ink, mut all) = (0.0, 0.0);
        for v in part(top + y as f32 * high, high, h) {
            for u in part(from as f32 + x as f32 * across, across, w) {
                ink += f32::from(bitmap.ink[(v * w + u) * 2]) / 255.0;
                all += 1.0;
            }
        }
        ink > all * dark
    };
    let all = (0..used.min(room)).flat_map(|x| (0..DOWN).map(move |y| (x, y)));
    let dark: Vec<_> = all.filter(|(x, y)| weigh(*x, *y)).collect();
    dark.into_iter().map(move |(x, y)| (before + x, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_all_it_says_it_has() {
        for c in (' '..='~').chain(MORE.chars()) {
            let letter = glyph(c).unwrap_or_else(|| panic!("no {c:?}"));
            assert_eq!(letter == [0; 8], c == ' ', "{c:?}");
        }
        for (under, all, _) in ACCENTS {
            assert_eq!(under.chars().count(), all.chars().count());
            for (c, plain) in all.chars().zip(under.chars()) {
                assert_ne!(accented(c), glyph(plain), "{c:?}");
                assert_eq!(glyph(c), None, "{c:?}");
            }
        }
        for (theirs, ours) in SAME {
            assert_eq!(theirs.chars().count(), ours.chars().count());
        }
        assert_eq!(glyph('😂'), glyph('☺'));
        assert_eq!(glyph('🎉'), glyph('★'));
        assert_ne!(glyph('♥'), glyph('★'));
    }

    #[test]
    fn stays_on_its_line() {
        let mut writer = Writer::new();
        for text in [
            "Ada",
            "Привет",
            "明日の昼",
            "שלום",
            "e\u{301}",
            "",
            "\u{202e}x",
        ] {
            let wide: usize = text.chars().map(cells).sum();
            for (x, y) in line(&mut writer, text) {
                assert!(x < wide * ACROSS && y < DOWN, "{text:?} {x} {y}");
            }
        }
    }
}
