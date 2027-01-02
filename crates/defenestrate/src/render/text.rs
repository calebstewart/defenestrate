//! Lettering for signs, folder tabs and captions.

use cosmic_text::{
    Attrs, Buffer, Color, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping,
    SwashCache, Weight, Wrap, fontdb,
};
use std::sync::Arc;

/// Always there, so that signs look the same everywhere and never come out
/// blank. The system's fonts fill in the scripts it lacks.
const FONT: &[u8] = include_bytes!("../../assets/Nunito.ttf");
/// The same for what a terminal would show, where all letters are as wide.
const EVEN_FONT: &[u8] = include_bytes!("../../assets/JetBrainsMono.ttf");
/// How wide they are, next to their size.
pub const EVEN: f32 = 0.6;

/// What a label says. Also its name in the cache.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Text {
    /// Each line with its height in pixels.
    pub lines: Vec<(String, u16)>,
    /// Longer lines lose their middle.
    pub max_width: u16,
    /// Bytes of the first line to put a marker pen through.
    pub marked: Option<(usize, usize)>,
    pub struck_through: bool,
    /// With thin strokes rather than bold ones.
    pub thin: bool,
    /// With letters that are all as wide.
    pub even: bool,
}

impl Text {
    pub fn line(line: impl Into<String>, height: u16, max_width: u16) -> Text {
        Text {
            lines: vec![(line.into(), height)],
            max_width,
            ..Text::default()
        }
    }
}

/// How much ink is where, and how much marker pen: two bytes per pixel.
pub struct Bitmap {
    pub width: i32,
    pub height: i32,
    pub ink: Vec<u8>,
}

pub struct Writer {
    fonts: FontSystem,
    cache: SwashCache,
}

impl Writer {
    pub fn new() -> Writer {
        let fonts = [FONT, EVEN_FONT].map(|font| fontdb::Source::Binary(Arc::new(font)));
        Writer {
            fonts: FontSystem::new_with_fonts(fonts),
            cache: SwashCache::new(),
        }
    }

    /// Break this into lines that are no wider, when written thinly and this high. Gives
    /// so many of them at most, and how many bytes of the text are on those.
    pub fn wrap(
        &mut self,
        text: &str,
        height: u16,
        width: u16,
        most: usize,
    ) -> (Vec<String>, usize) {
        let attributes = Attrs::new()
            .family(Family::Name("Nunito"))
            .weight(Weight::NORMAL);
        let size = f32::from(height);
        let (mut lines, mut read) = (Vec::new(), 0);
        for line in text.split_inclusive('\n') {
            let bare = line.trim_end_matches(['\n', '\r']);
            // As many bytes as before, so that the ends of lines are where they are in the text.
            let clean: String = bare
                .chars()
                .flat_map(|c| {
                    let breaks = c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
                    let (c, count) = if breaks { (' ', c.len_utf8()) } else { (c, 1) };
                    std::iter::repeat_n(c, count)
                })
                .collect();
            let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.25));
            buffer.set_wrap(Wrap::WordOrGlyph);
            buffer.set_size(Some(f32::from(width) - 2.0 * margin(height)), None);
            buffer.set_text(&clean, &attributes, Shaping::Advanced, None);
            buffer.shape_until_scroll(&mut self.fonts, false);
            let mut from = 0;
            let mut ends: Vec<usize> = buffer
                .layout_runs()
                .map(|run| run.glyphs.iter().map(|g| g.end).max().unwrap_or(0))
                .collect();
            // Spaces at the very end may be on no line.
            if let Some(last) = ends.last_mut() {
                *last = clean.len();
            }
            for end in ends {
                if lines.len() == most {
                    return (lines, read + from);
                }
                let end = bare.ceil_char_boundary(end.max(from));
                let row = clean.get(from..end).unwrap_or_default().trim_end();
                // Only the first is indented as it was.
                lines.push(if from == 0 { row } else { row.trim_start() }.into());
                from = end;
            }
            read += line.len();
            if lines.len() == most {
                break;
            }
        }
        (lines, read)
    }

    pub fn write(&mut self, text: &Text) -> Bitmap {
        let weight = if text.thin {
            Weight::NORMAL
        } else {
            Weight::BOLD
        };
        let family = if text.even {
            "JetBrains Mono"
        } else {
            "Nunito"
        };
        let attributes = Attrs::new().family(Family::Name(family)).weight(weight);
        let mut lines = Vec::new();
        for (line, size) in &text.lines {
            // File names may hold anything but a slash and a zero.
            let line = line.replace(|c: char| c.is_control(), "\u{fffd}");
            let size = f32::from(*size);
            let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.25));
            buffer.set_wrap(Wrap::None);
            buffer.set_ellipsize(Ellipsize::Middle(EllipsizeHeightLimit::Lines(1)));
            let margin = 2.0 * margin(size as u16);
            buffer.set_size(Some(f32::from(text.max_width) - margin), None);
            buffer.set_text(&line, &attributes, Shaping::Advanced, None);
            buffer.shape_until_scroll(&mut self.fonts, false);
            let run = buffer.layout_runs().map(|run| run.line_w).next();
            lines.push((buffer, run.unwrap_or(0.0).ceil(), size * 1.25, margin));
        }
        let widest = lines.iter().map(|l| l.1 + l.3).fold(1.0, f32::max);
        let width = widest.min(f32::from(text.max_width)) as i32;
        let height = (lines.iter().map(|l| l.2).sum::<f32>() as i32).max(1);
        let mut ink = vec![0u8; (width * height * 2) as usize];
        let mut top = 0.0;
        for (i, (mut buffer, line_width, line_height, _)) in lines.into_iter().enumerate() {
            let left = ((width as f32 - line_width) / 2.0) as i32;
            let mut fill = |from: f32, to: f32, y: std::ops::Range<f32>, channel: usize| {
                let across = (left + from as i32).max(0)..(left + to.ceil() as i32).min(width);
                for y in (top + y.start) as i32..((top + y.end) as i32).min(height) {
                    for x in across.clone() {
                        ink[(y * width + x) as usize * 2 + channel] = 255;
                    }
                }
            };
            if let Some((start, end)) = text.marked.filter(|_| i == 0) {
                for glyph in buffer.layout_runs().flat_map(|run| run.glyphs) {
                    if glyph.start < end && glyph.end > start {
                        fill(glyph.x, glyph.x + glyph.w, 0.0..line_height, 1);
                    }
                }
            }
            if text.struck_through {
                fill(0.0, line_width, line_height * 0.52..line_height * 0.6, 0);
            }
            let black = Color::rgb(0, 0, 0);
            buffer.draw(&mut self.fonts, &mut self.cache, black, |x, y, w, h, c| {
                for y in y..y + h as i32 {
                    for x in x..x + w as i32 {
                        let (x, y) = (x + left, y + top as i32);
                        if (0..width).contains(&x) && (0..height).contains(&y) {
                            let pixel = &mut ink[(y * width + x) as usize * 2];
                            *pixel = (*pixel).max(c.a());
                        }
                    }
                }
            });
            top += line_height;
        }
        Bitmap { width, height, ink }
    }
}

/// Paper left at each end of a line.
pub(super) fn margin(size: u16) -> f32 {
    f32::from(size) * 0.4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_between_words_and_says_how_far_it_got() {
        let mut writer = Writer::new();
        let text = "one two three four five six\n\n\tseven";
        let (all, read) = writer.wrap(text, 30, 160, 20);
        assert_eq!(read, text.len());
        assert!(all.len() > 3, "{all:?}");
        let words: Vec<&str> = all.iter().flat_map(|l| l.split_whitespace()).collect();
        assert_eq!(words, text.split_whitespace().collect::<Vec<_>>());
        assert!(all.contains(&String::new()), "the empty line is one too");
        let (some, read) = writer.wrap(text, 30, 160, 2);
        assert_eq!(some, all[..2]);
        assert!(text[..read].starts_with("one two") && read < 27);
        // What nobody can see may take more than a byte, and the text is cut between letters.
        for odd in ["\u{85}", "\u{2029}", "\u{1e}", "\r"] {
            let long = format!("{odd}{}", "ü".repeat(200));
            let (_, read) = writer.wrap(&long, 30, 160, 3);
            assert!(read < long.len() && long.is_char_boundary(read), "{odd:?}");
        }
        // One word that is too long for any line.
        let (all, _) = writer.wrap(&"x".repeat(60), 30, 160, 20);
        assert!(all.len() > 2 && all.concat().len() == 60, "{all:?}");
    }

    fn text(line: &str) -> Text {
        Text::line(line, 40, 400)
    }

    #[test]
    fn labels_fit_their_words_and_no_more() {
        let mut writer = Writer::new();
        let short = writer.write(&text("src/"));
        let long = writer.write(&text(&"a-very-long-name".repeat(20)));
        assert!(short.width < 160, "{}", short.width);
        assert!((300..=400).contains(&long.width), "{}", long.width);
        assert!(short.ink.iter().any(|ink| *ink > 200));
    }

    #[test]
    fn marks_only_what_was_found() {
        let mut writer = Writer::new();
        let mut marked = |line: &str, from, to| {
            let mut text = text(line);
            text.marked = Some((from, to));
            let label = writer.write(&text);
            let columns = (0..label.width as usize).filter(|x| label.ink[x * 2 + 1] > 0);
            let columns: Vec<_> = columns.collect();
            (
                columns.first().copied(),
                columns.len(),
                label.width as usize,
            )
        };
        let (start, wide, all) = marked("aaaaaaaa", 4, 6);
        assert!(
            start.unwrap() > all / 3 && wide < all / 2,
            "{start:?} {wide} of {all}"
        );
        assert_eq!(marked("aaaa", 0, 0).1, 0);
        // The end of a name that lost its middle.
        let long = "a-very-long-name".repeat(20);
        let (start, wide, all) = marked(&long, long.len() - 4, long.len());
        assert!(wide > 0 && start.unwrap() > all / 2);
    }

    #[test]
    fn odd_names_do_no_harm() {
        let mut writer = Writer::new();
        for name in ["", " ", "a\nb\tc", "名前", "🪟", "\u{202e}txt.exe"] {
            let label = writer.write(&text(name));
            assert_eq!(label.ink.len() as i32, label.width * label.height * 2);
        }
    }
}
