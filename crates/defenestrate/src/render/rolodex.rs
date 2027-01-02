//! The Rolodex and its cards. A card is painted once, as a picture, so that it
//! can turn into a window and look the same on the way.

use super::{
    beeper, boom, clerk, clipboard, console,
    cozy::{FADED, FRAME, HIGHLIGHT, INK},
    folder, lens, map,
    mesh::{Colour, Mesh, rgb},
    servers,
    text::{Bitmap, Text, Writer},
    trash, walkman,
};
use defenestrate_world::{
    apps,
    rolodex::{CARD, FOOT, Pose, Rolodex, front},
    room::{Look, Quad},
};
use glam::{Vec2, Vec3, vec2, vec3};
use resvg::{
    tiny_skia::{
        FillRule, FilterQuality, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform,
    },
    usvg,
};
use std::{collections::HashMap, f32::consts::TAU, fs, path::Path, rc::Rc};

const PAPER: Colour = rgb(0xfdf6e6);
const LINES: Colour = rgb(0xb9cfdc);
const MARGIN: Colour = rgb(0xd9694f);
const MARKER: Colour = rgb(0xffd9a8);
const TERRACOTTA: Colour = rgb(0xc4523a);
const BRICK: Colour = rgb(0xa8432f);
const BRASS: Colour = rgb(0xe0ad4a);
const EDGE: Colour = rgb(0xc9b48c);
const PENCIL: Colour = rgb(0x9a7a5c);
const DIM: Colour = rgb(0xcbb294);
const TYPED: Colour = rgb(0xffd27d);
const RED: Colour = rgb(0xc4381f);

/// A card's own units: this high, and this wide in the Rolodex.
const HIGH: f32 = 268.0;
const WIDE: f32 = 440.0;
/// Pixels to each of them.
pub(super) const DENSITY: f32 = 2.0;
/// The largest icon on a card.
const ICON: f32 = 136.0;

/// What a card says about its app, other than who it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Note {
    None,
    /// You could take it.
    Offer,
    /// Its app is on the way. One of three dots is lit.
    Starting(u8),
    Failed,
    /// Its app runs, but shows nothing.
    NoWindow,
}

/// Something to paint. Also its name in the cache.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Face {
    App {
        name: String,
        what: String,
        icon: Option<String>,
        /// Bytes of the name to put a marker pen through.
        found: Option<(usize, usize)>,
        note: Note,
        /// In its own units.
        width: u16,
    },
    /// A card with no app, that says this or nothing.
    Blank(&'static str),
    /// The strip at the front: what you typed and how many cards there are.
    Label {
        left: String,
        right: String,
        typed: bool,
    },
    /// A folder that is out of its drawer.
    Folder {
        name: String,
        from: String,
        look: Look,
        copy: bool,
        /// How far it is on its way, if it is.
        percent: Option<u8>,
    },
    /// An open one.
    Spread {
        name: String,
        look: Look,
        properties: Vec<(String, String)>,
    },
    /// The beeper's screen.
    Beeper(beeper::Lines),
    /// The label on the Walkman's tape: where the sound comes out.
    Output(String),
    /// The tag on the boom mic. Its letters are this many pixels high.
    Listening {
        says: String,
        muted: bool,
        high: u16,
    },
    /// What Pam has for you to sign.
    Slip(Box<clerk::Page>),
    /// A paper out of the trash, smoothed out.
    Sheet(trash::Sheet),
    /// The paper of a photo: where it was taken, and when.
    Photo { place: String, date: String },
    Tape {
        place: String,
        date: String,
        length: String,
    },
    /// A panel of the open map, the first on the left.
    Map {
        sheet: Box<defenestrate_world::map::Sheet>,
        panel: usize,
    },
    /// The outside of its first panel.
    MapCover(defenestrate_world::map::Fold),
    /// What hangs in the room you point at on it.
    MapTag(super::map::Tag),
    /// What is in a rack of the server room, or one server that sticks out of it.
    Bay(Rc<servers::Bay>),
    /// The floor plan there.
    Plan(Rc<servers::Plan>),
    /// A rack on it, enlarged.
    Listing(Rc<servers::Listing>),
    /// The screen of a rack's console.
    Console(Rc<console::Screen>),
    /// What is on a page of the clipboard.
    Copied(Box<clipboard::Page>),
    /// The flag of one.
    Flag(clipboard::Flag),
    /// A button beneath something you hold up.
    Press(clipboard::Press),
}

impl Face {
    /// How wide a card is that has this shape.
    pub fn width(shape: Vec2) -> u16 {
        // In steps, so that a card on its way does not need a new picture for
        // every frame.
        let width = (HIGH * shape.x / shape.y / 20.0).round() * 20.0;
        width.clamp(160.0, 900.0) as u16
    }
}

/// Paints faces, and keeps the icons it has read.
pub struct Painter {
    icons: HashMap<String, Option<Pixmap>>,
}

pub(super) struct Canvas {
    pub pixels: Pixmap,
}

fn paint(colour: Colour) -> Paint<'static> {
    let [r, g, b] = [16, 8, 0].map(|shift| (colour.0 >> shift & 0xff) as u8);
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, 255);
    paint.anti_alias = true;
    paint
}

impl Canvas {
    pub const DENSITY: f32 = DENSITY;

    pub fn new(size: Vec2) -> Canvas {
        let pixels = (size * DENSITY).round().max(Vec2::ONE);
        let pixels = Pixmap::new(pixels.x as u32, pixels.y as u32);
        Canvas {
            pixels: pixels.expect("neither empty nor huge"),
        }
    }

    fn scale() -> Transform {
        Transform::from_scale(DENSITY, DENSITY)
    }

    pub fn rect(&mut self, at: Vec2, size: Vec2, colour: Colour) {
        if let Some(rect) = Rect::from_xywh(at.x, at.y, size.x, size.y) {
            self.pixels
                .fill_rect(rect, &paint(colour), Canvas::scale(), None);
        }
    }

    pub fn round(&mut self, at: Vec2, size: Vec2, radius: f32, colour: Colour) {
        let (to, r) = (at + size, radius);
        let mut path = PathBuilder::new();
        path.move_to(at.x + r, at.y);
        path.line_to(to.x - r, at.y);
        path.quad_to(to.x, at.y, to.x, at.y + r);
        path.line_to(to.x, to.y - r);
        path.quad_to(to.x, to.y, to.x - r, to.y);
        path.line_to(at.x + r, to.y);
        path.quad_to(at.x, to.y, at.x, to.y - r);
        path.line_to(at.x, at.y + r);
        path.quad_to(at.x, at.y, at.x + r, at.y);
        path.close();
        if let Some(path) = path.finish() {
            let (paint, rule) = (paint(colour), FillRule::Winding);
            self.pixels
                .fill_path(&path, &paint, rule, Canvas::scale(), None);
        }
    }

    pub fn triangle(&mut self, [a, b, c]: [Vec2; 3], colour: Colour) {
        let mut path = PathBuilder::new();
        path.move_to(a.x, a.y);
        path.line_to(b.x, b.y);
        path.line_to(c.x, c.y);
        path.close();
        if let Some(path) = path.finish() {
            let (paint, rule) = (paint(colour), FillRule::Winding);
            self.pixels
                .fill_path(&path, &paint, rule, Canvas::scale(), None);
        }
    }

    /// Lettering that is `before` its own width to the left of `at`, and
    /// centred on it vertically. Returns how wide it is.
    pub fn write(&mut self, bitmap: &Bitmap, at: Vec2, before: f32, ink: Colour, marker: Colour) {
        let size = vec2(bitmap.width as f32, bitmap.height as f32);
        let from = at * DENSITY - size * vec2(before, 0.5);
        let (left, top) = (from.x.round() as i32, from.y.round() as i32);
        let (ink, marker) = (ink.rgb() * 255.0, marker.rgb() * 255.0);
        let wide = self.pixels.width() as i32;
        let high = self.pixels.height() as i32;
        let data = self.pixels.data_mut();
        for y in 0..bitmap.height {
            for x in 0..bitmap.width {
                let from = (y * bitmap.width + x) as usize * 2;
                let (inked, marked) = (bitmap.ink[from], bitmap.ink[from + 1]);
                let (x, y) = (x + left, y + top);
                let inside = (0..wide).contains(&x) && (0..high).contains(&y);
                if !inside || inked == 0 && marked == 0 {
                    continue;
                }
                let to = (y * wide + x) as usize * 4;
                let pixel = &mut data[to..to + 4];
                let under = vec3(pixel[0].into(), pixel[1].into(), pixel[2].into());
                let under = under.lerp(marker, f32::from(marked) / 255.0);
                let done = under.lerp(ink, f32::from(inked) / 255.0);
                for (channel, value) in pixel.iter_mut().zip(done.to_array()) {
                    *channel = value.round() as u8;
                }
            }
        }
    }
}

/// One line as large as it can be, up to `high`, without getting too wide.
pub(super) fn letters(
    writer: &mut Writer,
    line: &str,
    high: f32,
    width: f32,
    mark: Mark,
) -> Bitmap {
    fitted(writer, line, high, width, mark, false)
}

/// The same with thin strokes, which is not how our own words look.
pub(super) fn thin_letters(writer: &mut Writer, line: &str, high: f32, width: f32) -> Bitmap {
    fitted(writer, line, high, width, None, true)
}

fn fitted(
    writer: &mut Writer,
    line: &str,
    high: f32,
    width: f32,
    mark: Mark,
    thin: bool,
) -> Bitmap {
    let max = (width * DENSITY).max(1.0) as u16;
    let mut write = |size: f32, max| {
        writer.write(&Text {
            marked: mark,
            thin,
            ..Text::line(line, (size * DENSITY) as u16, max)
        })
    };
    let wide = write(high, 4 * WIDE as u16);
    let fits = f32::from(max) / wide.width as f32;
    if fits >= 1.0 {
        return wide;
    }
    // Still too long, it loses its middle.
    write(high * (fits * 0.98).max(0.5), max)
}

pub(super) type Mark = Option<(usize, usize)>;

/// Paper left at the start of a line this high.
fn indent(high: f32) -> f32 {
    high * 0.4
}

impl Painter {
    pub fn new() -> Painter {
        Painter {
            icons: HashMap::new(),
        }
    }

    pub fn paint(&mut self, writer: &mut Writer, face: &Face) -> Pixmap {
        match face {
            Face::App {
                name,
                what,
                icon,
                found,
                note,
                width,
            } => {
                let width = f32::from(*width);
                let mut card = blank(width);
                heading(&mut card, writer, name, *found);
                self.body(&mut card, writer, (name, what, icon.as_deref()), *note);
                card.pixels
            }
            Face::Blank(says) => {
                let mut card = blank(WIDE);
                if !says.is_empty() {
                    let line = letters(writer, says, 34.0, WIDE - 20.0, None);
                    let at = vec2(20.0 - indent(34.0), 31.0);
                    card.write(&line, at, 0.0, PENCIL, PAPER);
                }
                card.pixels
            }
            Face::Label { left, right, typed } => {
                let size = vec2(480.0, 62.0);
                let mut label = Canvas::new(size);
                label.rect(Vec2::ZERO, size, INK);
                let ink = if *typed { TYPED } else { DIM };
                let line = letters(writer, left, 36.0, 310.0, None);
                label.write(&line, vec2(4.0, 31.0), 0.0, ink, INK);
                let line = letters(writer, right, 27.0, 170.0, None);
                label.write(&line, vec2(size.x - 4.0, 32.0), 1.0, DIM, INK);
                label.pixels
            }
            Face::Folder {
                name,
                from,
                look,
                copy,
                percent,
            } => folder::shut(writer, (name, from), *look, *copy, *percent),
            Face::Spread {
                name,
                look,
                properties,
            } => folder::spread(writer, name, *look, properties),
            Face::Beeper(lines) => beeper::screen(writer, lines),
            Face::Output(name) => walkman::label(writer, name),
            Face::Listening { says, muted, high } => boom::tag(writer, says, *muted, *high),
            Face::Slip(page) => clerk::page(writer, page),
            Face::Sheet(sheet) => trash::sheet(writer, sheet),
            Face::Photo { place, date } => lens::photo(writer, place, date),
            Face::Tape {
                place,
                date,
                length,
            } => lens::tape(writer, place, date, length),
            Face::Map { sheet, panel } => map::panel(writer, sheet, *panel),
            Face::MapCover(fold) => map::cover(writer, *fold),
            Face::MapTag(tag) => map::tag(writer, tag),
            Face::Bay(bay) => servers::bay(writer, bay),
            Face::Plan(plan) => servers::plan(writer, plan),
            Face::Listing(listing) => servers::listing(writer, listing),
            Face::Console(screen) => console::screen(writer, screen),
            Face::Copied(page) => clipboard::page(writer, page),
            Face::Flag(flag) => clipboard::flag(writer, flag),
            Face::Press(press) => clipboard::press(writer, press),
        }
    }

    /// The icon, what the app is and how it is doing.
    fn body(
        &mut self,
        card: &mut Canvas,
        writer: &mut Writer,
        (name, what, icon): (&str, &str, Option<&str>),
        note: Note,
    ) {
        let width = card.pixels.width() as f32 / DENSITY;
        let side = ICON.min(width * 0.31);
        let dim = matches!(note, Note::Failed | Note::NoWindow);
        self.icon(card, writer, name, icon, vec2(24.0, 92.0), side, dim);
        if dim {
            stamp(card, writer, note);
            return;
        }
        let left = 24.0 + side + 22.0;
        let room = width - left - 6.0;
        if !what.is_empty() {
            let line = letters(writer, what, 28.0, room, None);
            card.write(&line, vec2(left - indent(28.0), 124.0), 0.0, INK, PAPER);
        }
        let at = vec2(left - indent(24.0), 165.0);
        match note {
            Note::Offer => {
                let line = letters(writer, "Enter to take it", 24.0, room, None);
                card.write(&line, at, 0.0, PENCIL, PAPER);
            }
            Note::Starting(lit) => {
                let line = letters(writer, "Starting", 24.0, room, None);
                card.write(&line, at, 0.0, PENCIL, PAPER);
                let from = at.x + line.width as f32 / DENSITY;
                for dot in 0..3 {
                    let colour = if dot == lit { HIGHLIGHT } else { rgb(0xe0c9a4) };
                    let at = vec2(from + 17.0 * f32::from(dot), 162.0);
                    card.round(at, Vec2::splat(10.0), 5.0, colour);
                }
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn icon(
        &mut self,
        card: &mut Canvas,
        writer: &mut Writer,
        name: &str,
        icon: Option<&str>,
        at: Vec2,
        side: f32,
        dim: bool,
    ) {
        let read = icon.and_then(|icon| {
            let known = self.icons.entry(icon.to_owned());
            known.or_insert_with(|| read_icon(icon)).as_ref()
        });
        let made;
        let picture = match read {
            Some(picture) => picture,
            None => {
                made = initial(writer, name);
                &made
            }
        };
        let scale = side * DENSITY / picture.width() as f32;
        let place = Transform::from_translate(at.x * DENSITY, at.y * DENSITY);
        let paint = PixmapPaint {
            opacity: if dim { 0.35 } else { 1.0 },
            quality: FilterQuality::Bilinear,
            ..PixmapPaint::default()
        };
        let place = place.pre_scale(scale, scale);
        card.pixels
            .draw_pixmap(0, 0, picture.as_ref(), &paint, place, None);
    }
}

fn blank(width: f32) -> Canvas {
    let mut card = Canvas::new(vec2(width, HIGH));
    card.rect(Vec2::ZERO, vec2(width, HIGH), PAPER);
    let mut y = 112.0;
    while y < HIGH {
        card.rect(vec2(0.0, y), vec2(width, 2.0), LINES);
        y += 34.0;
    }
    card.rect(vec2(0.0, 64.0), vec2(width, 4.0), MARGIN);
    card
}

/// The name, and its first letter on a tab.
fn heading(card: &mut Canvas, writer: &mut Writer, name: &str, found: Mark) {
    let width = card.pixels.width() as f32 / DENSITY;
    let line = letters(writer, name, 38.0, width - 62.0, found);
    let at = vec2(20.0 - indent(38.0), 31.0);
    card.write(&line, at, 0.0, INK, MARKER);
    let side = Vec2::splat(38.0);
    card.round(vec2(width - 52.0, 11.0), side, 6.0, TERRACOTTA);
    let line = letters(writer, &first_letter(name), 27.0, 60.0, None);
    card.write(&line, vec2(width - 33.0, 30.0), 0.5, PAPER, TERRACOTTA);
}

fn first_letter(name: &str) -> String {
    let first = name.chars().find(|c| !c.is_whitespace()).into_iter();
    first.flat_map(char::to_uppercase).collect()
}

/// In place of a missing icon: the first letter, on a colour of its own.
fn initial(writer: &mut Writer, name: &str) -> Pixmap {
    const COLOURS: [u32; 6] = [0x3f7264, 0x35506e, 0xa6762b, 0x8a5636, 0x7d1fa0, 0x5a4632];
    let sum: usize = name.bytes().map(usize::from).sum();
    let mut tile = Canvas::new(Vec2::splat(ICON));
    let colour = rgb(COLOURS[sum % COLOURS.len()]);
    tile.round(Vec2::ZERO, Vec2::splat(ICON), 26.0, colour);
    let line = letters(writer, &first_letter(name), 84.0, 2.0 * ICON, None);
    tile.write(&line, Vec2::splat(ICON / 2.0), 0.5, PAPER, colour);
    tile.pixels
}

/// What became of an app that shows nothing, at an angle.
fn stamp(card: &mut Canvas, writer: &mut Writer, note: Note) {
    let (says, colour) = match note {
        Note::Failed => ("DID NOT START", RED),
        _ => ("NO WINDOW", FADED),
    };
    let width = card.pixels.width() as f32 / DENSITY;
    let high = 36.0_f32.min(width * 0.09);
    let middle = vec2(width * 0.5, 148.0);
    rubber(card, writer, says, colour, PAPER, high, middle);
}

/// What a rubber stamp leaves on paper of this colour, at an angle.
pub(super) fn rubber(
    card: &mut Canvas,
    writer: &mut Writer,
    says: &str,
    colour: Colour,
    paper: Colour,
    high: f32,
    middle: Vec2,
) {
    let width = card.pixels.width() as f32 / DENSITY;
    let line = letters(writer, says, high, width, None);
    let size = vec2(line.width as f32 / DENSITY, 58.0_f32.max(high * 1.45));
    let mut stamp = Canvas::new(size + 5.0);
    stamp.rect(Vec2::ZERO, size + 5.0, paper);
    let edge = Rect::from_xywh(2.5, 2.5, size.x, size.y).map(PathBuilder::from_rect);
    if let Some(edge) = edge {
        let stroke = Stroke {
            width: 5.0,
            ..Stroke::default()
        };
        let scale = Canvas::scale();
        stamp
            .pixels
            .stroke_path(&edge, &paint(colour), &stroke, scale, None);
    }
    stamp.write(&line, size / 2.0 + 2.5, 0.5, colour, paper);
    let middle = middle * DENSITY;
    let place = Transform::from_translate(middle.x, middle.y).pre_rotate(-7.0);
    let half = vec2(stamp.pixels.width() as f32, stamp.pixels.height() as f32) / 2.0;
    let place = place.pre_translate(-half.x, -half.y);
    let paint = PixmapPaint {
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    };
    card.pixels
        .draw_pixmap(0, 0, stamp.pixels.as_ref(), &paint, place, None);
}

/// An app's own icon, as sharp as a card can show it.
fn read_icon(name: &str) -> Option<Pixmap> {
    let path = apps::icon(name, &apps::data_dirs())?;
    let side = (ICON * DENSITY) as u32;
    let mut icon = Pixmap::new(side, side)?;
    let fit = |width: f32, height: f32| {
        let scale = side as f32 / width.max(height);
        let left = (vec2(side as f32, side as f32) - vec2(width, height) * scale) / 2.0;
        Transform::from_translate(left.x, left.y).pre_scale(scale, scale)
    };
    let data = fs::read(&path).ok()?;
    if path.extension() == Some("png".as_ref()) {
        let picture = Pixmap::decode_png(&data).ok()?;
        let paint = PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..PixmapPaint::default()
        };
        let (width, height) = (picture.width() as f32, picture.height() as f32);
        icon.draw_pixmap(0, 0, picture.as_ref(), &paint, fit(width, height), None);
    } else {
        let options = usvg::Options {
            resources_dir: path.parent().map(Path::to_owned),
            ..usvg::Options::default()
        };
        let tree = usvg::Tree::from_data(&data, &options, &usvg::Resolvers::default()).ok()?;
        let size = tree.size();
        resvg::render(&tree, fit(size.width(), size.height()), &mut icon.as_mut());
    }
    Some(icon)
}

/// How the Rolodex is right now.
pub struct Shows<'a> {
    pub rolodex: &'a Rolodex,
    /// It has the keyboard.
    pub open: bool,
    /// The card the mouse is on.
    pub pointed: Option<usize>,
    /// The one you took out, still on its way.
    pub gone: Option<usize>,
}

/// The Rolodex with the cards you can see.
pub fn rolodex(m: &mut Mesh, faces: &mut Vec<(Quad, Face)>, pose: &Pose, shows: &Shows) {
    let point = |own| pose.point(own);
    let middle = FOOT + vec3(0.0, -0.018, 0.05);
    let mut block = |a: Vec3, b: Vec3, colour| m.held_block(&point, middle + a, middle + b, colour);
    for side in [-0.112, 0.112] {
        let (from, to) = (
            vec3(side - 0.005, -0.075, -0.022),
            vec3(side + 0.005, 0.012, 0.022),
        );
        block(from, to, TERRACOTTA);
    }
    let (from, to) = (vec3(-0.125, -0.085, -0.05), vec3(0.125, -0.072, 0.05));
    block(from, to, BRICK);
    for (from, to, radius, colour) in [
        (-0.107, 0.107, 0.03, FRAME),
        (-0.142, -0.118, 0.027, BRASS),
        (0.118, 0.142, 0.027, BRASS),
    ] {
        drum(m, pose, middle, [from, to], radius, colour);
    }

    let (matching, all) = shows.rolodex.count();
    if matching == 0 {
        let says = if all == 0 {
            "No applications found"
        } else {
            "Nothing by that name"
        };
        faces.push((pose.quad(&front()), Face::Blank(says)));
    }
    for card in shows.rolodex.cards() {
        if shows.gone == Some(card.index) {
            continue;
        }
        let pointed = shows.pointed == Some(card.index);
        let own = card.quad(pointed, pose.together);
        let face = if card.turned() {
            Face::Blank("")
        } else {
            let entry = card.entry;
            Face::App {
                name: entry.name.clone(),
                what: entry.what.clone(),
                icon: entry.icon.clone(),
                found: card.found.clone().map(|found| (found.start, found.end)),
                note: if shows.open { Note::Offer } else { Note::None },
                width: WIDE as u16,
            }
        };
        faces.push((pose.quad(&own), face));
        let next = shows.pointed.is_none() && card.depth.abs() < 0.5;
        let colour = if shows.open && (pointed || next) {
            HIGHLIGHT
        } else {
            EDGE
        };
        const LINE: f32 = 0.0013;
        let (x, y) = (
            own.across * (0.5 + LINE / CARD.x),
            own.down * (0.5 + LINE / CARD.y),
        );
        let c = own.centre + Vec3::Z * 0.0009;
        let corners = [c - x - y, c + x - y, c + x + y, c - x + y];
        m.polygon(&corners.map(point), Vec3::Y, colour);
    }

    let query = shows.rolodex.query();
    let typed = shows.open && !query.is_empty();
    let left = match (shows.open, typed) {
        (false, _) => "Applications".into(),
        (true, false) => "Type a name".into(),
        (true, true) => format!("{query}|"),
    };
    let right = match (matching, all) {
        (_, 1) if !typed => "1 app".into(),
        _ if typed => format!("{matching} of {all}"),
        _ => format!("{all} apps"),
    };
    let label = Quad {
        centre: FOOT + vec3(0.0, -0.017, -0.012),
        across: Vec3::X * CARD.x,
        down: Vec3::NEG_Y * 0.026,
    };
    faces.push((pose.quad(&label), Face::Label { left, right, typed }));
}

/// A round bar lying from left to right.
fn drum(m: &mut Mesh, pose: &Pose, middle: Vec3, x: [f32; 2], radius: f32, colour: Colour) {
    const SIDES: usize = 14;
    let at = |i: usize, x: f32| {
        let angle = i as f32 / SIDES as f32 * TAU;
        pose.point(middle + vec3(x, angle.sin() * radius, angle.cos() * radius))
    };
    for i in 0..SIDES {
        let angle = (i as f32 + 0.5) / SIDES as f32 * TAU;
        // Lit from above and from where you are.
        let light = 0.88 + 0.16 * angle.sin() - 0.08 * angle.cos();
        let side = [at(i, x[0]), at(i, x[1]), at(i + 1, x[1]), at(i + 1, x[0])];
        m.polygon(&side, Vec3::Y, colour.lit(light));
    }
    for x in x {
        let cap: Vec<Vec3> = (0..SIDES).map(|i| at(i, x)).collect();
        m.polygon(&cap, Vec3::Y, colour.lit(0.86));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(name: &str, icon: Option<&str>, note: Note, width: u16) -> Face {
        Face::App {
            name: name.into(),
            what: "Something that is rather long to say".into(),
            icon: icon.map(str::to_owned),
            found: Some((0, 1)),
            note,
            width,
        }
    }

    #[test]
    fn paints_a_card_for_anything() {
        let (mut painter, mut writer) = (Painter::new(), Writer::new());
        for name in ["Files", "名前", "", " ", &"long ".repeat(60)] {
            for note in [Note::Offer, Note::Starting(1), Note::Failed, Note::NoWindow] {
                for width in [160, 440, 900] {
                    let card = painter.paint(&mut writer, &face(name, None, note, width));
                    assert_eq!(card.width(), u32::from(width) * 2);
                    // An app window has no holes in it, and nor does its card.
                    assert!(card.pixels().iter().all(|p| p.is_opaque()));
                }
            }
        }
    }

    #[test]
    fn shows_icons_of_either_kind_and_survives_bad_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
            <rect width="8" height="8" fill="#00ff00"/></svg>"##;
        let mut square = Pixmap::new(20, 20).unwrap();
        square.fill(resvg::tiny_skia::Color::from_rgba8(0, 255, 0, 255));
        let png = square.encode_png().unwrap();
        let files = [
            ("a.svg", svg.as_bytes(), true),
            ("b.png", &png[..], true),
            ("c.svg", b"<svg", false),
            ("d.png", b"", false),
        ];
        let (mut painter, mut writer) = (Painter::new(), Writer::new());
        for (name, data, good) in files {
            let path = tmp.path().join(name);
            fs::write(&path, data).unwrap();
            let face = face("X", path.to_str(), Note::Offer, 440);
            let card = painter.paint(&mut writer, &face);
            let green = |p: &&resvg::tiny_skia::PremultipliedColorU8| {
                p.green() > 250 && p.red() < 5 && p.blue() < 5
            };
            let count = card.pixels().iter().filter(green).count();
            assert_eq!(count > 70_000, good, "{name}: {count} pixels");
        }
    }
}
