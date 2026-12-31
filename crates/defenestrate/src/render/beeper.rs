//! The beeper: its body, and what is on its screen.

use super::{
    dots,
    mesh::{Colour, Mesh, rgb},
    text::Writer,
};
use defenestrate_world::beeper::{Button, GREEN, KEY, PAD, RED, SCREEN, SIZE, Sight, TOP};
use glam::{Vec2, vec2};
use resvg::tiny_skia::{Color, Pixmap};

const BODY: Colour = rgb(0x2f2a27);
const BEVEL: Colour = rgb(0x453e39);
const SIDE: Colour = rgb(0x171412);
const PLATE: Colour = rgb(0x25211f);
const GROOVE: Colour = rgb(0x1a1715);
const BUTTON: Colour = rgb(0x3d3733);
const PUSHED: Colour = rgb(0x1b1816);
const ARROW: Colour = rgb(0xe3cd8d);
const READ: Colour = rgb(0xb9d957);
const DELETE: Colour = rgb(0xe8503a);
const LAMP: Colour = rgb(0xff7a3d);
const LAMP_OFF: Colour = rgb(0x5b2c24);

/// The glass, and the letters behind it.
const GLASS: Colour = rgb(0x8ed8a2);
/// The small one has no light behind it.
const TOP_GLASS: Colour = rgb(0xa9b89f);
const INK: [u8; 3] = [0x16, 0x24, 0x1a];

/// How many layers up the screen is.
pub const ON_GLASS: f32 = 7.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Glass {
    Screen,
    /// In the top edge.
    Top,
}

/// What a screen says. Also the name of its picture in the cache.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Lines {
    pub glass: Glass,
    pub lines: Vec<String>,
    /// Pixels to a dot.
    pub dot: u8,
}

/// A screen, a whole number of pixels to each dot.
pub fn screen(writer: &mut Writer, Lines { glass, lines, dot }: &Lines) -> Pixmap {
    let (size, colour) = match glass {
        Glass::Screen => (SCREEN.1, GLASS),
        Glass::Top => (TOP.1, TOP_GLASS),
    };
    let dot = u32::from((*dot).max(1));
    let size = size.as_uvec2() * dot;
    let mut picture = Pixmap::new(size.x, size.y).expect("neither empty nor huge");
    let [r, g, b] = [16, 8, 0].map(|shift| (colour.0 >> shift & 0xff) as u8);
    picture.fill(Color::from_rgba8(r, g, b, 255));
    // A gap shows between the dots once they are large enough.
    let solid = if dot > 2 { dot - 1 } else { dot };
    let pixels = picture.data_mut();
    for (row, line) in lines.iter().enumerate() {
        for (x, y) in dots::line(writer, line) {
            let (x, y) = (x as u32 * dot, (row * dots::DOWN + y) as u32 * dot);
            for (x, y) in (y..y + solid).flat_map(|y| (x..x + solid).map(move |x| (x, y))) {
                if x < size.x && y < size.y {
                    let at = ((y * size.x + x) * 4) as usize;
                    pixels[at..at + 3].copy_from_slice(&INK);
                }
            }
        }
    }
    picture
}

/// All but the screen, with its light on or off and perhaps a button pushed.
pub fn body(m: &mut Mesh, sight: &Sight, light: bool, pushed: Option<Button>) {
    let mut face = |corners: &[Vec2], layer: f32, colour: Colour| {
        let corners: Vec<_> = corners.iter().map(|at| sight.point(*at, layer)).collect();
        m.polygon(&corners, glam::Vec3::Y, colour);
    };
    // A rectangle without its corners.
    let cut = |at: Vec2, size: Vec2, by: f32| {
        let (a, b) = (at, at + size);
        [
            vec2(a.x + by, a.y),
            vec2(b.x - by, a.y),
            vec2(b.x, a.y + by),
            vec2(b.x, b.y - by),
            vec2(b.x - by, b.y),
            vec2(a.x + by, b.y),
            vec2(a.x, b.y - by),
            vec2(a.x, a.y + by),
        ]
    };
    let (w, h) = (SIZE.x, SIZE.y);
    if light {
        let glow = cut(vec2(13.0, -7.0), vec2(24.0, 9.0), 3.0);
        face(&glow, 0.0, Colour(LAMP.0, 0.25));
    }
    let lamp = if light { LAMP } else { LAMP_OFF };
    face(&cut(vec2(18.0, -3.0), vec2(14.0, 5.0), 1.0), 1.0, lamp);
    face(&cut(Vec2::splat(2.0), SIZE, 7.0), 2.0, SIDE);
    face(&cut(Vec2::ZERO, SIZE, 7.0), 3.0, BODY);
    let bevel = [
        vec2(7.0, 0.0),
        vec2(w - 7.0, 0.0),
        vec2(w, 7.0),
        vec2(w - 6.0, 11.0),
        vec2(6.0, 11.0),
        vec2(0.0, 7.0),
    ];
    face(&bevel, 4.0, BEVEL);
    let (glass, inner) = (TOP.0 - vec2(2.0, 1.0), TOP.1 + vec2(4.0, 2.0));
    face(
        &cut(glass - vec2(1.0, 0.6), inner + vec2(2.0, 1.2), 0.0),
        5.0,
        GROOVE,
    );
    face(&cut(glass, inner, 1.0), 6.0, TOP_GLASS);
    face(&cut(vec2(6.0, 13.0), vec2(w - 12.0, 56.0), 3.0), 4.0, PLATE);
    let groove = [
        vec2(6.0, 13.0),
        vec2(w - 6.0, 13.0),
        vec2(w - 9.0, 16.0),
        vec2(9.0, 16.0),
    ];
    face(&groove, 5.0, GROOVE);
    let (glass, inner) = (SCREEN.0 - 2.0, SCREEN.1 + 4.0);
    face(&cut(glass, inner, 2.0), 6.0, GLASS);

    let push = |button| {
        if pushed == Some(button) {
            PUSHED
        } else {
            BUTTON
        }
    };
    for (at, mark, button) in [(GREEN, READ, Button::Green), (RED, DELETE, Button::Red)] {
        face(&cut(at, KEY, 2.0), 5.0, push(button));
        let dash = cut(at + vec2(6.0, 3.0), vec2(10.0, 2.6), 0.8);
        face(&dash, 6.0, mark);
    }
    face(&cut(PAD, vec2(54.0, 22.0), 9.0), 5.0, PUSHED);
    type Shape<'a> = &'a [(f32, f32)];
    let pad: [(Button, Shape, Shape); 4] = [
        (
            Button::Left,
            &[
                (9.0, 1.0),
                (15.0, 1.0),
                (15.0, 21.0),
                (9.0, 21.0),
                (1.0, 13.0),
                (1.0, 9.0),
            ],
            &[(6.0, 11.0), (11.0, 8.0), (11.0, 14.0)],
        ),
        (
            Button::Right,
            &[
                (39.0, 1.0),
                (45.0, 1.0),
                (53.0, 9.0),
                (53.0, 13.0),
                (45.0, 21.0),
                (39.0, 21.0),
            ],
            &[(48.0, 11.0), (43.0, 8.0), (43.0, 14.0)],
        ),
        (
            Button::Up,
            &[(17.0, 1.0), (37.0, 1.0), (37.0, 10.0), (17.0, 10.0)],
            &[(27.0, 3.0), (30.0, 8.0), (24.0, 8.0)],
        ),
        (
            Button::Down,
            &[(17.0, 12.0), (37.0, 12.0), (37.0, 21.0), (17.0, 21.0)],
            &[(27.0, 19.0), (30.0, 14.0), (24.0, 14.0)],
        ),
    ];
    let on_pad =
        |shape: Shape| -> Vec<Vec2> { shape.iter().map(|(x, y)| PAD + vec2(*x, *y)).collect() };
    for (button, shape, arrow) in pad {
        face(&on_pad(shape), 6.0, push(button));
        face(&on_pad(arrow), 7.0, ARROW);
    }
    // Where a real one beeps.
    for slot in 0..5 {
        let at = vec2(16.0 + 7.0 * slot as f32, h - 12.0);
        face(&cut(at, vec2(4.0, 1.4), 0.4), 5.0, PUSHED);
    }
}
