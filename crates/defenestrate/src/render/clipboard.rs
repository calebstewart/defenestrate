//! The clipboard in your bag: its board and clip, the pages and their flags. And the
//! buttons beneath what you hold up, with one of which things get onto it.

use super::{
    cozy::{CREAM, FADED, FRAME, HIGHLIGHT, INK},
    lens,
    mesh::{Colour, Mesh, rgb},
    rolodex::{Canvas, letters, rubber, thin_letters},
    text::Writer,
};
use defenestrate_world::{
    clipboard::{FLAG, PAGE, PAGE_AT, Pose, SIZE, TOP, WIDER},
    room::Quad,
};
use glam::{Vec2, Vec3, vec2};
use resvg::{
    tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform},
    usvg,
};
use std::{
    f32::consts::FRAC_PI_2,
    hash::{Hash, Hasher},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
};

const BOARD: Colour = rgb(0x3f7264);
const EDGE: Colour = rgb(0x24463d);
const BRASS: Colour = rgb(0xe0ad4a);
const DARK_BRASS: Colour = rgb(0xb9862c);
const SHINE: Colour = rgb(0xf4cf80);
const PAPER: Colour = rgb(0xfffdf6);
const UNDER: Colour = rgb(0xece2ca);
const LINES: Colour = rgb(0xb9cfdc);
const MARGIN: Colour = rgb(0xd9694f);
const PENCIL: Colour = rgb(0x8d7358);
const RED: Colour = rgb(0xc4381f);
const KRAFT: Colour = rgb(0xe5d3b3);
const TAN: Colour = rgb(0xd8bb93);
const WAX: Colour = rgb(0xc4523a);
const FOLDER: Colour = rgb(0xedc77f);
const EMPTY: Colour = rgb(0xeadfca);

/// What is on a page, as far as you see it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Page {
    pub shows: Shows,
    /// Where it is from, and when.
    pub foot: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Shows {
    Text {
        /// As much as could ever fit.
        start: String,
        /// How many lines all of it has.
        lines: usize,
    },
    Picture {
        scan: Option<Scan>,
        says: String,
    },
    Files {
        /// The first of them, and whether they are gone.
        names: Vec<(String, bool)>,
        below: String,
        /// None of them is there any more.
        gone: bool,
    },
    Photo {
        scan: Option<Scan>,
        says: String,
    },
    Tape {
        /// What is on its own label.
        place: String,
        date: String,
        length: String,
        says: String,
    },
    /// Nothing that could be shown or kept.
    Note {
        title: String,
        says: [String; 2],
    },
    /// It is in an envelope.
    Secret,
    Nothing,
}

/// How many names there is room for.
pub const NAMES: usize = 6;
/// How much of a text anybody could see.
pub const START: usize = 1200;

/// A picture, small enough for a page.
#[derive(Debug, Clone)]
pub struct Scan {
    /// Each has its own.
    id: u64,
    pixels: Arc<Pixmap>,
    /// Of the whole picture.
    pub size: (u32, u32),
}

impl PartialEq for Scan {
    fn eq(&self, other: &Scan) -> bool {
        self.id == other.id
    }
}

impl Eq for Scan {}

impl Hash for Scan {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

/// The largest that a picture on a page may be.
const SEEN: Vec2 = vec2(450.0, 400.0);
/// The most pixels that are looked at. A file may claim any number.
const MOST: f32 = 40e6;

impl Scan {
    /// Read a PNG, JPEG, GIF or WebP file. This may take a while.
    pub fn read(file: &Arc<Vec<u8>>) -> Option<Scan> {
        let kind = match &file[..] {
            [0x89, b'P', b'N', b'G', ..] => usvg::ImageKind::PNG(file.clone()),
            [0xff, 0xd8, 0xff, ..] => usvg::ImageKind::JPEG(file.clone()),
            [b'G', b'I', b'F', b'8', ..] => usvg::ImageKind::GIF(file.clone()),
            [
                b'R',
                b'I',
                b'F',
                b'F',
                _,
                _,
                _,
                _,
                b'W',
                b'E',
                b'B',
                b'P',
                ..,
            ] => usvg::ImageKind::WEBP(file.clone()),
            _ => return None,
        };
        let mut resolvers = usvg::Resolvers::default();
        resolvers.image_href.resolve_string = Box::new(move |_, _, _| Some(kind.clone()));
        // It is as large as the picture, which has not been decoded yet.
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="it"/></svg>"#;
        let tree = usvg::Tree::from_str(svg, &usvg::Options::default(), &resolvers).ok()?;
        let size = tree.root().abs_bounding_box()?;
        let size = vec2(size.width(), size.height()).round();
        if size.cmplt(Vec2::ONE).any() || size.x * size.y > MOST {
            return None;
        }
        let mut whole = Pixmap::new(size.x as u32, size.y as u32)?;
        resvg::render(&tree, Transform::identity(), &mut whole.as_mut());
        Scan::of(whole)
    }

    fn of(whole: Pixmap) -> Option<Scan> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let size = (whole.width(), whole.height());
        let full = vec2(size.0 as f32, size.1 as f32);
        let fits = (SEEN * Canvas::DENSITY / full).min_element().min(1.0);
        // By halves, as anything more at a time leaves pixels out.
        let mut pixels = whole;
        loop {
            let by = fits * full.x / pixels.width() as f32;
            if by >= 1.0 {
                break;
            }
            let by = by.max(0.5);
            let small = |side: u32| ((side as f32 * by).round() as u32).max(1);
            let mut next = Pixmap::new(small(pixels.width()), small(pixels.height()))?;
            let scale = Transform::from_scale(
                next.width() as f32 / pixels.width() as f32,
                next.height() as f32 / pixels.height() as f32,
            );
            next.draw_pixmap(0, 0, pixels.as_ref(), &smooth(), scale, None);
            if next.width() == pixels.width() {
                break;
            }
            pixels = next;
        }
        Some(Scan {
            id: NEXT.fetch_add(1, Relaxed),
            pixels: Arc::new(pixels),
            size,
        })
    }

    /// In the middle of this, as large as it can be.
    fn draw(&self, c: &mut Canvas, at: Vec2, room: Vec2) -> (Vec2, Vec2) {
        let own = vec2(self.pixels.width() as f32, self.pixels.height() as f32);
        let fits = (room / own).min_element();
        // Small ones are not blown up to mush.
        let size = own * fits.min(4.0);
        let from = at + (room - size) / 2.0;
        let scale = size.x / own.x * Canvas::DENSITY;
        let to = from * Canvas::DENSITY;
        let place = Transform::from_translate(to.x, to.y).pre_scale(scale, scale);
        c.rect(from, size, rgb(0xffffff));
        c.pixels
            .draw_pixmap(0, 0, self.pixels.as_ref().as_ref(), &smooth(), place, None);
        (from, size)
    }
}

fn smooth() -> PixmapPaint {
    PixmapPaint {
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    }
}

/// The left end of every line, and how far apart they are.
const LEFT: f32 = 68.0;
const STEP: f32 = 44.0;
const FIRST: f32 = 78.0;
const FOOT: f32 = 664.0;
/// How many lines there is room for, above what comes below.
const ROWS: usize = 11;

fn indent(high: f32) -> f32 {
    high * 0.4
}

pub fn page(writer: &mut Writer, page: &Page) -> Pixmap {
    let mut c = Canvas::new(PAGE);
    c.rect(Vec2::ZERO, PAGE, PAPER);
    let middle = PAGE.x / 2.0;
    if let Shows::Text { .. } | Shows::Secret | Shows::Nothing = page.shows {
        for row in 0..12 {
            let y = 100.0 + STEP * row as f32;
            c.rect(vec2(0.0, y - 1.0), vec2(PAGE.x, 2.0), LINES);
        }
        c.rect(vec2(51.0, 0.0), vec2(2.0, PAGE.y), MARGIN);
    }
    match &page.shows {
        Shows::Text { start, lines } => {
            let density = Canvas::DENSITY;
            let high = 33.0;
            let wide = PAGE.x - LEFT - 14.0 + 2.0 * indent(high);
            let sizes = ((high * density) as u16, (wide * density) as u16);
            let (shown, read) = writer.wrap(start, sizes.0, sizes.1, ROWS);
            for (row, line) in shown.iter().enumerate() {
                let line = thin_letters(writer, line, high, wide + 20.0);
                let at = vec2(LEFT - indent(high), FIRST + STEP * row as f32);
                c.write(&line, at, 0.0, INK, PAPER);
            }
            let seen = start[..read].matches('\n').count();
            let more = lines.saturating_sub(seen);
            let below = match (read < start.trim_end().len(), more) {
                (false, 0 | 1) => None,
                (_, 0 | 1) => Some("… and more".into()),
                (_, more) => Some(format!("… and {more} more lines")),
            };
            if let Some(below) = below {
                let line = letters(writer, &below, 27.0, 420.0, None);
                let at = vec2(LEFT - indent(27.0), FIRST + STEP * ROWS as f32);
                c.write(&line, at, 0.0, PENCIL, PAPER);
            }
        }
        Shows::Picture { scan, says } => {
            let (at, room) = (vec2(35.0, 60.0), vec2(450.0, 400.0));
            match scan {
                Some(scan) => {
                    let (from, size) = scan.draw(&mut c, at, room);
                    frame(&mut c, from, size);
                }
                None => {
                    let (from, size) = (vec2(35.0, 114.0), vec2(450.0, 286.0));
                    c.rect(from, size, EMPTY);
                    frame(&mut c, from, size);
                }
            }
            centred(&mut c, writer, says, 32.0, 510.0, INK);
        }
        Shows::Files { names, below, gone } => {
            for (row, (name, lost)) in names.iter().enumerate() {
                let y = 94.0 + 78.0 * row as f32;
                let (folder, ink) = if *lost {
                    (rgb(0xd2d2d2), FADED)
                } else {
                    (FOLDER, INK)
                };
                c.round(vec2(35.0, y), vec2(44.0, 24.0), 5.0, folder.lit(0.9));
                c.round(vec2(35.0, y + 10.0), vec2(85.0, 50.0), 5.0, folder);
                let line = letters(writer, name, 32.0, 360.0, None);
                let wide = line.width as f32 / Canvas::DENSITY;
                c.write(&line, vec2(140.0, y + 34.0), 0.0, ink, PAPER);
                if *lost {
                    let from = vec2(140.0 + indent(32.0), y + 34.0);
                    c.rect(from, vec2(wide - 2.0 * indent(32.0), 3.0), FADED);
                }
            }
            let y = 94.0 + 78.0 * names.len() as f32 + 22.0;
            let line = letters(writer, below, 27.0, 460.0, None);
            c.write(&line, vec2(35.0 - indent(27.0), y), 0.0, PENCIL, PAPER);
            if *gone {
                let y = (y + 110.0).min(570.0);
                rubber(&mut c, writer, "GONE", RED, PAPER, 58.0, vec2(middle, y));
            }
        }
        Shows::Photo { scan, says } => {
            let (from, size) = (vec2(45.0, 70.0), vec2(430.0, 400.0));
            c.rect(from + 5.0, size, rgb(0xe2dac8));
            c.rect(from, size, rgb(0xd8cdb8));
            c.rect(from + 1.5, size - 3.0, rgb(0xfdf8ec));
            let (at, room) = (from + 18.0, vec2(394.0, 320.0));
            c.rect(at, room, rgb(0x24261f));
            if let Some(scan) = scan {
                scan.draw(&mut c, at, room);
            }
            centred(&mut c, writer, says, 32.0, 520.0, INK);
        }
        Shows::Tape {
            place,
            date,
            length,
            says,
        } => {
            let tape = lens::tape(writer, place, date, length);
            let wide = 430.0;
            let scale = wide * Canvas::DENSITY / tape.width() as f32;
            let to = vec2(45.0, 130.0) * Canvas::DENSITY;
            let place = Transform::from_translate(to.x, to.y).pre_scale(scale, scale);
            c.pixels
                .draw_pixmap(0, 0, tape.as_ref(), &smooth(), place, None);
            let line = letters(writer, says, 32.0, 460.0, None);
            c.write(&line, vec2(middle, 464.0), 0.5, INK, PAPER);
        }
        Shows::Note { title, says } => {
            let (from, size) = (vec2(35.0, 114.0), vec2(450.0, 286.0));
            c.rect(from, size, EMPTY);
            let line = letters(writer, title, 34.0, 430.0, None);
            c.write(&line, from + size / 2.0, 0.5, INK, EMPTY);
            centred(&mut c, writer, &says[0], 29.0, 458.0, INK);
            centred(&mut c, writer, &says[1], 29.0, 500.0, INK);
        }
        Shows::Secret => {
            let (at, size) = (vec2(40.0, 174.0), vec2(440.0, 280.0));
            c.round(at, size, 8.0, KRAFT);
            let flap = [vec2(0.0, 6.0), vec2(220.0, 162.0), vec2(440.0, 6.0)];
            c.triangle(flap.map(|p| p + at), rgb(0x8f6a4a));
            let flap = [vec2(6.0, 4.0), vec2(220.0, 156.0), vec2(434.0, 4.0)];
            c.triangle(flap.map(|p| p + at), TAN);
            let seal = at + vec2(220.0, 156.0);
            c.round(seal - 36.0, Vec2::splat(72.0), 36.0, WAX);
            c.round(
                seal - vec2(11.0, 18.0),
                Vec2::splat(22.0),
                11.0,
                WAX.lit(0.6),
            );
            c.rect(seal - vec2(6.0, 0.0), vec2(12.0, 20.0), WAX.lit(0.6));
            centred(&mut c, writer, "Something secret", 32.0, 514.0, INK);
        }
        Shows::Nothing => centred(&mut c, writer, "Nothing copied yet", 32.0, 300.0, PENCIL),
    }
    if !page.foot.is_empty() {
        let line = letters(writer, &page.foot, 24.0, 420.0, None);
        c.write(&line, vec2(LEFT - indent(24.0), FOOT), 0.0, PENCIL, PAPER);
    }
    c.pixels
}

fn centred(c: &mut Canvas, writer: &mut Writer, says: &str, high: f32, y: f32, ink: Colour) {
    let line = letters(writer, says, high, 460.0, None);
    c.write(&line, vec2(PAGE.x / 2.0, y), 0.5, ink, PAPER);
}

fn frame(c: &mut Canvas, from: Vec2, size: Vec2) {
    const LINE: f32 = 4.0;
    for (at, size) in [
        (from - LINE, vec2(size.x + 2.0 * LINE, LINE)),
        (from - LINE, vec2(LINE, size.y + 2.0 * LINE)),
        (
            vec2(from.x - LINE, from.y + size.y),
            vec2(size.x + 2.0 * LINE, LINE),
        ),
        (
            vec2(from.x + size.x, from.y - LINE),
            vec2(LINE, size.y + 2.0 * LINE),
        ),
    ] {
        c.rect(at, size, TAN);
    }
}

/// What kind of thing a page has on it, which its flag shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Text,
    Picture,
    Files,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Flag {
    pub says: String,
    pub kind: Kind,
    /// You look at its page.
    pub now: bool,
    /// The mouse is on it.
    pub hot: bool,
}

pub fn flag(writer: &mut Writer, flag: &Flag) -> Pixmap {
    let size = FLAG + Vec2::X * if flag.now { WIDER } else { 0.0 };
    let paper = match flag.kind {
        _ if flag.now => HIGHLIGHT,
        Kind::Text => rgb(0xf6e3b4),
        Kind::Picture => rgb(0xa9d3c6),
        Kind::Files => FOLDER,
    };
    let paper = if flag.hot {
        paper.pale(rgb(0xffffff))
    } else {
        paper
    };
    let mut c = Canvas::new(size);
    c.round(vec2(-20.0, 0.0), size + vec2(20.0, 0.0), 6.0, paper);
    let line = letters(writer, &flag.says, 26.0, size.x - 84.0, None);
    c.write(
        &line,
        vec2(80.0 - indent(26.0), size.y / 2.0),
        0.0,
        INK,
        paper,
    );
    c.pixels
}

/// How large the shortest button is, where the folder is 750 wide.
pub const BUTTON: f32 = 52.0;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Press {
    pub says: &'static str,
    /// How wide it is, in the same units.
    pub wide: u16,
    /// What you do with it puts something away.
    pub plain: bool,
    /// It has been pressed, and there is nothing more to do.
    pub done: bool,
    pub hot: bool,
}

pub fn press(writer: &mut Writer, press: &Press) -> Pixmap {
    let size = vec2(press.wide.into(), BUTTON);
    let (fill, ink) = match press {
        Press { done: true, .. } => (rgb(0xbfd2c8), INK),
        Press { plain: true, .. } => (KRAFT, INK),
        _ => (BOARD, CREAM),
    };
    let mut c = Canvas::new(size);
    if press.hot && !press.done {
        c.round(Vec2::ZERO, size, 10.0, HIGHLIGHT);
    }
    c.round(Vec2::splat(4.0), size - 8.0, 8.0, fill);
    let line = letters(writer, press.says, 24.0, size.x - 12.0, None);
    c.write(&line, size / 2.0, 0.5, ink, fill);
    c.pixels
}

/// A rectangle with round corners, this far out.
fn round(pose: &Pose, from: Vec2, to: Vec2, radius: f32, out: f32) -> Vec<Vec3> {
    const STEPS: i32 = 5;
    let (middle, half) = ((from + to) / 2.0, (to - from) / 2.0);
    let corners = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
    let corners = corners.into_iter().enumerate();
    corners
        .flat_map(|(i, (x, y))| {
            let centre = middle + (half - radius) * vec2(x, y);
            (0..=STEPS).map(move |step| {
                let angle = (i as f32 + step as f32 / STEPS as f32) * FRAC_PI_2;
                centre + Vec2::from_angle(angle) * radius
            })
        })
        .map(|p| pose.point(p, out))
        .collect()
}

/// A slab of that shape, between these two, with its side darker.
fn slab(
    m: &mut Mesh,
    pose: &Pose,
    [from, to]: [Vec2; 2],
    radius: f32,
    out: [f32; 2],
    c: [Colour; 2],
) {
    let back = round(pose, from, to, radius, out[0]);
    let front = round(pose, from, to, radius, out[1]);
    for i in 0..front.len() {
        let next = (i + 1) % front.len();
        let side = [front[i], front[next], back[next], back[i]];
        m.polygon(&side, Vec3::Y, c[1]);
    }
    m.polygon(&back, Vec3::Y, c[1]);
    m.polygon(&front, Vec3::Y, c[0]);
}

/// Everything of it but the page on top. Those that went `over` the clip show there.
pub fn board(m: &mut Mesh, pose: &Pose, over: bool) {
    let corners = [vec2(0.0, TOP), vec2(SIZE.x, SIZE.y - 8.0)];
    slab(m, pose, corners, 24.0, [-26.0, -6.0], [BOARD, EDGE]);
    // The pages below show at the edge.
    let under = pose.area(PAGE_AT + vec2(-2.0, 4.0), PAGE + vec2(7.0, 4.0), -3.0);
    m.polygon(&corners_of(&under), Vec3::Y, UNDER);
    if over {
        let roll = [PAGE_AT, PAGE_AT + vec2(PAGE.x, 30.0)];
        slab(
            m,
            pose,
            roll,
            6.0,
            [0.0, 7.0],
            [rgb(0xe6d8b8), rgb(0xc9b994)],
        );
    }
    let clip = [vec2(190.0, 24.0), vec2(410.0, 90.0)];
    slab(m, pose, clip, 10.0, [-4.0, 16.0], [BRASS, DARK_BRASS]);
    let grip = [vec2(254.0, 0.0), vec2(346.0, 46.0)];
    slab(m, pose, grip, 20.0, [-4.0, 16.0], [BRASS, DARK_BRASS]);
    let shine = round(pose, vec2(204.0, 34.0), vec2(396.0, 42.0), 4.0, 17.0);
    m.polygon(&shine, Vec3::Y, SHINE);
}

/// The back of a page on its way over the clip.
pub fn back(m: &mut Mesh, quad: &Quad) {
    m.polygon(&corners_of(quad), Vec3::Y, rgb(0xf1e8d2));
}

/// Around the page, while a click would do something with it.
pub fn around(m: &mut Mesh, pose: &Pose) {
    const LINE: f32 = 7.0;
    let (a, b) = (PAGE_AT, PAGE_AT + PAGE);
    for (from, size) in [
        (a - LINE, vec2(PAGE.x + 2.0 * LINE, LINE)),
        (vec2(a.x - LINE, b.y), vec2(PAGE.x + 2.0 * LINE, LINE)),
        (vec2(a.x - LINE, a.y), vec2(LINE, PAGE.y)),
        (vec2(b.x, a.y), vec2(LINE, PAGE.y)),
    ] {
        let line = pose.area(from, size, 1.5);
        m.polygon(&corners_of(&line), Vec3::Y, HIGHLIGHT);
    }
}

fn corners_of(quad: &Quad) -> [Vec3; 4] {
    let (x, y) = (quad.across / 2.0, quad.down / 2.0);
    let c = quad.centre;
    [c - x - y, c + x - y, c + x + y, c - x + y]
}

/// The label that says how many pages have no flag.
pub const MORE: [Colour; 2] = [FRAME, CREAM];
