//! The server room: its floor, racks and cables, the fronts of the servers, and the floor
//! plan. Fronts are measured in millimetres.

use super::{
    Sign,
    cozy::{self, CREAM, HIGHLIGHT, INK, Shapes},
    light::{self, Light},
    mesh::{Colour, Mesh, rgb},
    rolodex::{Canvas, DENSITY, letters},
    text::{Bitmap, Text, Writer},
};
use defenestrate_world::{
    front::{self, Button, Details, HIGH, Layout, Part, WIDE},
    hall::{self, FAILED, Fitting, Hall, Holds, MARKED, Rack, SHEET, Slot, Span, TALL},
    room::{Area, HEIGHT, Place, Room},
    units::{self, Kind, Side, State, Unit, UnitId},
};
use glam::{Vec2, Vec3, vec2, vec3};
use resvg::tiny_skia::Pixmap;
use std::collections::{BTreeMap, HashSet};

const DARK: Colour = rgb(0x12161b);
const HOLE: Colour = rgb(0x0d1014);
const PLATE: Colour = rgb(0x3a424e);
const EDGE: Colour = rgb(0x59636f);
const EAR: Colour = rgb(0x2b313c);
const STEEL: Colour = rgb(0xaeb7c0);
const GREY: Colour = rgb(0x8b95a1);
const TAPE: Colour = rgb(0xf6f1e2);
const LETTERS: Colour = rgb(0x1d2027);
const GLASS: Colour = rgb(0x77837b);
const PAPER: Colour = CREAM;

/// How much of a canvas a millimetre takes: of a front near by, and of one farther away.
const NEAR: f32 = 0.6;
const FAR: f32 = 0.125;

/// What the racks of each side are trimmed with.
fn trim(side: Side) -> Colour {
    match side {
        Side::System => rgb(0x3b6ea5),
        Side::Yours => rgb(0x84538f),
    }
}

pub(super) fn glow(light: units::Light) -> Colour {
    match light {
        units::Light::Flashing | units::Light::Green => rgb(0x4be36f),
        units::Light::Orange => rgb(0xffa02e),
        units::Light::Red => rgb(0xff3b30),
        units::Light::Dark => rgb(0x1d232b),
    }
}

/// How far it is out of its rack.
pub fn sticks_out(state: State, marked: bool) -> f32 {
    match (marked, state) {
        (true, _) => MARKED,
        (_, State::Failed) => FAILED,
        _ => 0.0,
    }
}

// The fronts

/// How closely you look at a front.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Detail {
    Far,
    /// So that you can read it.
    Near,
    /// From right in front of it, where it is this many pixels wide.
    Front(u32),
}

impl Detail {
    /// How much of a canvas a millimetre takes.
    fn scale(self) -> f32 {
        match self {
            Detail::Far => FAR,
            Detail::Near => NEAR,
            Detail::Front(pixels) => pixels as f32 / WIDE / DENSITY,
        }
    }
}

/// The front of a rack, or of a part of it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Bay {
    side: Side,
    span: Span,
    detail: Detail,
    /// Whether any of its lights flash.
    pub flashes: bool,
    pieces: Vec<(Span, Piece)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Piece {
    Fitting(Fitting),
    Title(Kind),
    Template(String),
    Server {
        kind: Kind,
        state: State,
        buttons: [Button; 2],
        /// Nobody reads that from afar.
        says: Option<Says>,
    },
}

/// What you can read on a server, and what you can do with it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Says {
    name: String,
    /// What its display shows of all it has to say.
    lines: Vec<String>,
    /// Whether there is more before that, and after.
    more: [bool; 2],
    /// Its display wants you to look.
    alarmed: bool,
    /// Whether the cover over its buttons is up, if it has one.
    cover: Option<bool>,
    /// What you point at.
    hot: Option<Part>,
    /// Whether it may have a log.
    writes: bool,
}

impl Says {
    /// From the start, with nobody in front of it.
    pub fn of(unit: &Unit, details: Option<&Details>) -> Says {
        Says::from(unit, details, &front::lines(unit, details, None), 0)
    }

    /// Those of these lines that fit, from the one with this number on.
    pub fn from(unit: &Unit, details: Option<&Details>, lines: &[String], first: usize) -> Says {
        let fits = Layout::of(unit.high()).lines;
        let buttons = front::buttons(unit.kind, unit.state, details);
        Says {
            name: unit.label().to_owned(),
            lines: lines.iter().skip(first).take(fits).cloned().collect(),
            more: [first > 0, first + fits < lines.len()],
            alarmed: unit.state == State::Failed,
            cover: front::cover(buttons, details).map(|_| false),
            hot: None,
            writes: front::writes(unit),
        }
    }

    /// While you stand in front of it.
    pub fn with_you(self, hot: Option<Part>, lifted: bool, alarmed: bool) -> Says {
        Says {
            alarmed: self.alarmed || alarmed,
            cover: self.cover.map(|_| lifted),
            hot,
            ..self
        }
    }
}

impl Piece {
    fn of(unit: &Unit, details: Option<&Details>, says: Option<Says>) -> Piece {
        if unit.state == State::Template {
            return Piece::Template(says.map(|says| says.name).unwrap_or_default());
        }
        Piece::Server {
            kind: unit.kind,
            state: unit.state,
            buttons: front::buttons(unit.kind, unit.state, details),
            says,
        }
    }
}

impl Bay {
    pub fn new(
        rack: Rack,
        slots: &[&Slot],
        (units, about): (&BTreeMap<UnitId, Unit>, &BTreeMap<UnitId, Details>),
        detail: Detail,
    ) -> Bay {
        let fittings = rack.fittings().into_iter();
        let mut pieces: Vec<_> = fittings
            .map(|(fitting, span)| (span, Piece::Fitting(fitting)))
            .collect();
        let mut flashes = false;
        for slot in slots {
            let piece = match &slot.holds {
                Holds::Title(kind) => Piece::Title(*kind),
                Holds::Unit(id) => match units.get(id) {
                    Some(unit) => {
                        flashes |= unit.state.light() == Some(units::Light::Flashing);
                        let details = about.get(id);
                        let says = (detail != Detail::Far).then(|| Says::of(unit, details));
                        Piece::of(unit, details, says)
                    }
                    None => continue,
                },
                Holds::Open(_) | Holds::Left(_) => continue,
            };
            pieces.push((slot.span, piece));
        }
        Bay {
            side: rack.side,
            span: Span {
                top: 0,
                high: hall::UNITS,
            },
            detail,
            flashes,
            pieces,
        }
    }

    /// Only this one.
    pub fn alone(
        slot: &Slot,
        unit: &Unit,
        details: Option<&Details>,
        says: Option<Says>,
        detail: Detail,
    ) -> Bay {
        Bay {
            side: slot.rack.side,
            span: slot.span,
            detail,
            flashes: false,
            pieces: vec![(slot.span, Piece::of(unit, details, says))],
        }
    }
}

/// Draws in millimetres, from the top left of one piece.
struct Plate {
    canvas: Canvas,
    scale: f32,
    top: f32,
}

impl Plate {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, colour: Colour) {
        let at = vec2(x, y + self.top) * self.scale;
        self.canvas.rect(at, vec2(w, h) * self.scale, colour);
    }

    /// All of this, and so much around it.
    fn area(&mut self, area: &Area, around: f32, colour: Colour) {
        let (from, size) = (area.from - around, area.size() + 2.0 * around);
        self.rect(from.x, from.y, size.x, size.y, colour);
    }

    fn triangle(&mut self, corners: [Vec2; 3], colour: Colour) {
        let top = vec2(0.0, self.top);
        let corners = corners.map(|corner| (corner + top) * self.scale);
        self.canvas.triangle(corners, colour);
    }

    fn dot(&mut self, at: Vec2, radius: f32, colour: Colour) {
        let at = (at + vec2(-radius, self.top - radius)) * self.scale;
        let size = 2.0 * radius * self.scale;
        self.canvas.round(at, Vec2::splat(size), size / 2.0, colour);
    }

    fn write(
        &mut self,
        writer: &mut Writer,
        line: &str,
        (x, y): (f32, f32),
        (high, width): (f32, f32),
        [ink, under]: [Colour; 2],
    ) {
        let s = self.scale;
        let line = letters(writer, line, high * s, width * s, None);
        // Without the paper it starts with, which is less if it had to be smaller.
        let at = vec2(x, y + self.top) * s - Vec2::X * paper(&line);
        self.canvas.write(&line, at, 0.0, ink, under);
    }

    fn screw(&mut self, x: f32, y: f32) {
        self.dot(vec2(x, y), 2.6, GREY);
        self.rect(x - 1.8, y - 0.4, 3.6, 0.8, DARK);
    }

    /// Small holes in rows, from `x`, `y` on.
    fn holes(&mut self, (x, y): (f32, f32), (w, h): (f32, f32)) {
        for row in 0..(h / 4.6) as i32 {
            let shift = (row % 2) as f32 * 2.6;
            for hole in 0..((w - shift) / 5.2) as i32 {
                let (x, y) = (x + shift + hole as f32 * 5.2, y + row as f32 * 4.6);
                self.rect(x, y, 3.4, 3.2, rgb(0x171b21));
            }
        }
    }
}

pub fn bay(writer: &mut Writer, bay: &Bay) -> Pixmap {
    let scale = bay.detail.scale();
    let near = bay.detail != Detail::Far;
    let size = vec2(WIDE, HIGH * f32::from(bay.span.high));
    let mut plate = Plate {
        canvas: Canvas::new(size * scale),
        scale,
        top: 0.0,
    };
    plate.rect(0.0, 0.0, size.x, size.y, HOLE);
    for (span, piece) in &bay.pieces {
        plate.top = HIGH * f32::from(span.top - bay.span.top);
        let high = HIGH * f32::from(span.high);
        match piece {
            Piece::Fitting(fitting) => self::fitting(&mut plate, writer, *fitting, high, near),
            Piece::Title(kind) => {
                plate.rect(0.0, 0.0, WIDE, high, EAR);
                plate.rect(16.0, 6.0, WIDE - 32.0, high - 12.0, PAPER);
                let (at, size) = ((30.0, high / 2.0 + 1.0), (24.0, WIDE - 60.0));
                plate.write(writer, kind.title(), at, size, [INK, PAPER]);
            }
            Piece::Template(name) => {
                for x in [8.0, WIDE - 13.0] {
                    plate.rect(x, 0.0, 5.0, high, EDGE);
                }
                plate.rect(13.0, high - 7.0, WIDE - 26.0, 4.0, rgb(0x39424d));
                plate.rect(40.0, 9.0, 150.0, 20.0, rgb(0xc9c6b8));
                if near {
                    let inks = [LETTERS, rgb(0xc9c6b8)];
                    plate.write(writer, name, (44.0, 19.5), (15.5, 146.0), inks);
                    let says = "Template: no server in here";
                    plate.write(writer, says, (206.0, 19.5), (14.0, 250.0), [GREY, HOLE]);
                }
            }
            Piece::Server {
                kind,
                state,
                buttons,
                says,
            } => {
                hull(&mut plate, *kind, span.high, trim(bay.side));
                controls(&mut plate, span.high, *state, *buttons, says.as_ref());
                if let Some(says) = says {
                    reading(&mut plate, writer, span.high, *state, says);
                }
                if *state == State::Masked {
                    crossed(&mut plate, high);
                }
                if let Some(Says {
                    cover: Some(lifted),
                    hot,
                    ..
                }) = says
                {
                    cover(&mut plate, span.high, *lifted, *hot == Some(Part::Cover));
                }
            }
        }
    }
    plate.canvas.pixels
}

fn fitting(p: &mut Plate, writer: &mut Writer, fitting: Fitting, high: f32, near: bool) {
    let units = (high / HIGH).round() as i32;
    match fitting {
        Fitting::Patch => {
            p.rect(0.0, 0.0, WIDE, high, rgb(0x232830));
            for row in 0..units {
                let y = row as f32 * HIGH;
                for port in 0..24 {
                    let x = port_at(port);
                    p.rect(x, y + 17.0, 14.0, 15.0, STEEL);
                    p.rect(x + 2.0, y + 19.5, 10.0, 10.0, rgb(0x0c0f12));
                }
                for strip in 0..3 {
                    p.rect(
                        22.0 + strip as f32 * 147.0,
                        y + 5.0,
                        140.0,
                        7.0,
                        rgb(0xdfe4de),
                    );
                }
            }
        }
        Fitting::Guide => {
            p.rect(0.0, 0.0, WIDE, high, rgb(0x1a1f26));
            p.rect(0.0, 4.0, WIDE, high - 8.0, EAR);
            for slit in 0..30 {
                p.rect(
                    18.0 + slit as f32 * 15.0,
                    8.0,
                    8.0,
                    high - 16.0,
                    rgb(0x14181e),
                );
            }
        }
        Fitting::Blank | Fitting::Vents => {
            p.rect(0.0, 0.0, WIDE, high, rgb(0x343b46));
            p.rect(0.0, 0.0, WIDE, 1.6, rgb(0x48515e));
            if fitting == Fitting::Vents {
                for (row, slit) in (0..units * 2).flat_map(|r| (0..44).map(move |s| (r, s))) {
                    let (x, y) = (24.0 + slit as f32 * 10.0, 8.0 + row as f32 * 19.0);
                    p.rect(x, y, 6.0, 12.0, rgb(0x1f252d));
                }
            }
            for (x, y) in [
                (8.0, 9.0),
                (WIDE - 8.0, 9.0),
                (8.0, high - 9.0),
                (WIDE - 8.0, high - 9.0),
            ] {
                p.screw(x, y);
            }
        }
        Fitting::Console => {
            p.rect(0.0, 0.0, WIDE, high, EAR);
            p.rect(0.0, 0.0, WIDE, 1.8, EDGE);
            p.rect(14.0, 5.0, WIDE - 28.0, high - 10.0, rgb(0x353d49));
            p.rect(150.0, 13.0, 180.0, 18.0, DARK);
            p.rect(154.0, 15.0, 172.0, 9.0, GREY);
            if near {
                let inks = [rgb(0xc8f0cf), rgb(0x353d49)];
                p.write(writer, "CONSOLE", (28.0, high / 2.0), (15.0, 116.0), inks);
            }
            p.screw(8.0, 8.0);
            p.screw(WIDE - 8.0, 8.0);
        }
        Fitting::Battery => {
            p.rect(0.0, 0.0, WIDE, high, rgb(0x1b2027));
            p.rect(14.0, 10.0, WIDE - 28.0, high - 20.0, rgb(0x262d36));
            for slit in 0..9 {
                p.rect(30.0, 24.0 + slit as f32 * 14.0, 250.0, 6.0, rgb(0x14181e));
            }
            p.rect(310.0, 30.0, 140.0, 54.0, DARK);
            p.rect(318.0, 38.0, 124.0, 38.0, rgb(0x6f8f7f));
            if near {
                let inks = [rgb(0x1c2a22), rgb(0x6f8f7f)];
                p.write(writer, "ON LINE", (334.0, 57.0), (20.0, 104.0), inks);
            }
        }
    }
}

/// How much paper there is before the letters of a line, for its size.
fn paper(line: &Bitmap) -> f32 {
    line.height as f32 / DENSITY * 0.32
}

/// How far along a patch panel one of its 24 ports is.
fn port_at(port: usize) -> f32 {
    22.0 + port as f32 * 18.0 + (port / 8) as f32 * 3.0
}

/// All of a server but what is different from one to the next of its kind.
fn hull(p: &mut Plate, kind: Kind, units: u8, trim: Colour) {
    let high = HIGH * f32::from(units);
    p.rect(0.0, 0.0, WIDE, high, PLATE);
    p.rect(0.0, 0.0, WIDE, 1.8, EDGE);
    p.rect(0.0, high - 1.8, WIDE, 1.8, rgb(0x1a1f26));
    for x in [0.0, WIDE - 15.0] {
        p.rect(x, 0.0, 15.0, high, EAR);
    }
    for x in [0.0, WIDE - 4.5] {
        p.rect(x, 0.0, 4.5, high, trim);
    }
    for x in [10.0, WIDE - 10.0] {
        p.screw(x, 8.0);
        if units > 1 {
            p.screw(x, high - 8.0);
        }
    }
    hardware(p, kind);
    let all = Layout::of(units);
    p.dot(all.lamp, 7.5, DARK);
    p.dot(all.lamp, 5.5, rgb(0x1d232b));
    p.area(&all.tape, 0.0, TAPE);
}

/// The colour of its display.
fn glass_of(state: State, alarmed: bool) -> Colour {
    match state {
        _ if alarmed => rgb(0xf2b04a),
        State::Failed => rgb(0xf2b04a),
        State::Changing => rgb(0xf0cf7c),
        _ if front::is_on(state) => rgb(0xa9c9a4),
        _ => GLASS,
    }
}

/// Its display and its buttons.
fn controls(
    p: &mut Plate,
    units: u8,
    state: State,
    [power, again]: [Button; 2],
    says: Option<&Says>,
) {
    let all = Layout::of(units);
    let on = front::is_on(state);
    p.area(&all.glass, 2.5, DARK);
    let glass = glass_of(state, says.is_some_and(|says| says.alarmed));
    p.area(&all.glass, 0.0, glass);
    let hot = says.and_then(|says| says.hot);
    if says.is_some_and(|says| says.writes) {
        let lit = hot == Some(Part::Log);
        let (log, sign) = (&all.log, if lit { HIGHLIGHT } else { rgb(0xc8f0cf) });
        p.area(log, 1.2, if lit { HIGHLIGHT } else { EDGE });
        p.area(log, 0.0, DARK);
        // A prompt, as on a terminal.
        let at = log.middle();
        for way in [-1.0, 1.0] {
            let (tip, back) = (at + vec2(-0.5, 0.0), at + vec2(-4.5, 3.4 * way));
            p.triangle([tip, back, back + vec2(1.8, 0.0)], sign);
            p.triangle([tip, back + vec2(1.8, 0.0), tip + vec2(1.4, 0.0)], sign);
        }
        p.rect(at.x + 0.9, at.y + 2.6, 4.2, 1.4, sign);
    }
    let more = says.map_or([false; 2], |says| says.more);
    for (part, at, way, more) in [
        (Part::Earlier, all.earlier, -1.0, more[0]),
        (Part::Later, all.later, 1.0, more[1]),
    ] {
        p.rect(at.x - 5.0, at.y - 5.0, 10.0, 10.0, EAR);
        let colour = match more {
            true if hot == Some(part) => HIGHLIGHT,
            true => rgb(0xdfe4de),
            false => EDGE,
        };
        let tip = at + vec2(0.0, 3.0 * way);
        let foot = at - vec2(0.0, 2.0 * way);
        p.triangle([tip, foot - vec2(3.0, 0.0), foot + vec2(3.0, 0.0)], colour);
    }
    for (part, button, spot) in [
        (Part::Power, power, all.power),
        (Part::Again, again, all.again),
    ] {
        let front::Round { at, radius: r } = spot;
        let colour = match (button, part) {
            (Button::Plate, _) => {
                let size = 2.0 * r + 2.0;
                p.rect(at.x - r - 1.0, at.y - r - 1.0, size, size, EDGE);
                p.screw(at.x, at.y);
                continue;
            }
            (Button::Dull, _) => rgb(0x4a525d),
            _ if hot == Some(part) => HIGHLIGHT,
            (_, Part::Power) if on => rgb(0xc4523a),
            (_, Part::Power) => rgb(0x3f8a55),
            _ => rgb(0x5b7fa6),
        };
        p.dot(at, r + 2.0, DARK);
        p.dot(at, r, colour);
        p.dot(at, r * 0.6, PAPER);
        p.dot(at, r * 0.42, colour);
        if part == Part::Power {
            p.rect(at.x - r * 0.25, at.y - r * 0.7, r * 0.5, r * 0.5, colour);
            p.rect(at.x - r * 0.09, at.y - r * 0.68, r * 0.18, r * 0.65, PAPER);
        } else {
            p.rect(at.x + r * 0.05, at.y - r * 0.7, r * 0.65, r * 0.6, colour);
            let head = [vec2(0.0, -0.85), vec2(0.0, -0.17), vec2(0.52, -0.51)];
            p.triangle(head.map(|corner| at + corner * r), PAPER);
        }
    }
}

/// What is written on it.
fn reading(p: &mut Plate, writer: &mut Writer, units: u8, state: State, says: &Says) {
    let all = Layout::of(units);
    let tape = &all.tape;
    let size = if units > 1 { 20.0 } else { 17.0 };
    p.write(
        writer,
        &says.name,
        (tape.from.x + 4.0, tape.middle().y + 0.5),
        (size, tape.size().x - 2.0),
        [LETTERS, TAPE],
    );
    let glass = &all.glass;
    let line = glass.size().y / all.lines as f32;
    let paper = glass_of(state, says.alarmed);
    // Off, it is hard to read, as it should be.
    let ink = if state == State::Off && !says.alarmed {
        rgb(0x0b110d)
    } else {
        rgb(0x16211a)
    };
    for (i, text) in says.lines.iter().enumerate() {
        let at = (glass.from.x + 3.0, glass.from.y + line * (i as f32 + 0.52));
        let size = (line * 0.64, glass.size().x - 5.0);
        p.write(writer, text, at, size, [ink, paper]);
    }
}

/// The flap over the buttons of something that much hangs on.
fn cover(p: &mut Plate, units: u8, lifted: bool, hot: bool) {
    const YELLOW: Colour = rgb(0xf4c04e);
    const STRIPE: Colour = rgb(0x3a3129);
    let area = Layout::of(units).cover;
    let (from, size) = (area.from, area.size());
    if lifted {
        // Seen from its edge.
        p.rect(from.x, 0.5, size.x, 3.5, YELLOW);
        p.rect(from.x, 4.0, size.x, 1.2, STRIPE);
        return;
    }
    p.area(&area, if hot { 1.6 } else { 0.0 }, HIGHLIGHT);
    p.area(&area, 0.0, YELLOW);
    // Slanted stripes, cut off at its edges.
    let (steps, wide) = (26, size.x / 26.0);
    for column in 0..steps {
        let x = from.x + column as f32 * wide;
        let mut y = from.y - column as f32 * wide;
        while y < area.to.y {
            let (top, foot) = (y.max(from.y), (y + 6.0).min(area.to.y));
            if foot > top {
                p.rect(x, top, wide + 0.2, foot - top, STRIPE);
            }
            y += 12.0;
        }
    }
    p.rect(from.x, from.y, size.x, 2.0, rgb(0xfbe3a8));
    let grip = vec2(area.middle().x - 6.0, area.to.y - 8.0);
    p.rect(grip.x, grip.y, 12.0, 4.0, PAPER);
}

/// What the front of each kind has instead of a description.
fn hardware(p: &mut Plate, kind: Kind) {
    let inner = rgb(0x222831);
    match kind {
        Kind::Service => {
            for disk in 0..8 {
                let x = 40.0 + disk as f32 * 33.0;
                p.rect(x, 35.0, 31.0, 47.0, rgb(0x1a1f26));
                p.rect(x + 1.5, 36.5, 28.0, 44.0, rgb(0x4b5563));
                p.rect(x + 4.0, 40.0, 23.0, 8.0, rgb(0x2a313b));
                p.holes((x + 4.0, 52.0), (23.0, 20.0));
                p.rect(x + 4.0, 75.0, 14.0, 3.0, rgb(0x9aa4ae));
            }
        }
        Kind::Mount => {
            for (i, j) in (0..4).flat_map(|i| (0..2).map(move |j| (i, j))) {
                let (x, y) = (40.0 + i as f32 * 66.0, 34.0 + j as f32 * 25.0);
                p.rect(x, y, 64.0, 23.0, rgb(0x1a1f26));
                p.rect(x + 1.5, y + 1.5, 61.0, 20.0, rgb(0x56616e));
                p.rect(x + 5.0, y + 6.0, 40.0, 10.0, rgb(0x39424d));
                p.rect(x + 50.0, y + 4.0, 8.0, 15.0, STEEL);
            }
        }
        Kind::Timer => {
            // Ten past ten, in seven strokes each.
            p.rect(192.0, 7.0, 62.0, 30.0, rgb(0x0c0f12));
            let amber = rgb(0xffb84a);
            for x in [200.0, 228.0] {
                p.rect(x, 13.0, 3.0, 18.0, amber);
            }
            for (x, w, h) in [(207.0, 11.0, 3.0), (235.0, 11.0, 3.0)] {
                p.rect(x, 13.0, w, h, amber);
                p.rect(x, 28.0, w, h, amber);
                p.rect(x, 13.0, 3.0, 18.0, amber);
                p.rect(x + w - 3.0, 13.0, 3.0, 18.0, amber);
            }
            p.dot(vec2(222.5, 18.0), 1.4, amber);
            p.dot(vec2(222.5, 26.0), 1.4, amber);
            p.dot(vec2(282.0, 22.0), 13.0, STEEL);
            p.dot(vec2(282.0, 22.0), 11.0, rgb(0x2a313b));
            p.rect(281.0, 14.0, 2.0, 9.0, STEEL);
            p.rect(281.0, 21.0, 7.0, 2.0, STEEL);
        }
        Kind::Socket => {
            for (i, j) in (0..9).flat_map(|i| (0..2).map(move |j| (i, j))) {
                let (x, y) = (190.0 + i as f32 * 13.0, 7.0 + j as f32 * 16.0);
                let (hole, notch) = if j == 1 { (1.5, 9.0) } else { (3.5, 1.5) };
                p.rect(x, y, 11.5, 13.5, STEEL);
                p.rect(x + 1.8, y + hole, 8.0, 8.5, DARK);
                p.rect(x + 3.8, y + notch, 4.0, 3.0, DARK);
            }
        }
        Kind::Path => {
            p.rect(190.0, 8.0, 112.0, 28.0, inner);
            p.dot(vec2(212.0, 22.0), 12.0, STEEL);
            p.dot(vec2(212.0, 22.0), 8.5, rgb(0x16324f));
            p.dot(vec2(209.0, 19.0), 2.6, rgb(0x7fb6e6));
            for i in 0..12 {
                let y = 22.0 + (i as f32 * 1.7).sin() * 8.0;
                p.rect(234.0 + i as f32 * 5.4, y - 1.0, 4.4, 2.0, rgb(0x7fb6e6));
            }
        }
        Kind::Target => {
            for i in 0..8 {
                let x = 190.0 + i as f32 * 14.3;
                let y = if i % 5 == 3 { 22.0 } else { 11.0 };
                p.rect(x, 8.0, 12.0, 28.0, DARK);
                p.rect(x + 2.5, y, 7.0, 11.0, rgb(0xdfe4de));
            }
        }
        Kind::Automount => {
            p.rect(190.0, 8.0, 112.0, 28.0, inner);
            p.rect(196.0, 14.0, 80.0, 7.0, rgb(0x0c0f12));
            p.rect(284.0, 12.0, 12.0, 10.0, STEEL);
            for i in 0..14 {
                let y = if i % 2 == 0 { 30.0 } else { 25.0 };
                p.rect(197.0 + i as f32 * 6.0, y, 6.5, 2.0, rgb(0xf4c04e));
            }
        }
        Kind::Swap => {
            for i in 0..4 {
                let x = 190.0 + i as f32 * 28.5;
                p.rect(x, 8.0, 26.0, 28.0, rgb(0x2f6b4a));
                for chip in 0..3 {
                    p.rect(x + 3.0 + chip as f32 * 7.5, 12.0, 6.0, 13.0, DARK);
                }
                p.rect(x + 2.0, 31.0, 22.0, 4.0, rgb(0xd9b45a));
            }
        }
        Kind::Scope => {
            p.rect(186.0, 4.0, 120.0, 36.0, rgb(0x14181e));
            p.rect(196.0, 10.0, 78.0, 26.0, GREY);
            p.rect(200.0, 14.0, 50.0, 4.0, rgb(0x5c6675));
            p.holes((200.0, 21.0), (68.0, 12.0));
        }
        Kind::Slice => {
            for i in 0..5 {
                let x = 190.0 + i as f32 * 23.0;
                p.rect(x, 8.0, 20.0, 28.0, rgb(0xdfe4de));
                p.rect(x + 5.0, 15.0, 2.6, 8.0, EAR);
                p.rect(x + 12.0, 15.0, 2.6, 8.0, EAR);
                p.dot(vec2(x + 10.0, 29.0), 2.4, EAR);
            }
        }
        Kind::Device => {
            for i in 0..4 {
                let x = 190.0 + i as f32 * 18.0;
                for (y, inside) in [(9.0, rgb(0x2f5f9a)), (25.0, DARK)] {
                    p.rect(x, y, 14.0, 8.0, STEEL);
                    p.rect(x + 2.0, y + 2.0, 10.0, 4.0, inside);
                }
            }
            p.rect(266.0, 10.0, 36.0, 12.0, rgb(0x2f5f9a));
            p.rect(270.0, 13.0, 28.0, 6.0, DARK);
            p.rect(266.0, 26.0, 24.0, 8.0, DARK);
        }
    }
}

/// Barrier tape, for what nobody can start.
fn crossed(p: &mut Plate, high: f32) {
    for way in [-1.0, 1.0] {
        for i in -22..22 {
            let colour = if i % 2 == 0 { PAPER } else { rgb(0xc4523a) };
            let along = i as f32 * 13.0;
            let y = high / 2.0 + way * along * 0.07;
            p.rect(WIDE / 2.0 + along, y - 5.0, 13.5, 10.0, colour);
        }
    }
}

// In the room

/// A light that is on. From farther away it looks larger, or you would hardly see it.
pub fn light(m: &mut Mesh, front: &Place, unit: &Unit, away: f32) {
    let Some(light) = unit.state.light() else {
        return;
    };
    let front = front.raised(0.002);
    let size = vec2(WIDE, HIGH * f32::from(unit.high()));
    let (at, half) = (
        Layout::of(unit.high()).lamp,
        5.5 + (away - 2.0).clamp(0.0, 4.0) * 1.2,
    );
    let corners: Vec<Vec2> = match light {
        // That one is square, for those who do not see red.
        units::Light::Red => [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, y)| vec2(x, y))
            .to_vec(),
        _ => (0..8)
            .map(|i| Vec2::from_angle((i as f32 + 0.5) * std::f32::consts::FRAC_PI_4))
            .collect(),
    };
    // A unit that was put where a larger one had been is at its top.
    let size = vec2(size.x, front.size.y * 1000.0);
    let corners: Vec<Vec2> = corners.iter().map(|c| (at + *c * half) / size).collect();
    m.on(&front, &corners, glow(light));
}

/// The body of a server that sticks out, without its front.
pub fn pulled_out(m: &mut Mesh, place: &Place, out: f32, marked: bool) {
    m.slab(place, out - 0.001, rgb(0x343b47));
    if marked {
        m.frame(&place.raised(out - 0.012), 0.009, 0.014, HIGHLIGHT);
    }
}

/// Around something on the plan.
pub fn ringed(m: &mut Mesh, place: &Place) {
    m.frame(place, 0.0016, 0.0012, HIGHLIGHT);
}

/// What is written over a rack.
pub fn title(front: &Place, side: Side, title: &str) -> Sign {
    let text = Text::line(title, 26, 560);
    let over = Place {
        centre: front.centre.with_y(2.0175) + front.normal() * 0.032,
        ..*front
    };
    Sign {
        paper: trim(side),
        ink: CREAM,
        ..Sign::hung(text, &over, 1000.0)
    }
}

pub fn end_of_row(end: &Place, side: Side, row: usize) -> Sign {
    let whose = match side {
        Side::System => "SYSTEM",
        Side::Yours => "YOURS",
    };
    let text = Text {
        lines: vec![(hall::letter(row), 170), (whose.into(), 44)],
        max_width: 280,
        ..Text::default()
    };
    Sign {
        paper: trim(side),
        ink: CREAM,
        ..Sign::hung(text, &end.raised(0.02), 500.0)
    }
}

/// From the door to a rack, and down from the ceiling in front of it.
pub fn arrows(m: &mut Mesh, hall: &Hall, rack: Rack) {
    let way = hall.way_to(rack);
    for pair in way.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let (long, along) = (from.distance(to), (to - from).normalize_or_zero());
        let side = along.perp();
        let mut done = 0.35;
        while done < long - 0.1 {
            let tip = from + along * done;
            for wing in [-1.0, 1.0] {
                let points = [
                    tip,
                    tip + (side * wing - along) * 0.16,
                    tip + (side * wing - along) * 0.16 - along * 0.09,
                    tip - along * 0.09,
                ];
                m.polygon(&points.map(|p| vec3(p.x, 0.012, p.y)), Vec3::Y, HIGHLIGHT);
            }
            done += 0.55;
        }
    }
    let front = hall.front(rack);
    let hangs = front.raised(0.3);
    let at = |x: f32, y: f32| hangs.centre.with_y(y) + hangs.right() * x;
    m.bar(at(0.0, HEIGHT), at(0.0, 2.62), 0.012, GREY);
    for (out, colour) in [(0.0, HIGHLIGHT), (-0.012, HIGHLIGHT.lit(0.8))] {
        let push = hangs.normal() * out;
        let stem = [
            at(-0.05, 2.62),
            at(0.05, 2.62),
            at(0.05, 2.4),
            at(-0.05, 2.4),
        ];
        let head = [at(-0.13, 2.4), at(0.13, 2.4), at(0.0, 2.24)];
        m.polygon(&stem.map(|p| p + push), hangs.normal(), colour);
        m.polygon(&head.map(|p| p + push), hangs.normal(), colour);
    }
}

/// Everything in the server room that stays put.
pub fn room(room: &Room, hall: &Hall, light: Light) -> Shapes {
    let mut shapes = Shapes::default();
    let (m, shines) = (&mut shapes.inside, &mut shapes.shining);
    let floor = hall.floor();
    // Raised tiles, each two feet square.
    let size = floor.size();
    let (wide, long) = ((size.x / 0.6).round(), (size.y / 0.6).ceil());
    let tile = size.x / wide;
    for (x, z) in (0..wide as i32).flat_map(|x| (0..long as i32).map(move |z| (x, z))) {
        let from = vec2(
            floor.from.x + x as f32 * tile,
            floor.to.y - (z + 1) as f32 * 0.6,
        );
        let to = from + vec2(tile, 0.6);
        let from = from.max(floor.from);
        let colour = [0xb2bbb9, 0xbcc4c2][((x + z) % 2) as usize];
        m.flat(from, to, 0.0, true, rgb(colour));
    }
    m.flat(floor.from, floor.to, HEIGHT, false, rgb(0xe9ebe4));
    let [front, left, right, back] = room.walls();
    for (wall, colour) in [
        (&front, 0xd3dad4),
        (&left, 0xc2cbc6),
        (&right, 0xdbe0da),
        (&back, 0xcbd2cc),
    ] {
        m.fill(wall, rgb(colour));
        let foot = Place {
            centre: wall.centre.with_y(0.07),
            size: vec2(wall.size.x, 0.14),
            ..*wall
        };
        m.slab(&foot, 0.03, rgb(0x66737f));
    }
    for door in &room.doors {
        steel_door(m, &door.place);
    }
    cozy::outside(m, &mut shapes.view, &room.outside, light);
    cozy::clock(m, &room.clock());

    for rack in hall.racks() {
        self::rack(m, hall, rack);
    }
    for (side, row) in Side::ALL
        .into_iter()
        .flat_map(|side| (0..hall.rows()).map(move |row| (side, row)))
    {
        if let Some(end) = hall.end_of_row(side, row) {
            m.slab(&end, 0.016, trim(side).lit(0.72));
        }
        if let Some(block) = hall.block(side, row) {
            tray(m, &block.floor);
        }
    }
    if let Some(cooler) = hall.cooler() {
        self::cooler(m, &cooler.floor, cooler.height);
    }
    let pillar = hall.pillar();
    let Area { from, to } = pillar.floor;
    let (low, high) = (vec3(from.x, 0.0, from.y), vec3(to.x, pillar.height, to.y));
    m.block(low, high, rgb(0xaab3bd));
    let placard = hall.placard();
    m.frame(&placard.raised(-0.016), 0.014, 0.02, rgb(0x8a5636));
    m.slab(&placard.raised(-0.018), 0.014, rgb(0x8a5636));

    // Cool tubes, which warm up with the other lamps.
    for (at, size) in hall.tubes() {
        let corner = |half: Vec2, y: f32| vec3(at.x + half.x, y, at.y + half.y);
        let (case, tube) = (size / 2.0, size / 2.0 - 0.045);
        m.block(
            corner(-case, HEIGHT - 0.1),
            corner(case, HEIGHT),
            rgb(0xaab3bd),
        );
        let shade =
            rgb(0xfffef4).towards(rgb(0xffe9ae), if light.warm { light.night } else { 0.0 });
        shines.block(
            corner(-tube, HEIGHT - 0.13),
            corner(tube, HEIGHT - 0.1),
            shade,
        );
    }
    light::lamps(m, shines, room, light);
    shapes
}

/// As at home on one side and in the server room on the other.
pub fn steel_door(m: &mut Mesh, place: &Place) {
    cozy::door(m, place, rgb(0x8b95a1));
    let leaf = place.raised(0.04);
    m.rect(&leaf, vec2(0.16, 0.14), vec2(0.5, 0.4), rgb(0x2b313c));
    for (i, colour) in [0x4be36f, 0xffa02e, 0x4be36f].into_iter().enumerate() {
        let y = 0.2 + i as f32 * 0.06;
        m.rect(
            &leaf.raised(0.002),
            vec2(0.21, y),
            vec2(0.24, y + 0.012),
            rgb(colour),
        );
        m.rect(
            &leaf.raised(0.002),
            vec2(0.28, y),
            vec2(0.45, y + 0.012),
            rgb(0x59636f),
        );
    }
    m.rect(&leaf, vec2(0.0, 0.88), vec2(1.0, 0.98), rgb(0xaab3bd));
}

/// Its case and its cables. What is in it is a picture on its front.
fn rack(m: &mut Mesh, hall: &Hall, rack: Rack) {
    let front = hall.front(rack);
    let depth = hall::RACK.y;
    let case = Place {
        centre: front.centre.with_y((0.03 + TALL) / 2.0) - front.normal() * (depth / 2.0 + 0.002),
        size: vec2(hall::RACK.x - 0.006, TALL - 0.03),
        ..front
    };
    m.cuboid(&case, depth, rgb(0x262c35));
    let trim = trim(rack.side);
    for side in [-1.0, 1.0] {
        let post = Place {
            centre: case.centre
                + front.normal() * depth / 2.0
                + front.right() * side * (hall::RACK.x / 2.0 - 0.012),
            size: vec2(0.024, TALL - 0.03),
            ..front
        };
        m.slab(&post, 0.03, trim);
    }
    let head = Place {
        centre: front.centre.with_y(2.0175),
        size: vec2(hall::RACK.x, 0.085),
        ..front
    };
    m.slab(&head, 0.03, trim);
    for (fitting, span) in rack.fittings() {
        if fitting == Fitting::Patch {
            for row in 0..span.high {
                cables(m, &front, rack, span.top + row, span.end());
            }
        }
    }
}

/// A number that is always the same for the same thing, and looks like none in particular.
fn odd(seed: [usize; 4]) -> usize {
    let mut all = 0x9e37_79b9u32;
    for part in seed {
        all = (all ^ part as u32).wrapping_mul(0x0100_0193);
        all ^= all >> 15;
    }
    (all.wrapping_mul(0x85eb_ca6b) >> 4) as usize
}

/// Out of the ports of a panel, through the guide below it to the nearer side, and down beside
/// the servers, as in a rack that somebody cares for. They do nothing.
fn cables(m: &mut Mesh, front: &Place, rack: Rack, unit: u8, guide: u8) {
    const COLOURS: [u32; 7] = [
        0x3b6ea5, 0xe0b23c, 0xc9ced2, 0x5d6b7a, 0xd98a5c, 0x3b6ea5, 0x8fb8c9,
    ];
    let top = front.point(Vec2::ZERO);
    let at = |p: Vec3| top + (front.right() * p.x - Vec3::Y * p.y + front.normal() * p.z) / 1000.0;
    for port in 0..24 {
        let n = odd([rack.side as usize, rack.number, unit.into(), port]);
        if n % 10 > 6 {
            continue;
        }
        let colour = rgb(COLOURS[(n >> 3) % COLOURS.len()]);
        let way = route(port, unit, guide, n >> 4);
        m.slab(
            &Place {
                centre: at(way[0].with_z(0.0)),
                size: vec2(0.008, 0.008),
                ..*front
            },
            0.014,
            colour,
        );
        for ends in way.windows(2) {
            m.bar(at(ends[0]), at(ends[1]), 0.0065, colour);
        }
    }
}

/// The way of the cable in this port, in millimetres from the top left of the rack's front, and
/// out of it. `n` is any number, so that no two lie alike.
fn route(port: usize, unit: u8, guide: u8, n: usize) -> [Vec3; 8] {
    let some = |shift: u32, most: usize| ((n >> shift) % most) as f32;
    let (x, y) = (port_at(port) + 7.0, f32::from(unit) * HIGH + 25.0);
    // Those from farther in lie lower in the guide and closer to the servers.
    let left = port < 12;
    let inwards = if left { port } else { 23 - port } as f32 / 11.0;
    let level = (f32::from(guide) + 0.25 + 0.5 * inwards) * HIGH;
    let out = 16.0 + some(0, 18);
    let beside = 40.0 - 28.0 * inwards - some(5, 4);
    let (end, back) = if left {
        (-beside, 1.0)
    } else {
        (WIDE + beside, -1.0)
    };
    let foot = HIGH * f32::from(hall::UNITS) - 20.0;
    [
        vec3(x, y, 4.0),
        vec3(x, y + 5.0, out + 6.0),
        vec3(x, level - 12.0, out + 6.0),
        vec3(x - back * 12.0, level, out),
        vec3(end + back * 16.0, level, out),
        vec3(end + back * 5.0, level + 5.0, out),
        vec3(end, level + 18.0, out),
        vec3(end, foot, out),
    ]
}

/// Over a row, for the cables that come from elsewhere.
fn tray(m: &mut Mesh, row: &Area) {
    let z = row.middle().y;
    let (a, b) = (row.from.x, row.to.x);
    m.block(
        vec3(a, 2.38, z - 0.15),
        vec3(b, 2.43, z + 0.15),
        rgb(0x8b95a1),
    );
    for side in [-0.15, 0.14] {
        m.block(
            vec3(a, 2.43, z + side),
            vec3(b, 2.5, z + side + 0.01),
            rgb(0xaab3bd),
        );
    }
}

fn cooler(m: &mut Mesh, floor: &Area, height: f32) {
    let middle = floor.middle().x;
    for (from, to) in [(floor.from.x, middle - 0.04), (middle + 0.04, floor.to.x)] {
        m.block(
            vec3(from, 0.0, floor.from.y),
            vec3(to, height, floor.to.y),
            rgb(0xdfe4de),
        );
        for (z, out) in [(floor.from.y, -1.0), (floor.to.y, 1.0)] {
            let angle = if out > 0.0 { 0.0 } else { std::f32::consts::PI };
            let slit = |y: f32, high: f32| Place {
                centre: vec3((from + to) / 2.0, y, z + out * 0.004),
                angle,
                size: vec2(to - from - 0.16, high),
            };
            for i in 0..9 {
                m.fill(&slit(0.2 + i as f32 * 0.07, 0.03), rgb(0x8b95a1));
                m.fill(&slit(1.75 + i as f32 * 0.03, 0.014), rgb(0x8b95a1));
            }
        }
    }
}

// The plan

/// What the plan shows besides the racks.
pub struct Shown {
    pub grown: bool,
    pub typed: String,
    pub found: HashSet<UnitId>,
    pub marked: Option<(Rack, Span)>,
    /// At the end of the heading.
    pub note: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Plan {
    hall: Hall,
    /// Large enough to be read.
    grown: bool,
    typed: String,
    found: usize,
    note: Option<&'static str>,
    marked: Option<(Rack, Span)>,
    cells: Vec<(Rack, Span, Cell)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Cell {
    Title,
    /// What its light is, and whether you are not looking for it.
    Unit(Option<State>, bool),
}

impl Plan {
    pub fn new(hall: Hall, slots: &[Slot], units: &BTreeMap<UnitId, Unit>, shown: Shown) -> Plan {
        let cell = |slot: &Slot| {
            let cell = match &slot.holds {
                Holds::Title(_) => Cell::Title,
                Holds::Unit(id) => {
                    // The small one is not painted again for every change.
                    let state = units.get(id).map(|unit| unit.state);
                    let aside = !shown.typed.is_empty() && !shown.found.contains(id);
                    Cell::Unit(state.filter(|_| shown.grown), aside)
                }
                Holds::Open(_) | Holds::Left(_) => return None,
            };
            Some((slot.rack, slot.span, cell))
        };
        let cells = slots.iter().filter_map(cell).collect();
        Plan {
            hall,
            grown: shown.grown,
            found: shown.found.len(),
            typed: shown.typed,
            note: shown.note,
            marked: shown.marked,
            cells,
        }
    }
}

/// On the plan what runs and what is merely there are told apart.
fn tint(state: State) -> Colour {
    match state {
        State::There => rgb(0x3a9a55),
        State::Off => rgb(0x77818d),
        State::Template | State::Masked => rgb(0x4a525d),
        other => glow(other.light().unwrap_or(units::Light::Dark)),
    }
}

pub fn plan(writer: &mut Writer, plan: &Plan) -> Pixmap {
    let mut c = Canvas::new(SHEET);
    c.rect(Vec2::ZERO, SHEET, PAPER);
    let mut write = |c: &mut Canvas, line: &str, at: Vec2, (high, before): (f32, f32), ink| {
        let line = letters(writer, line, high, 560.0, None);
        c.write(&line, at, before, ink, PAPER);
    };
    write(&mut c, "SERVER ROOM", vec2(10.0, 32.0), (34.0, 0.0), INK);
    let middle = plan.hall.letter_on_sheet(0).x;
    for (side, name) in [(Side::System, "SYSTEM"), (Side::Yours, "YOURS")] {
        let racks = plan.hall.in_row(side, 0);
        let Some((first, last)) = racks.first().zip(racks.last()) else {
            continue;
        };
        let x = (plan.hall.on_sheet(*first).middle() + plan.hall.on_sheet(*last).middle()).x / 2.0;
        // Clear of the heading and of what is at the end of the line.
        let x = x.clamp(390.0, SHEET.x - 330.0);
        write(&mut c, name, vec2(x, 34.0), (26.0, 0.5), trim(side));
    }
    if let Some(note) = plan.note {
        let at = vec2(SHEET.x - 12.0, 32.0);
        write(&mut c, note, at, (21.0, 1.0), rgb(0xc4523a));
    }
    for rack in plan.hall.racks() {
        let at = plan.hall.on_sheet(rack);
        c.rect(at.from, at.size(), EAR);
        c.rect(
            at.from - vec2(0.0, 4.0),
            vec2(at.size().x, 4.0),
            trim(rack.side),
        );
    }
    let of = |rack: Rack, span: Span| {
        let at = plan.hall.on_sheet(rack);
        let unit = at.size().y / f32::from(hall::UNITS);
        let from = at.from + vec2(0.0, unit * f32::from(span.top));
        (from, vec2(at.size().x, unit * f32::from(span.high)))
    };
    for (rack, span, cell) in &plan.cells {
        let (from, size) = of(*rack, *span);
        let colour = match cell {
            Cell::Title => PAPER,
            Cell::Unit(None, _) => rgb(0x8b95a1),
            Cell::Unit(Some(state), false) => tint(*state),
            Cell::Unit(Some(state), true) => tint(*state).towards(EAR, 0.82),
        };
        c.rect(from + vec2(3.0, 0.0), size - vec2(6.0, 0.7), colour);
    }
    if let Some((rack, span)) = plan.marked {
        let (from, size) = of(rack, span);
        c.rect(from - 4.0, size + 8.0, HIGHLIGHT);
        c.rect(from, size, rgb(0xfff2c8));
    }
    for row in 0..plan.hall.rows() {
        let at = plan.hall.letter_on_sheet(row);
        write(&mut c, &hall::letter(row), at, (36.0, 0.5), INK);
    }
    let foot = SHEET.y - 20.0;
    c.round(
        vec2(middle - 100.0, foot - 7.0),
        Vec2::splat(14.0),
        7.0,
        HIGHLIGHT,
    );
    write(
        &mut c,
        "You are here",
        vec2(middle + 8.0, foot),
        (22.0, 0.5),
        INK,
    );
    if !plan.grown {
        return c.pixels;
    }
    let mut x = 10.0;
    for (state, name) in [
        (State::Running, "Running"),
        (State::There, "There"),
        (State::Changing, "Changing"),
        (State::Failed, "Failed"),
        (State::Off, "Off"),
    ] {
        c.rect(vec2(x, foot - 8.0), vec2(26.0, 16.0), EAR);
        c.rect(vec2(x + 2.0, foot - 6.0), vec2(22.0, 12.0), tint(state));
        write(&mut c, name, vec2(x + 24.0, foot), (19.0, 0.0), INK);
        x += 48.0 + name.len() as f32 * 9.5;
    }
    let says = match (&*plan.typed, plan.found) {
        ("", _) => "Type to search".into(),
        (typed, found) => format!("{typed}_   {found} found"),
    };
    write(&mut c, &says, vec2(SHEET.x - 12.0, foot), (24.0, 1.0), INK);
    c.pixels
}

/// What is in a rack, as a list.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Listing {
    name: String,
    side: Side,
    rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Row {
    Title(Kind),
    Unit(UnitId, String, State),
}

const LISTING: f32 = 300.0;
const LISTING_HEAD: f32 = 36.0;
const ROW: f32 = 19.5;

impl Listing {
    pub fn new(rack: Rack, slots: &[&Slot], units: &BTreeMap<UnitId, Unit>) -> Listing {
        let rows = slots.iter().filter_map(|slot| match &slot.holds {
            Holds::Title(kind) => Some(Row::Title(*kind)),
            Holds::Unit(id) => {
                let unit = units.get(id)?;
                Some(Row::Unit(id.clone(), unit.label().to_owned(), unit.state))
            }
            Holds::Open(_) | Holds::Left(_) => None,
        });
        Listing {
            name: rack.name(),
            side: rack.side,
            rows: rows.collect(),
        }
    }

    fn size(&self) -> Vec2 {
        vec2(LISTING, LISTING_HEAD + ROW * self.rows.len() as f32 + 6.0)
    }

    /// Where it is on the plan: right beside the rack, so that the mouse can get there.
    pub fn area(&self, rack: &Area) -> Area {
        let size = self.size();
        let x = if rack.to.x + size.x < SHEET.x - 4.0 {
            rack.to.x - 1.0
        } else {
            rack.from.x - size.x + 1.0
        };
        let y = rack.middle().y - size.y / 2.0;
        let from = vec2(x, y.min(SHEET.y - 4.0 - size.y).max(4.0));
        Area {
            from,
            to: from + size,
        }
    }

    /// The unit this far down.
    pub fn pick(&self, y: f32) -> Option<&UnitId> {
        let row = (y - LISTING_HEAD) / ROW;
        match self.rows.get(row as usize).filter(|_| row >= 0.0)? {
            Row::Unit(id, ..) => Some(id),
            Row::Title(_) => None,
        }
    }

    pub fn row_of(&self, unit: &UnitId) -> Option<Area> {
        let is = |row: &Row| matches!(row, Row::Unit(id, ..) if id == unit);
        let row = self.rows.iter().position(is)? as f32;
        let from = vec2(4.0, LISTING_HEAD + ROW * row);
        Some(Area {
            from,
            to: from + vec2(LISTING - 8.0, ROW),
        })
    }
}

pub fn listing(writer: &mut Writer, listing: &Listing) -> Pixmap {
    let size = listing.size();
    let mut c = Canvas::new(size);
    c.rect(Vec2::ZERO, size, trim(listing.side));
    c.rect(vec2(3.0, 32.0), size - vec2(6.0, 35.0), PLATE);
    let head = letters(
        writer,
        &format!("Rack {}", listing.name),
        24.0,
        LISTING - 20.0,
        None,
    );
    c.write(&head, vec2(2.0, 16.0), 0.0, CREAM, trim(listing.side));
    for (i, row) in listing.rows.iter().enumerate() {
        let y = LISTING_HEAD + ROW * i as f32;
        match row {
            Row::Title(kind) => {
                c.rect(vec2(6.0, y + 1.5), vec2(LISTING - 12.0, ROW - 3.0), PAPER);
                let line = letters(writer, kind.title(), 14.0, LISTING - 20.0, None);
                c.write(&line, vec2(6.0, y + ROW / 2.0), 0.0, INK, PAPER);
            }
            Row::Unit(_, label, state) => {
                let at = vec2(10.0, y + ROW / 2.0 - 5.0);
                c.round(at, Vec2::splat(10.0), 5.0, tint(*state));
                let line = letters(writer, label, 15.0, LISTING - 34.0, None);
                c.write(&line, vec2(22.0, y + ROW / 2.0), 0.0, CREAM, PLATE);
            }
        }
    }
    c.pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Or you could not read those.
    #[test]
    fn cables_hang_beside_the_servers_and_not_in_front_of_them() {
        for side in Side::ALL {
            for rack in (0..12).map(|number| Rack { side, number }) {
                let fittings = rack.fittings();
                for (_, span) in fittings.iter().filter(|(f, _)| *f == Fitting::Patch) {
                    let guide = (
                        Fitting::Guide,
                        Span {
                            top: span.end(),
                            high: 1,
                        },
                    );
                    assert!(fittings.contains(&guide));
                    for (port, n) in (0..24).flat_map(|port| [0, 77, 54321].map(|n| (port, n))) {
                        let way = route(port, span.top, span.end(), n);
                        let below = f32::from(span.end() + 1) * HIGH;
                        for ends in way.windows(2).filter(|ends| ends[1].y > below) {
                            let beside = |x: f32| x < -4.0 || x > WIDE + 4.0;
                            assert!(beside(ends[0].x) && beside(ends[1].x), "{port}: {ends:?}");
                            // And within the rack.
                            assert!(ends[1].x > -55.0 && ends[1].x < WIDE + 55.0);
                        }
                    }
                }
            }
        }
    }
}
