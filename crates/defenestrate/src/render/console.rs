//! The console of a rack: its drawer, its keys, and the screen with a log on it.

use super::{
    mesh::{Colour, Mesh, rgb},
    rolodex::{Canvas, DENSITY},
    text::{EVEN, Text, Writer, margin},
};
use defenestrate_world::{
    console::{Bar, COLUMNS, Drawer, EDGE, INDENT, Level, ROWS, Row, TRAY},
    room::Place,
    units::Light,
};
use glam::{Vec2, Vec3, vec2};
use resvg::tiny_skia::Pixmap;

const GROUND: Colour = rgb(0x0f1512);
const STRIP: Colour = rgb(0x24302a);
const TITLE: Colour = rgb(0xe8efe9);
const DIM: Colour = rgb(0x9fb3a6);
const TIME: Colour = rgb(0x7f9488);
const LIT: Colour = rgb(0x4be36f);
const AMBER: Colour = rgb(0xf4c04e);
const DARK: Colour = rgb(0x1f1a14);
const CHOSEN: Colour = rgb(0x2c3a33);
const FOUND: Colour = rgb(0x4f3d12);
const AT: Colour = rgb(0x7d3210);

/// Its own units: so many across and down.
const SIZE: Vec2 = vec2(1280.0, 720.0);
const HEAD: f32 = 34.0;
const SIDE: f32 = 14.0;

fn ink(level: Level) -> Colour {
    match level {
        Level::Plain => rgb(0xd5ded6),
        Level::Systemd => rgb(0x8fb8c9),
        Level::Warning => AMBER,
        Level::Error => rgb(0xff7b6b),
    }
}

/// What the screen shows. Also its name in the cache.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Screen {
    /// In pixels.
    pub wide: u32,
    pub name: String,
    pub light: Option<Light>,
    /// How the unit is, and in which rack.
    pub state: String,
    pub rows: Vec<Row>,
    /// What it says instead, with no rows.
    pub says: Vec<String>,
    pub bar: Bar,
    /// At either end of the bar.
    pub left: String,
    pub right: String,
    /// From where to where what you see is of it all, in thousandths.
    pub slider: Option<[u16; 2]>,
}

struct Glass<'a> {
    canvas: Canvas,
    writer: &'a mut Writer,
    scale: f32,
    /// The size of its letters, in pixels.
    letters: u16,
}

impl Glass<'_> {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, colour: Colour) {
        let s = self.scale;
        self.canvas.rect(vec2(x, y) * s, vec2(w, h) * s, colour);
    }

    /// How wide a letter is.
    fn cell(&self) -> f32 {
        f32::from(self.letters) * EVEN / DENSITY / self.scale
    }

    /// Centred on `y`, and all of it, or as much as there is room for.
    fn write(&mut self, line: &str, x: f32, y: f32, bold: bool, ink: Colour) {
        if line.trim().is_empty() {
            return;
        }
        let room = (SIZE.x - x) * self.scale * DENSITY + 2.0 * margin(self.letters);
        let bitmap = self.writer.write(&Text {
            even: true,
            thin: !bold,
            ..Text::line(line, self.letters, room as u16)
        });
        let at = vec2(x, y) * self.scale - Vec2::X * margin(self.letters) / DENSITY;
        self.canvas.write(&bitmap, at, 0.0, ink, ink);
    }

    /// The same, ending at `x`.
    fn write_before(&mut self, line: &str, x: f32, y: f32, bold: bool, ink: Colour) {
        let wide = line.chars().count() as f32 * self.cell();
        self.write(line, x - wide, y, bold, ink);
    }
}

pub fn screen(writer: &mut Writer, screen: &Screen) -> Pixmap {
    let scale = screen.wide as f32 / SIZE.x / DENSITY;
    let high = (SIZE.y - 2.0 * HEAD) / ROWS as f32;
    let letters = (SIZE.x - 2.0 * SIDE) / COLUMNS as f32 / EVEN;
    let mut g = Glass {
        canvas: Canvas::new(SIZE * scale),
        writer,
        scale,
        letters: (letters.min(high * 0.86) * scale * DENSITY)
            .floor()
            .max(1.0) as u16,
    };
    g.rect(0.0, 0.0, SIZE.x, SIZE.y, GROUND);
    g.rect(0.0, 0.0, SIZE.x, HEAD, STRIP);
    let mut x = SIDE;
    if let Some(light) = screen.light {
        let colour = super::servers::glow(light);
        g.rect(x, HEAD / 2.0 - 7.0, 14.0, 14.0, colour);
        x += 24.0;
    }
    g.write(&screen.name, x, HEAD / 2.0, true, TITLE);
    g.write_before(&screen.state, SIZE.x - SIDE, HEAD / 2.0, false, DIM);

    let cell = g.cell();
    let indent = SIDE + INDENT as f32 * cell;
    for (i, row) in screen.rows.iter().enumerate() {
        let top = HEAD + high * i as f32;
        let middle = top + high / 2.0;
        match row {
            Row::Head(head) => {
                let (from, wide) = (indent, head.chars().count() as f32 * cell);
                g.rect(SIDE, middle - 0.5, from - SIDE - 8.0, 1.0, CHOSEN);
                let to = from + wide + 8.0;
                g.rect(to, middle - 0.5, SIZE.x - SIDE - to, 1.0, CHOSEN);
                g.write(head, from, middle, true, DIM);
            }
            Row::Text {
                first,
                level,
                text,
                marks,
                chosen,
            } => {
                if *chosen {
                    g.rect(0.0, top, SIZE.x, high, CHOSEN);
                }
                let from = if *first { SIDE } else { indent };
                for (at, wide) in marks {
                    let colour = if *chosen { AT } else { FOUND };
                    let (x, wide) = (from + *at as f32 * cell, *wide as f32 * cell);
                    g.rect(x, top + 1.0, wide, high - 2.0, colour);
                }
                let rest = if *first { INDENT.min(text.len()) } else { 0 };
                // The time has no letters of more than a byte.
                let (time, rest) = text.split_at_checked(rest).unwrap_or(("", text));
                g.write(time, from, middle, false, TIME);
                // Spaces in front of it would go missing.
                let said = rest.trim_start_matches(' ');
                let x = from + (time.len() + rest.len() - said.len()) as f32 * cell;
                g.write(said, x, middle, false, ink(*level));
            }
        }
    }
    for (i, line) in screen.says.iter().enumerate() {
        let y = HEAD + high * (i as f32 + 1.5);
        let ink = if i == 0 { TITLE } else { DIM };
        g.write(line, indent, y, i == 0, ink);
    }

    let (ground, ink) = match screen.bar {
        Bar::Follows => (STRIP, LIT),
        Bar::Paused(_) => (AMBER, DARK),
        Bar::Typing => (rgb(0xf6f1e2), DARK),
    };
    g.rect(0.0, SIZE.y - HEAD, SIZE.x, HEAD, ground);
    let y = SIZE.y - HEAD / 2.0;
    g.write(&screen.left, SIDE, y, true, ink);
    g.write_before(&screen.right, SIZE.x - SIDE, y, true, ink);
    if let Some(slider) = screen.slider {
        let all = SIZE.y - 2.0 * HEAD - 4.0;
        let [from, to] = slider.map(|at| f32::from(at) / 1000.0 * all);
        let (top, long) = (HEAD + 2.0, (to - from).max(24.0));
        g.rect(SIZE.x - 7.0, top, 5.0, all, rgb(0x3a4a41));
        g.rect(SIZE.x - 7.0, top + from.min(all - long), 5.0, long, DIM);
    }
    g.canvas.pixels
}

/// The drawer, somewhere between shut and open.
pub fn drawer(m: &mut Mesh, slot: &Place, open: f32) {
    let drawer = Drawer::of(slot, open);
    if drawer.out < 0.001 {
        return;
    }
    let (normal, right) = (slot.normal(), slot.right());
    m.fill(&slot.raised(0.0008), rgb(0x0d1014));
    let tray = Place {
        centre: (slot.centre + normal * drawer.out / 2.0).with_y(drawer.top - 0.008),
        size: vec2(TRAY, 0.016),
        ..*slot
    };
    m.cuboid(&tray, drawer.out, rgb(0x2b313c));
    let plate = Place {
        size: slot.size - vec2(0.0, 0.004),
        ..drawer.front
    };
    m.slab(&plate, 0.008, rgb(0x353d49));
    let grip = Place {
        centre: plate.raised(0.008).centre,
        size: vec2(0.18, 0.012),
        ..plate
    };
    m.slab(&grip, 0.01, rgb(0x8b95a1));

    // A keyboard, five rows of keys with a long one in the last.
    for (row, key) in (0..5).flat_map(|row| (0..14).map(move |key| (row, key))) {
        let (from, wide) = match (row, key) {
            (4, 4) => (4.0, 6.0),
            (4, 5..10) => continue,
            _ => (key as f32, 1.0),
        };
        let back = drawer.out - 0.15 + row as f32 * 0.021;
        if back < 0.02 {
            continue;
        }
        let across = (from + wide / 2.0 - 7.0) * 0.0245;
        let at = slot.centre + normal * back + right * across;
        let cap = Place {
            centre: at.with_y(drawer.top + 0.003),
            size: vec2(wide * 0.0245 - 0.004, 0.006),
            ..*slot
        };
        m.cuboid(&cap, 0.017, rgb(0x566170));
    }

    // The lid, a little larger than the screen on it.
    let screen = drawer.screen;
    let (up, across) = (-screen.down.normalize(), screen.across.normalize());
    let half = across * (screen.across.length() / 2.0 + EDGE.x);
    let rise = up * (screen.down.length() / 2.0 + EDGE.y);
    let (face, back) = (-drawer.faces * 0.001, -drawer.faces * 0.013);
    let corner = |x: f32, y: f32, out: Vec3| screen.centre + half * x + rise * y + out;
    let around = [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)];
    for (out, way, colour) in [
        (face, drawer.faces, rgb(0x1b2027)),
        (back, -drawer.faces, rgb(0x39424d)),
    ] {
        m.polygon(&around.map(|(x, y)| corner(x, y, out)), way, colour);
    }
    for i in 0..4 {
        let (a, b) = (around[i], around[(i + 1) % 4]);
        let way = (across * (a.0 + b.0) + up * (a.1 + b.1)).normalize_or(up);
        let corners = [
            corner(a.0, a.1, face),
            corner(b.0, b.1, face),
            corner(b.0, b.1, back),
            corner(a.0, a.1, back),
        ];
        m.polygon(&corners, way, rgb(0x59636f));
    }
}
