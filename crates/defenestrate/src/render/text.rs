//! Lettering for signs, folder tabs and captions.

use cosmic_text::{
    Attrs, Buffer, Color, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping,
    SwashCache, Weight, Wrap, fontdb,
};
use std::sync::Arc;

/// Always there, so that signs look the same everywhere and never come out
/// blank. The system's fonts fill in the scripts it lacks.
const FONT: &[u8] = include_bytes!("../../assets/Nunito.ttf");

/// What a label says. Also its name in the cache.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Text {
    /// Each line with its height in pixels.
    pub lines: Vec<(String, u16)>,
    /// Longer lines lose their middle.
    pub max_width: u16,
}

/// How much ink is where, a byte per pixel.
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
        let font = fontdb::Source::Binary(Arc::new(FONT));
        Writer {
            fonts: FontSystem::new_with_fonts([font]),
            cache: SwashCache::new(),
        }
    }

    pub fn write(&mut self, text: &Text) -> Bitmap {
        let attributes = Attrs::new()
            .family(Family::Name("Nunito"))
            .weight(Weight::BOLD);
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
        let mut ink = vec![0u8; (width * height) as usize];
        let mut top = 0.0;
        for (mut buffer, line_width, line_height, _) in lines {
            let left = ((width as f32 - line_width) / 2.0) as i32;
            let black = Color::rgb(0, 0, 0);
            buffer.draw(&mut self.fonts, &mut self.cache, black, |x, y, w, h, c| {
                for y in y..y + h as i32 {
                    for x in x..x + w as i32 {
                        let (x, y) = (x + left, y + top as i32);
                        if (0..width).contains(&x) && (0..height).contains(&y) {
                            let pixel = &mut ink[(y * width + x) as usize];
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
fn margin(size: u16) -> f32 {
    f32::from(size) * 0.4
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(line: &str) -> Text {
        Text {
            lines: vec![(line.into(), 40)],
            max_width: 400,
        }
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
    fn odd_names_do_no_harm() {
        let mut writer = Writer::new();
        for name in ["", " ", "a\nb\tc", "名前", "🪟", "\u{202e}txt.exe"] {
            let label = writer.write(&text(name));
            assert_eq!(label.ink.len() as i32, label.width * label.height);
        }
    }
}
