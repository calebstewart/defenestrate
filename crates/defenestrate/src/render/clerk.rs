//! Pam's arm, her clipboard, and the permission slip on it.

use super::{
    Scene, cozy,
    light::Light,
    mesh::{Colour, Mesh, rgb},
    rolodex::{Canvas, Face, letters, rubber},
    text::Writer,
};
use defenestrate_world::{
    clerk::{ARM, BOARD, GRIP, LINE, PAGE, Pose, scrawl},
    room::Quad,
};
use glam::{Mat4, Vec2, Vec3, vec2};
use resvg::tiny_skia::Pixmap;
use std::f32::consts::TAU;

const WOOD: Colour = rgb(0x8a5636);
const WOOD_EDGE: Colour = rgb(0x6a4028);
const METAL: Colour = rgb(0xa9b0b3);
const METAL_SHINE: Colour = rgb(0xd3d8da);
const METAL_SIDE: Colour = rgb(0x6f767a);
const PAPER: Colour = rgb(0xfff6e2);
const UNDER: Colour = rgb(0xe6d8b8);
const INK: Colour = rgb(0x4a3324);
const FAINT: Colour = rgb(0x8d7358);
const RED: Colour = rgb(0xc4523a);
const GREEN: Colour = rgb(0x3f8a55);
const PEN: Colour = rgb(0x2b3f8c);
const NOTE: Colour = rgb(0xf6e3b4);
const PAD: Colour = rgb(0x39445f);
const PAD_RIM: Colour = rgb(0x22293b);
const SLEEVE: Colour = rgb(0x2f638f);
const SLEEVE_SIDE: Colour = rgb(0x264f73);
const CUFF: Colour = rgb(0xfbf0dc);
const CUFF_SIDE: Colour = rgb(0xd9c9a5);
const SKIN: Colour = rgb(0xd99f78);
const SKIN_SIDE: Colour = rgb(0xbd8360);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stamp {
    Void,
    Approved,
}

/// What the slip says. Also its name among the faces. What is typed where nobody may see
/// it is never in here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Page {
    /// Which of how many this is, if there are more.
    pub pile: Option<(usize, usize)>,
    /// Lines of the sentence, and which part of how many that is, if it has more.
    pub message: Vec<String>,
    pub part: Option<(usize, usize)>,
    pub action: String,
    pub rows: Vec<(&'static str, String)>,
    /// What PAM has to say, in lines.
    pub note: Vec<String>,
    /// It wants something else than letters, such as a finger.
    pub pad: bool,
    pub signer: String,
    pub signers: Option<(usize, usize)>,
    /// What goes on the line.
    pub label: String,
    /// What is on it, if it may be seen.
    pub answer: Option<String>,
    pub hints: Vec<String>,
    pub stamp: Option<Stamp>,
}

/// All of it, as you see it now.
#[derive(Debug, PartialEq)]
pub struct Board {
    pub pose: Pose,
    /// How dark the room is behind it, from 0 to 1.
    pub shade: f32,
    /// How many slips there are below this one.
    pub below: usize,
    pub page: Page,
    /// How many characters there are on the line, and whether they count no more.
    pub signed: usize,
    pub struck: bool,
    /// How much of the light is left, from 0 to 1.
    pub dim: f32,
}

impl Board {
    pub fn face(&self) -> Face {
        Face::Slip(self.page.clone())
    }

    fn page_quad(&self) -> Quad {
        let at = |on| self.pose.on_page(on).extend(0.0);
        let size = PAGE.1;
        Quad {
            centre: at(size / 2.0),
            across: at(vec2(size.x, 0.0)) - at(Vec2::ZERO),
            down: at(vec2(0.0, size.y)) - at(Vec2::ZERO),
        }
    }
}

/// How many characters there are on one line of the sentence, and how many lines.
pub const COLUMNS: usize = 30;
pub const LINES: usize = 5;
/// The same for what PAM says.
pub const NOTE_COLUMNS: usize = 40;
pub const NOTE_LINES: usize = 3;

const LEFT: f32 = 36.0;

/// Paint the page.
pub fn page(writer: &mut Writer, page: &Page) -> Pixmap {
    let size = PAGE.1;
    let mut canvas = Canvas::new(size);
    canvas.rect(Vec2::ZERO, size, PAPER);
    canvas.rect(Vec2::ZERO, vec2(size.x, 46.0), RED);
    let wide = size.x - 2.0 * LEFT;
    // `before` is how much of it is left of `x`: none, or all.
    let mut put = |canvas: &mut Canvas, says: &str, high: f32, x: f32, y: f32, width: f32, ink| {
        if says.is_empty() {
            return;
        }
        let margin = high * 0.4;
        let line = letters(writer, says, high, width + 2.0 * margin, None);
        canvas.write(&line, vec2(x - margin, y), 0.0, ink, PAPER);
    };
    put(
        &mut canvas,
        "PERMISSION SLIP",
        26.0,
        LEFT,
        23.0,
        300.0,
        PAPER,
    );
    if let Some((this, all)) = page.pile {
        let says = format!("{this} of {all}");
        put(&mut canvas, &says, 22.0, size.x - 92.0, 23.0, 70.0, PAPER);
    }
    for (i, line) in page.message.iter().enumerate() {
        let y = 76.0 + 33.0 * i as f32;
        put(&mut canvas, line, 28.0, LEFT, y, wide, INK);
    }
    if let Some((part, all)) = page.part {
        let says = format!("Part {part} of {all}. Page Up and Page Down turn it");
        put(&mut canvas, &says, 18.0, LEFT, 240.0, wide, RED);
    }
    put(&mut canvas, &page.action, 18.0, LEFT, 268.0, wide, FAINT);
    for (i, (what, value)) in page.rows.iter().enumerate() {
        let y = 302.0 + 32.0 * i as f32;
        put(&mut canvas, what, 20.0, LEFT, y, 110.0, FAINT);
        put(&mut canvas, value, 22.0, LEFT + 116.0, y, wide - 116.0, INK);
    }
    let noted = (LEFT - 12.0, 396.0, wide + 24.0);
    let indent = if page.pad { 96.0 } else { 0.0 };
    if page.pad {
        let at = vec2(noted.0 + 8.0, noted.1 + 6.0);
        canvas.round(at, vec2(84.0, 76.0), 10.0, PAD_RIM);
        canvas.round(at + 7.0, vec2(70.0, 62.0), 6.0, PAD);
        // Somebody was here before.
        for (i, high) in [40.0, 28.0, 16.0].into_iter().enumerate() {
            let wide = high * 0.72;
            let middle = at + vec2(42.0, 38.0);
            let corner = middle - vec2(wide, high) / 2.0;
            let colour = if i % 2 == 0 { PAD_RIM } else { PAD };
            canvas.round(corner, vec2(wide, high), wide / 2.0, colour);
        }
    }
    if !page.note.is_empty() {
        let at = vec2(noted.0 + indent, noted.1 + 4.0);
        let lines = page.note.len() as f32;
        let box_size = vec2(noted.2 - indent, 14.0 + 25.0 * lines);
        canvas.round(at, box_size, 8.0, NOTE);
        for (i, line) in page.note.iter().enumerate() {
            let y = at.y + 19.5 + 25.0 * i as f32;
            let width = box_size.x - 24.0;
            put(&mut canvas, line, 20.0, at.x + 12.0, y, width, INK);
        }
    }
    let (line, long) = LINE;
    let says = format!("Signature of {}", page.signer);
    put(&mut canvas, &says, 20.0, LEFT, line.y - 72.0, 300.0, INK);
    // A stamp goes where that is.
    if let Some((this, all)) = page.signers.filter(|_| page.stamp.is_none()) {
        let says = format!("{this} of {all}: Up, Down");
        let x = LEFT + long - 150.0;
        put(&mut canvas, &says, 18.0, x, line.y - 72.0, 150.0, FAINT);
    }
    canvas.rect(line, vec2(long, 2.5), INK);
    if let Some(answer) = &page.answer {
        put(
            &mut canvas,
            answer,
            30.0,
            LEFT + 6.0,
            line.y - 20.0,
            wide,
            PEN,
        );
    }
    put(
        &mut canvas,
        &page.label,
        18.0,
        LEFT,
        line.y + 18.0,
        wide,
        FAINT,
    );
    for (i, hint) in page.hints.iter().enumerate() {
        let y = line.y + 60.0 + 27.0 * i as f32;
        put(&mut canvas, hint, 19.0, LEFT, y, wide, INK);
    }
    if let Some(stamp) = page.stamp {
        let (says, colour) = match stamp {
            Stamp::Void => ("VOID", RED),
            Stamp::Approved => ("APPROVED", GREEN),
        };
        let middle = vec2(size.x * 0.72, line.y - 108.0);
        rubber(&mut canvas, writer, says, colour, PAPER, 40.0, middle);
    }
    canvas.pixels
}

/// The arm and the board, with nothing on the page yet.
fn body(board: &Board) -> Mesh {
    let mut m = Mesh::default();
    let pose = &board.pose;
    let mut face = |corners: &[Vec2], colour: Colour| {
        let corners: Vec<_> = corners
            .iter()
            .map(|at| pose.point(*at).extend(0.0))
            .collect();
        m.polygon(&corners, Vec3::Z, colour);
    };
    let along = ARM.normalize();
    let side = along.perp();
    // Part of the arm, from so far along it to there.
    let part = |from: (f32, f32), to: (f32, f32)| {
        let at = |(along_it, half): (f32, f32), which: f32| {
            GRIP + along * along_it + side * half * which
        };
        [at(from, -1.0), at(to, -1.0), at(to, 1.0), at(from, 1.0)]
    };
    let low = |from: (f32, f32), to: (f32, f32)| {
        let [_, _, c, d] = part(from, to);
        let inner = part((from.0, from.1 * 0.35), (to.0, to.1 * 0.35));
        [inner[3], inner[2], c, d]
    };
    // As long as it takes to be out of the picture.
    face(&part((118.0, 70.0), (2600.0, 130.0)), SLEEVE);
    face(&low((118.0, 70.0), (2600.0, 130.0)), SLEEVE_SIDE);
    face(&part((92.0, 62.0), (128.0, 64.0)), CUFF);
    face(&low((92.0, 62.0), (128.0, 64.0)), CUFF_SIDE);
    face(&part((-10.0, 50.0), (96.0, 44.0)), SKIN);
    face(&low((-10.0, 50.0), (96.0, 44.0)), SKIN_SIDE);

    let block = |at: Vec2, size: Vec2, cut: f32| rounded(at, size, cut);
    face(&block(vec2(4.0, 6.0), BOARD, 22.0), WOOD_EDGE);
    face(&block(Vec2::ZERO, BOARD, 22.0), WOOD);
    let (at, size) = PAGE;
    for i in (1..=board.below.min(4)).rev() {
        let off = vec2(5.0, 5.0) * i as f32;
        let corners = block(at + off, size, 0.0);
        face(&corners, if i % 2 == 0 { PAPER.lit(0.93) } else { UNDER });
    }
    face(&block(at, size, 0.0), PAPER);
    // The clip.
    face(
        &block(vec2(190.0, 22.0), vec2(220.0, 48.0), 10.0),
        METAL_SIDE,
    );
    face(&block(vec2(190.0, 18.0), vec2(220.0, 46.0), 10.0), METAL);
    face(
        &block(vec2(198.0, 22.0), vec2(204.0, 9.0), 3.0),
        METAL_SHINE,
    );
    face(&block(vec2(262.0, -12.0), vec2(76.0, 38.0), 14.0), METAL);
    face(&block(vec2(286.0, -2.0), vec2(28.0, 16.0), 7.0), WOOD_EDGE);
    // Her thumb is in front.
    let thumb = |from: f32, half: f32, colour| {
        let tip = GRIP + vec2(from, -26.0);
        let corners: [Vec2; 16] = std::array::from_fn(|i| {
            let turn = Vec2::from_angle(TAU * i as f32 / 16.0);
            tip + turn * vec2(half * 1.5, half)
        });
        (corners, colour)
    };
    for (corners, colour) in [thumb(-20.0, 21.0, SKIN_SIDE), thumb(-21.0, 18.0, SKIN)] {
        face(&corners, colour);
    }
    m
}

/// A rectangle with its corners cut off twice, which looks round from here.
fn rounded(at: Vec2, size: Vec2, cut: f32) -> Vec<Vec2> {
    if cut <= 0.0 {
        let to = at + size;
        return vec![at, vec2(to.x, at.y), to, vec2(at.x, to.y)];
    }
    let corner = |middle: Vec2, from: f32| {
        (0..4).map(move |i| middle + Vec2::from_angle((from + i as f32 / 12.0) * TAU) * cut)
    };
    let (a, b) = (at + cut, at + size - cut);
    corner(a, 0.5)
        .chain(corner(vec2(b.x, a.y), 0.75))
        .chain(corner(b, 0.0))
        .chain(corner(vec2(a.x, b.y), 0.25))
        .collect()
}

/// What you have signed so far.
fn ink(board: &Board) -> Mesh {
    let mut m = Mesh::default();
    let mut stroke = |from: Vec2, to: Vec2, thick: f32, colour: Colour| {
        let along = (to - from).normalize_or(Vec2::X);
        // A little longer, so that there are no gaps where it turns.
        let (along, side) = (along * thick * 0.3, along.perp() * thick / 2.0);
        let (from, to) = (from - along, to + along);
        let corners = [from - side, to - side, to + side, from + side];
        let corners = corners.map(|at| board.pose.on_page(at).extend(0.0));
        m.polygon(&corners, Vec3::Z, colour);
    };
    let line = scrawl(board.signed);
    let colour = if board.struck { PEN.pale(PAPER) } else { PEN };
    for pair in line.windows(2) {
        stroke(pair[0], pair[1], 3.4, colour);
    }
    if board.struck
        && let Some(last) = line.last()
    {
        let (y, left) = (LINE.0.y - 24.0, LINE.0.x);
        stroke(vec2(left, y + 6.0), vec2(last.x + 10.0, y - 6.0), 4.0, RED);
    }
    m
}

impl Scene {
    /// In front of everything that is drawn so far, with nothing on the page yet.
    pub(super) unsafe fn draw_board(
        &mut self,
        gl: &glow::Context,
        flat: &Mat4,
        size: Vec2,
        board: &Board,
        light: Light,
    ) {
        unsafe {
            self.light = light;
            if board.shade > 0.0 {
                self.cover(gl, flat, size, Colour(cozy::INK.0, board.shade));
            }
            self.dim = board.dim;
            self.set_view(gl, flat, false);
            self.moving.upload(gl, &body(board), glow::STREAM_DRAW);
            self.moving.draw(gl);
            self.dim = 1.0;
        }
    }

    /// What is on it: nobody else's business, so that no tape has it.
    pub(super) unsafe fn write_slip(
        &mut self,
        gl: &glow::Context,
        flat: &Mat4,
        board: &Board,
        light: Light,
    ) {
        let texture = self.faces.get(&board.face()).map(|label| label.texture);
        (self.light, self.dim) = (light, board.dim);
        unsafe {
            self.draw_windows(gl, flat, [(board.page_quad(), texture)].into_iter());
            self.set_view(gl, flat, false);
            self.moving.upload(gl, &ink(board), glow::STREAM_DRAW);
            self.moving.draw(gl);
        }
        self.dim = 1.0;
    }
}
