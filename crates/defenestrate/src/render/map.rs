//! The map: its booklet, the sheet it unfolds into, and the tag beside a room.
//! Each panel of the sheet is a picture of its own, and so is each half of the cover.

use super::{
    cozy::{CREAM, FADED, HIGHLIGHT, INK},
    mesh::{Colour, Mesh, rgb},
    rolodex::{Canvas, letters},
    text::{Bitmap, Text, Writer},
};
use defenestrate_world::{
    map::{BOOKLET, Fold, PANEL, SHEET, Sheet, Stop, TITLE},
    room::Quad,
    workspace::RoomId,
};
use glam::{IVec2, Vec2, Vec3, vec2};
use resvg::tiny_skia::Pixmap;

const PAPER: Colour = rgb(0xfbf0dc);
const PLAN: Colour = rgb(0xf6e6bd);
const PATH: Colour = rgb(0xa08a6a);
const CREASE: Colour = rgb(0xe6d6b6);
const STRIP: Colour = rgb(0xefe2c6);
const COVER: Colour = rgb(0xc4523a);
const COVER_EDGE: Colour = rgb(0x8a3a28);
const ROAD: Colour = rgb(0xf4c04e);
const PIN: Colour = rgb(0xc4523a);
const GONE: Colour = rgb(0xc3c3c5);
const TAG: Colour = rgb(0xfffaf0);
const TAG_EDGE: Colour = rgb(0x8a5636);
/// The outside of the sheet, where it is not the cover.
pub const BACK: Colour = rgb(0xeee0c2);

/// What the tag beside a room says.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Tag {
    pub path: String,
    /// The app and the title of each window there.
    pub rows: Vec<(String, String)>,
    /// How many more there are than rows.
    pub more: usize,
    pub here: bool,
    pub gone: bool,
}

/// How wide a tag is, and the room for a row.
const TAG_WIDE: f32 = 330.0;
const ROW: f32 = 60.0;
const TAG_TOP: f32 = 44.0;
const TAG_FOOT: f32 = 44.0;
/// Where a window's picture goes in its row, and how large it may be.
pub const THUMB: (Vec2, Vec2) = (vec2(12.0, 6.0), vec2(68.0, 46.0));

impl Tag {
    pub fn size(&self) -> Vec2 {
        let more = if self.more > 0 { 28.0 } else { 0.0 };
        vec2(
            TAG_WIDE,
            TAG_TOP + ROW * self.rows.len() as f32 + more + TAG_FOOT,
        )
    }

    /// The top left of row `row`.
    pub fn row(row: usize) -> Vec2 {
        vec2(0.0, TAG_TOP + ROW * row as f32)
    }
}

/// One line of lettering, bold or not, no wider than `width`.
fn words(writer: &mut Writer, line: &str, high: f32, width: f32, thin: bool) -> Bitmap {
    if !thin {
        return letters(writer, line, high, width, None);
    }
    let density = Canvas::DENSITY;
    writer.write(&Text {
        thin: true,
        ..Text::line(
            line,
            (high * density) as u16,
            (width * density).max(1.0) as u16,
        )
    })
}

/// A canvas that is a part of something larger, from `from` on.
struct Part {
    canvas: Canvas,
    from: Vec2,
}

impl Part {
    fn new(from: Vec2, size: Vec2) -> Part {
        Part {
            canvas: Canvas::new(size),
            from,
        }
    }

    fn rect(&mut self, at: Vec2, size: Vec2, colour: Colour) {
        self.canvas.rect(at - self.from, size, colour);
    }

    fn round(&mut self, at: Vec2, size: Vec2, radius: f32, colour: Colour) {
        self.canvas.round(at - self.from, size, radius, colour);
    }

    fn triangle(&mut self, corners: [Vec2; 3], colour: Colour) {
        self.canvas.triangle(corners.map(|c| c - self.from), colour);
    }

    fn write(&mut self, bitmap: &Bitmap, at: Vec2, before: f32, ink: Colour, under: Colour) {
        self.canvas
            .write(bitmap, at - self.from, before, ink, under);
    }

    /// A frame of `width` around a rectangle, inside it.
    fn outline(&mut self, at: Vec2, size: Vec2, width: f32, colour: Colour) {
        self.rect(at, vec2(size.x, width), colour);
        self.rect(at + vec2(0.0, size.y - width), vec2(size.x, width), colour);
        self.rect(at, vec2(width, size.y), colour);
        self.rect(at + vec2(size.x - width, 0.0), vec2(width, size.y), colour);
    }

    /// A dashed footpath, with straight stretches only.
    fn path(&mut self, points: &[IVec2]) {
        const DASH: f32 = 11.0;
        const SPACE: f32 = 7.0;
        const WIDE: f32 = 4.0;
        for pair in points.windows(2) {
            let (a, b) = (pair[0].as_vec2(), pair[1].as_vec2());
            let long = a.distance(b);
            if long < 0.5 {
                continue;
            }
            let way = (b - a) / long;
            let mut done = 0.0;
            while done < long {
                let to = (done + DASH).min(long);
                let (from, end) = (a + way * done, a + way * to);
                let low = from.min(end) - WIDE / 2.0;
                let size = (from - end).abs() + WIDE;
                self.rect(low, size, PATH);
                done = to + SPACE;
            }
        }
    }
}

fn workspace_colour(stop: &Stop) -> Option<Colour> {
    let which = stop.workspace()?;
    Some(Colour(which.colour(), 1.0).towards(PAPER, 0.35))
}

/// One panel of the sheet, the first on the left.
pub fn panel(writer: &mut Writer, sheet: &Sheet, panel: usize) -> Pixmap {
    let from = vec2(PANEL.x * panel as f32, 0.0);
    let mut part = Part::new(from, PANEL);
    part.rect(Vec2::ZERO, SHEET, PAPER);
    // The creases, darker on one side of each.
    for crease in 1..4 {
        let x = PANEL.x * crease as f32;
        part.rect(vec2(x - 2.0, 0.0), vec2(4.0, SHEET.y), CREASE);
    }
    part.rect(vec2(0.0, SHEET.y / 2.0 - 1.5), vec2(SHEET.x, 3.0), CREASE);
    part.outline(Vec2::ZERO, SHEET, 5.0, rgb(0xc9b48f));

    let title = letters(writer, "Where your windows are", 34.0, 600.0, None);
    part.write(&title, vec2(40.0, TITLE / 2.0 + 14.0), 0.0, INK, PAPER);
    let hint = words(writer, "Click a room to go there", 20.0, 330.0, true);
    part.write(
        &hint,
        vec2(SHEET.x - 40.0, TITLE / 2.0 + 16.0),
        1.0,
        FADED,
        PAPER,
    );

    if let Some(strip) = sheet.strip {
        let top = strip.as_vec2().y - 8.0;
        part.rect(
            vec2(6.0, top),
            vec2(SHEET.x - 12.0, SHEET.y - 6.0 - top),
            STRIP,
        );
        let all_spaces = (sheet.stops.iter()).all(|stop| stop.id != RoomId::Servers);
        let heading = if all_spaces {
            "Workspaces"
        } else {
            "Other rooms"
        };
        let heading = words(writer, heading, sheet.name as f32 * 0.8, 300.0, true);
        part.write(&heading, vec2(44.0, top + 20.0), 0.0, FADED, STRIP);
    }
    for path in &sheet.paths {
        part.path(path);
    }
    let name = sheet.name as f32;
    for dot in &sheet.dots {
        let at = dot.at.as_vec2();
        part.round(at - 6.0, Vec2::splat(12.0), 6.0, PATH);
        let line = words(writer, &dot.name, name * 0.75, 260.0, true);
        part.write(&line, at + vec2(12.0, 0.0), 0.0, FADED, PAPER);
    }
    for stop in &sheet.stops {
        draw_stop(&mut part, writer, stop, name);
    }
    part.canvas.pixels
}

fn draw_stop(part: &mut Part, writer: &mut Writer, stop: &Stop, name: f32) {
    let (at, size) = (stop.at.as_vec2(), stop.size.as_vec2());
    let under = if stop.workspace().is_some() {
        STRIP
    } else {
        PAPER
    };
    let fill = match workspace_colour(stop) {
        _ if stop.gone => GONE,
        Some(colour) => colour,
        None => PLAN,
    };
    let edge = if stop.home { 4.0 } else { 2.5 };
    part.rect(at, size, INK);
    part.rect(at + edge, size - 2.0 * edge, fill);
    for (pane, pane_size) in &stop.panes {
        let colour = if stop.gone { FADED } else { HIGHLIGHT };
        part.rect(pane.as_vec2(), pane_size.as_vec2(), colour);
    }
    let middle = at + size / 2.0;
    if let Some(which) = stop.workspace() {
        let number = letters(
            writer,
            &which.number().to_string(),
            size.y * 0.45,
            size.x,
            None,
        );
        part.write(&number, middle, 0.5, INK, fill);
    }
    if !stop.name.is_empty() {
        let line = letters(writer, &stop.name, name, (size.x + 60.0).max(140.0), None);
        let y = at.y + size.y + name * 0.75;
        part.write(
            &line,
            vec2(middle.x, y),
            0.5,
            if stop.gone { FADED } else { INK },
            under,
        );
        if stop.home {
            // A little house before its name.
            let wide = line.width as f32 / Canvas::DENSITY;
            let house = vec2(middle.x - wide / 2.0 - name * 0.5, y);
            let half = name * 0.32;
            part.rect(
                house - vec2(half * 0.8, 0.0),
                vec2(half * 1.6, half * 1.1),
                COVER,
            );
            part.triangle(
                [
                    house - vec2(half * 1.2, 0.0),
                    house + vec2(half * 1.2, 0.0),
                    house - vec2(0.0, half * 1.2),
                ],
                COVER,
            );
        }
        if stop.gone {
            let wide = line.width as f32 / Canvas::DENSITY;
            part.rect(vec2(middle.x - wide / 2.0, y - 1.5), vec2(wide, 3.0), INK);
        }
    }
    if !stop.via.is_empty() {
        let line = words(writer, &stop.via, name * 0.7, 260.0, true);
        part.write(
            &line,
            vec2(middle.x + 8.0, at.y - name * 0.5),
            0.0,
            FADED,
            under,
        );
    }
    if stop.here {
        let pin = middle - vec2(0.0, size.y * 0.1);
        part.round(pin - 8.0, Vec2::splat(16.0), 8.0, PIN);
        part.round(pin - 3.5, Vec2::splat(7.0), 3.5, CREAM);
        part.triangle(
            [
                pin + vec2(-6.0, 4.0),
                pin + vec2(6.0, 4.0),
                pin + vec2(0.0, 18.0),
            ],
            PIN,
        );
        let line = words(writer, "You are here", name * 0.7, 200.0, true);
        let y = at.y + size.y + name * 1.75;
        part.write(&line, vec2(middle.x, y), 0.5, PIN, under);
    }
}

/// The cover, or half of it: the outside of the first panel.
pub fn cover(writer: &mut Writer, fold: Fold) -> Pixmap {
    let (from, size) = match fold {
        Fold::Top => (Vec2::ZERO, BOOKLET),
        Fold::Bottom => (vec2(0.0, BOOKLET.y), BOOKLET),
        Fold::Whole => (Vec2::ZERO, PANEL),
    };
    let mut part = Part::new(from, size);
    part.rect(Vec2::ZERO, PANEL, COVER);
    part.outline(vec2(14.0, 14.0), PANEL - 28.0, 4.0, CREAM);
    part.rect(
        vec2(0.0, PANEL.y / 2.0 - 1.5),
        vec2(PANEL.x, 3.0),
        COVER_EDGE,
    );
    // A road that winds up all of it.
    for step in 0..120 {
        let t = step as f32 / 119.0;
        let y = PANEL.y * (1.0 - t);
        let x = PANEL.x * (0.5 + 0.28 * (t * 9.0).sin() * (1.0 - 0.4 * t));
        part.round(vec2(x - 11.0, y - 11.0), Vec2::splat(22.0), 11.0, ROAD);
        if step % 4 == 0 {
            part.rect(vec2(x - 1.5, y - 4.0), vec2(3.0, 8.0), CREAM);
        }
    }
    let title = letters(writer, "MAP", 96.0, 240.0, None);
    part.write(
        &title,
        vec2(PANEL.x / 2.0, PANEL.y * 0.62),
        0.5,
        CREAM,
        COVER,
    );
    let what = words(writer, "of your windows", 24.0, 240.0, true);
    part.write(
        &what,
        vec2(PANEL.x / 2.0, PANEL.y * 0.62 + 74.0),
        0.5,
        CREAM,
        COVER,
    );
    part.canvas.pixels
}

/// The tag beside a room you point at.
pub fn tag(writer: &mut Writer, tag: &Tag) -> Pixmap {
    let size = tag.size();
    let mut canvas = Canvas::new(size);
    canvas.rect(Vec2::ZERO, size, TAG_EDGE);
    canvas.round(Vec2::splat(2.0), size - 4.0, 8.0, TAG);
    canvas.round(vec2(14.0, 14.0), Vec2::splat(14.0), 7.0, TAG_EDGE);
    canvas.round(vec2(17.0, 17.0), Vec2::splat(8.0), 4.0, TAG);
    let path = words(writer, &tag.path, 20.0, size.x - 56.0, true);
    canvas.write(&path, vec2(38.0, 21.0), 0.0, FADED, TAG);
    for (index, (app, title)) in tag.rows.iter().enumerate() {
        let top = Tag::row(index);
        let (thumb, thumb_size) = THUMB;
        canvas.rect(top + thumb, thumb_size, rgb(0x2b2b33));
        let left = thumb.x + thumb_size.x + 12.0;
        let wide = size.x - left - 14.0;
        let (app, title) = match app.is_empty() {
            true => (title.as_str(), ""),
            false => (app.as_str(), title.as_str()),
        };
        let line = letters(writer, app, 21.0, wide, None);
        canvas.write(&line, top + vec2(left, 19.0), 0.0, INK, TAG);
        let line = words(writer, title, 18.0, wide, true);
        canvas.write(&line, top + vec2(left, 41.0), 0.0, FADED, TAG);
    }
    let mut y = Tag::row(tag.rows.len()).y;
    if tag.more > 0 {
        let more = format!("and {} more", tag.more);
        let line = words(writer, &more, 19.0, size.x - 40.0, true);
        canvas.write(&line, vec2(size.x / 2.0, y + 12.0), 0.5, FADED, TAG);
        y += 28.0;
    }
    let (foot, ink) = match tag {
        Tag { gone: true, .. } => ("It is not there", COVER),
        Tag { here: true, .. } => ("You are here", COVER),
        _ => ("Click to go there", FADED),
    };
    let line = words(writer, foot, 19.0, size.x - 40.0, true);
    canvas.write(&line, vec2(size.x / 2.0, y + TAG_FOOT / 2.0), 0.5, ink, TAG);
    canvas.pixels
}

/// The plain outside of a panel.
pub fn back(m: &mut Mesh, quad: &Quad) {
    let corner = |x: f32, y: f32| quad.centre + quad.across * x + quad.down * y;
    let corners = [
        corner(-0.5, -0.5),
        corner(0.5, -0.5),
        corner(0.5, 0.5),
        corner(-0.5, 0.5),
    ];
    let normal = quad.down.cross(quad.across).normalize_or(Vec3::Z);
    m.polygon(&corners, normal, BACK);
}

#[cfg(test)]
mod tests {
    use super::*;
    use defenestrate_world::{
        map::{Plan, Visit, lay_out},
        workspace::{RoomId, Workspace},
    };

    #[test]
    fn paints_every_part_of_it() {
        let mut writer = Writer::new();
        let visit = |id: RoomId, here| Visit {
            plan: Plan::of_dir(false, &[0, 1], &[]),
            id,
            windows: 2,
            home: false,
            here,
            gone: here,
        };
        let sheet = lay_out(&[
            visit(RoomId::Dir("/home/me".into()), true),
            visit(RoomId::Dir("/home/me/a".into()), false),
            visit(RoomId::Workspace(Workspace::numbered(3).unwrap()), false),
        ]);
        for index in 0..4 {
            let pixels = panel(&mut writer, &sheet, index);
            assert_eq!(pixels.width() as f32, PANEL.x * Canvas::DENSITY);
        }
        for fold in [Fold::Top, Fold::Bottom, Fold::Whole] {
            let pixels = cover(&mut writer, fold);
            let high = if fold == Fold::Whole {
                PANEL.y
            } else {
                BOOKLET.y
            };
            assert_eq!(pixels.height() as f32, high * Canvas::DENSITY);
        }
        let tag = Tag {
            path: "~/a".into(),
            rows: vec![
                ("foot".into(), "cargo test".into()),
                (String::new(), "x".into()),
            ],
            more: 3,
            here: false,
            gone: false,
        };
        let pixels = super::tag(&mut writer, &tag);
        assert_eq!(pixels.height() as f32, tag.size().y * Canvas::DENSITY);
    }
}
