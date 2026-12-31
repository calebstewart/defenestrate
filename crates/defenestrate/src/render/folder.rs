//! Folders out of the drawer, shut and open, and the copier that waits for them.

use super::{
    cozy::{CREAM, FADED, HIGHLIGHT, INK, WHITE, folder_colours},
    mesh::{Colour, Mesh, rgb},
    rolodex::{Canvas, letters},
    text::Writer,
};
use defenestrate_world::{
    machines::Machine,
    room::{Look, Place},
};
use glam::{Vec2, vec2, vec3};
use resvg::tiny_skia::Pixmap;

pub(super) const TERRACOTTA: Colour = rgb(0xc4523a);
/// The tab of a copy, and the rest of it.
const COPY: Colour = rgb(0x2f5fb0);
const COPY_CARD: Colour = rgb(0xf4f1ea);
pub(super) const PENCIL: Colour = rgb(0x8f6a4a);

/// A card, its tab and its edge.
fn colours(look: Look, copy: bool) -> [Colour; 3] {
    let (card, tab) = if copy {
        (COPY_CARD, COPY)
    } else {
        folder_colours(look)
    };
    [card, tab, card.lit(0.84)]
}

/// A shut folder with its name, where it is from and how far it is.
pub fn shut(
    writer: &mut Writer,
    (name, from): (&str, &str),
    look: Look,
    copy: bool,
    percent: Option<u8>,
) -> Pixmap {
    let size = vec2(375.0, 300.0);
    let [card, tab, edge] = colours(look, copy);
    let mut c = Canvas::new(size);
    c.round(vec2(3.0, 0.0), vec2(165.0, 60.0), 9.0, edge);
    c.round(vec2(6.0, 3.0), vec2(159.0, 60.0), 8.0, tab);
    c.round(vec2(0.0, 31.0), size - vec2(0.0, 31.0), 8.0, edge);
    c.round(vec2(3.0, 34.0), size - vec2(6.0, 37.0), 6.0, card);
    if copy {
        let line = letters(writer, "COPY", 27.0, 140.0, None);
        c.write(&line, vec2(85.0, 18.0), 0.5, WHITE, COPY);
    }
    let paper = rgb(0xfffdf6);
    c.round(vec2(30.0, 65.0), vec2(315.0, 75.0), 4.0, paper);
    let ink = if look == Look::Broken { FADED } else { INK };
    let line = letters(writer, name, 34.0, 295.0, None);
    let wide = line.width as f32 / Canvas::DENSITY;
    c.write(&line, vec2(size.x / 2.0, 102.0), 0.5, ink, paper);
    if look == Look::Broken {
        let from = vec2((size.x - wide) / 2.0 + 8.0, 101.0);
        c.rect(from, vec2(wide - 16.0, 3.0), FADED);
    }
    let mut below = 165.0;
    if let Some(percent) = percent {
        c.round(vec2(30.0, 152.0), vec2(315.0, 38.0), 19.0, INK);
        let full = 307.0 * f32::from(percent) / 100.0;
        c.round(
            vec2(34.0, 156.0),
            vec2(full.max(30.0), 30.0),
            15.0,
            HIGHLIGHT,
        );
        let line = letters(writer, &format!("{percent}%"), 24.0, 100.0, None);
        c.write(&line, vec2(size.x / 2.0, 172.0), 0.5, CREAM, INK);
        below = 202.0;
    }
    c.round(vec2(30.0, below), vec2(315.0, 41.0), 20.0, TERRACOTTA);
    let line = letters(writer, &format!("from {from}"), 24.0, 290.0, None);
    c.write(&line, vec2(38.0, below + 21.0), 0.0, CREAM, TERRACOTTA);
    c.pixels
}

/// An open one: what there is to know on the left, and the file on the right.
pub fn spread(
    writer: &mut Writer,
    name: &str,
    look: Look,
    properties: &[(String, String)],
) -> Pixmap {
    let size = vec2(750.0, 450.0);
    let [card, tab, edge] = colours(look, false);
    let ink = if look == Look::Broken { FADED } else { INK };
    let mut c = Canvas::new(size);
    c.round(vec2(400.0, 0.0), vec2(210.0, 60.0), 10.0, edge);
    c.round(vec2(403.0, 3.0), vec2(204.0, 60.0), 9.0, tab);
    let line = letters(writer, name, 23.0, 190.0, None);
    c.write(&line, vec2(505.0, 20.0), 0.5, ink, tab);
    c.round(vec2(0.0, 35.0), size - vec2(0.0, 35.0), 10.0, edge);
    c.round(vec2(3.5, 38.5), size - vec2(7.0, 42.0), 8.0, card);
    c.rect(vec2(371.0, 38.5), vec2(8.0, size.y - 42.0), card.lit(0.93));

    c.round(vec2(30.0, 67.0), vec2(320.0, 350.0), 5.0, CREAM);
    c.rect(vec2(177.0, 57.0), vec2(46.0, 7.0), rgb(0x9a9a9e));
    let line = letters(writer, "Properties", 25.0, 280.0, None);
    c.write(&line, vec2(42.0, 95.0), 0.0, TERRACOTTA, CREAM);
    c.rect(vec2(50.0, 115.0), vec2(280.0, 2.0), rgb(0xd8bb93));
    let step = (292.0 / properties.len().max(1) as f32).min(56.0);
    let high = (step * 0.4).min(22.0);
    for (i, (what, value)) in properties.iter().enumerate() {
        let top = 122.0 + step * i as f32;
        let small = high * 0.74;
        let line = letters(writer, what, small, 280.0, None);
        c.write(
            &line,
            vec2(50.0 - small * 0.4, top + step * 0.27),
            0.0,
            PENCIL,
            CREAM,
        );
        let line = letters(writer, value, high, 296.0, None);
        c.write(
            &line,
            vec2(50.0 - high * 0.4, top + step * 0.68),
            0.0,
            INK,
            CREAM,
        );
    }

    c.rect(vec2(433.0, 87.0), vec2(270.0, 330.0), card.lit(0.88));
    let paper = rgb(0xfffdf6);
    c.rect(vec2(427.0, 81.0), vec2(270.0, 330.0), paper);
    let ending = std::path::Path::new(name).extension();
    let ending = ending.map(|e| e.display().to_string().to_uppercase());
    let ending = ending.filter(|e| e.chars().count() <= 5);
    let badge = if look == Look::Broken {
        FADED
    } else {
        rgb(0xd9694f)
    };
    c.round(vec2(502.0, 130.0), vec2(120.0, 78.0), 8.0, badge);
    let line = letters(
        writer,
        ending.as_deref().unwrap_or("File"),
        40.0,
        112.0,
        None,
    );
    c.write(&line, vec2(562.0, 170.0), 0.5, paper, badge);
    let line = letters(writer, name, 32.0, 256.0, None);
    c.write(&line, vec2(562.0, 248.0), 0.5, ink, paper);
    for (i, wide) in [190.0, 210.0, 165.0, 200.0].into_iter().enumerate() {
        let at = vec2(562.0 - wide / 2.0, 290.0 + 24.0 * i as f32);
        c.rect(at, vec2(wide, 7.0), rgb(0xeadfca));
    }
    c.pixels
}

/// How high the glass is, under the lid.
const GLASS: f32 = 0.81;

/// An office copier, facing the room.
pub fn copier(m: &mut Mesh, copier: &Machine) {
    const PLASTIC: Colour = rgb(0xe9dcc0);
    const TEAL: Colour = rgb(0x3f7264);
    let (a, b, high) = (copier.floor.from, copier.floor.to, copier.height);
    let mut block = |from: (f32, f32, f32), to: (f32, f32, f32), colour| {
        m.block(from.into(), to.into(), colour);
    };
    block((a.x + 0.03, 0.0, a.y + 0.02), (b.x, 0.07, b.y - 0.02), INK);
    block((a.x, 0.07, a.y), (b.x, 0.7, b.y), PLASTIC);
    block(
        (a.x - 0.012, 0.7, a.y - 0.008),
        (b.x, 0.8, b.y + 0.008),
        TEAL,
    );
    block(
        (a.x + 0.04, 0.8, a.y + 0.04),
        (b.x - 0.04, GLASS, b.y - 0.04),
        rgb(0x8fb8b0),
    );
    block(
        (a.x + 0.01, 0.835, a.y + 0.01),
        (b.x, high, b.y - 0.01),
        CREAM,
    );
    // The hinge holds the lid up.
    block((b.x - 0.05, 0.8, a.y + 0.03), (b.x, 0.84, b.y - 0.03), INK);
    // Where the paper comes out.
    block(
        (a.x - 0.09, 0.55, a.y + 0.1),
        (a.x, 0.562, b.y - 0.1),
        rgb(0xb8a88d),
    );
    block(
        (a.x - 0.07, 0.562, a.y + 0.14),
        (a.x, 0.568, b.y - 0.14),
        WHITE,
    );

    let front = |y: f32, along: f32, size: Vec2| Place {
        centre: vec3(a.x, y, (a.y + b.y) / 2.0 + along),
        size,
        ..copier.front()
    };
    m.fill(&front(0.59, 0.0, vec2(0.36, 0.05)).raised(0.003), INK);
    for y in [0.2, 0.41] {
        let drawer = front(y, 0.0, vec2(0.46, 0.18));
        m.slab(&drawer, 0.018, rgb(0xf6ecd8));
        let handle = front(y + 0.035, 0.0, vec2(0.16, 0.03));
        m.slab(&handle.raised(0.018), 0.014, rgb(0x8f7f68));
    }
    m.slab(
        &front(0.75, -0.15, vec2(0.07, 0.055)).raised(0.012),
        0.012,
        HIGHLIGHT,
    );
    m.slab(
        &front(0.75, 0.07, vec2(0.2, 0.05)).raised(0.012),
        0.006,
        rgb(0xc7f0d8),
    );
}

/// The light under its lid, `t` of the way across.
pub fn copier_light(m: &mut Mesh, copier: &Machine, t: f32) {
    let (a, b) = (copier.floor.from, copier.floor.to);
    let at = a.y + (b.y - a.y) * t.clamp(0.0, 1.0);
    let level = |half: f32| {
        let (from, to) = ((at - half).max(a.y), (at + half).min(b.y));
        (vec3(a.x + 0.02, GLASS, from), vec3(b.x - 0.05, 0.834, to))
    };
    let (from, to) = level(0.05);
    m.block(from, to, WHITE);
    // It spills out from under the lid.
    for (half, out) in [(0.2, 0.05), (0.12, 0.1), (0.07, 0.16)] {
        let (from, to) = level(half);
        let low = vec3(a.x - out, GLASS - 0.01, from.z);
        let high = vec3(a.x + 0.01, 0.84 + out * 0.3, to.z);
        m.block(low, high, Colour(0xd4fff6, 0.3));
    }
}
