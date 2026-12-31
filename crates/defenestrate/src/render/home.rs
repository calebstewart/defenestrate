//! The home room's own things: its foyer and front door, and the furniture.

use super::{
    Sign,
    cozy::{self, CREAM, FRAME, HIGHLIGHT, INK, WHITE},
    mesh::{Colour, Mesh, rgb},
    text::Text,
};
use defenestrate_world::{
    home::{Choice, Home, Kind, Piece},
    room::{Area, Place},
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::FRAC_PI_2;

const WOOD: Colour = rgb(0x8a5636);
const LINEN: Colour = rgb(0xfbf0dc);
const BLANKET: Colour = rgb(0x3f7264);
const BRASS: Colour = rgb(0xf4c04e);

/// Everything beyond the four walls of the room, and what stands in it.
pub fn home(m: &mut Mesh, home: &Home, way_up: Option<Place>) {
    foyer(m, home, way_up);
    front_door(m, &home.front_door);
    bedside_rug(m, &home.bed().floor);
    for piece in &home.furniture {
        match piece.kind {
            Kind::Bed => bed(m, piece),
            Kind::Nightstand => nightstand(m, piece),
            Kind::Dresser => dresser(m, piece),
            Kind::Desk => desk(m, piece),
            Kind::Chair => chair(m, piece),
        }
    }
}

fn foyer(m: &mut Mesh, home: &Home, way_up: Option<Place>) {
    let [front, left, right, back] = home.foyer.walls();
    // The other side of the arch.
    let arch = Place {
        centre: home.arch.centre.with_z(home.foyer.from.y),
        angle: 0.0,
        ..home.arch
    };
    cozy::wall(m, &front, 0xe6c294, Some(arch));
    cozy::wall(m, &left, 0xd8ad80, way_up);
    cozy::wall(m, &right, 0xefd2a9, None);
    cozy::wall(m, &back, 0xdbb285, None);
    // Under the arch too.
    let floor = Area {
        from: home.foyer.from.with_y(home.arch.centre.z),
        ..home.foyer
    };
    cozy::floor(m, &floor);
    cozy::ceiling(m, &home.foyer);

    let (w, h) = (home.arch.size.x, home.arch.size.y);
    let thick = home.foyer.from.y - home.arch.centre.z + 0.08;
    let middle = (home.foyer.from.y + home.arch.centre.z) / 2.0;
    for (x, y, size) in [
        // A little into the opening, to cover the ends of the skirting boards.
        (-(w / 2.0 + 0.045), h / 2.0, vec2(0.11, h)),
        (w / 2.0 + 0.045, h / 2.0, vec2(0.11, h)),
        (0.0, h + 0.05, vec2(w + 0.2, 0.1)),
    ] {
        let bar = Place {
            centre: vec3(x, y, middle),
            size,
            ..home.arch
        };
        m.cuboid(&bar, thick, CREAM);
    }

    let door = home.front_door.centre;
    for (y, (w, from, to), colour) in [
        (0.006, (0.65, 0.2, 0.9), 0x6b5a3c),
        (0.01, (0.57, 0.27, 0.83), 0x8a764f),
    ] {
        let (a, b) = (vec2(-w, door.z - to), vec2(w, door.z - from));
        m.flat(a, b, y, true, rgb(colour));
    }
}

fn front_door(m: &mut Mesh, place: &Place) {
    const RED: Colour = rgb(0xa63d2f);
    cozy::door(m, place, RED);
    let leaf = place.raised(0.04);
    let light = [
        vec2(0.12, 0.27),
        vec2(0.12, 0.17),
        vec2(0.25, 0.09),
        vec2(0.5, 0.05),
        vec2(0.75, 0.09),
        vec2(0.88, 0.17),
        vec2(0.88, 0.27),
    ];
    m.on(&leaf, &light, rgb(0xbfe4f2));
    let bar = leaf.raised(0.004);
    m.rect(&bar, vec2(0.485, 0.05), vec2(0.515, 0.27), RED);
    m.rect(&bar, vec2(0.36, 0.62), vec2(0.64, 0.655), BRASS);
}

fn bedside_rug(m: &mut Mesh, bed: &Area) {
    let (from, to) = (
        bed.from - vec2(1.07, 0.41),
        vec2(bed.to.x - 0.38, bed.to.y + 0.41),
    );
    for (i, (inset, colour)) in [(0.0, 0x35506e), (0.12, 0xe9d9b6), (0.2, 0x4d6f93)]
        .into_iter()
        .enumerate()
    {
        let y = 0.01 + i as f32 * 0.004;
        let (a, b) = (from + inset, vec2(to.x, to.y - inset));
        m.flat(a, b, y, true, rgb(colour));
    }
}

/// Its headboard is against the right-hand wall.
fn bed(m: &mut Mesh, piece: &Piece) {
    let Area { from, to } = piece.floor;
    let (foot, head) = (from.x + 0.03, to.x - 0.08);
    let (a, b) = (from.y + 0.04, to.y - 0.04);
    m.block(vec3(foot, 0.1, a), vec3(head, 0.34, b), WOOD);
    for x in [foot, head - 0.1] {
        for z in [a, b - 0.1] {
            m.block(vec3(x, 0.0, z), vec3(x + 0.1, 0.1, z + 0.1), WOOD);
        }
    }
    let board = vec3(to.x, piece.height, to.y);
    m.block(vec3(to.x - 0.1, 0.0, from.y), board, rgb(0x7a4a2d));
    let mattress = vec3(head - 0.02, 0.5, b - 0.02);
    m.block(vec3(foot + 0.03, 0.34, a + 0.02), mattress, LINEN);
    let fold = head - 0.9;
    let cover = vec3(fold, 0.57, b + 0.02);
    m.block(vec3(from.x, 0.36, a - 0.02), cover, BLANKET);
    let turned = vec3(fold - 0.28, 0.57, a - 0.02);
    m.block(turned, vec3(fold, 0.6, b + 0.02), rgb(0xf0dcb4));
    let middle = piece.floor.middle().y;
    for z in [middle - 0.7, middle + 0.06] {
        let pillow = vec3(head - 0.6, 0.5, z);
        m.block(pillow, pillow + vec3(0.52, 0.15, 0.64), WHITE);
    }
}

/// A line around the bed: a click would lie down in it.
pub fn bed_outline(m: &mut Mesh, bed: &Piece) {
    const WIDE: f32 = 0.035;
    let (from, to) = (bed.floor.from - WIDE, bed.floor.to + vec2(-0.12, WIDE));
    let mut edge = |a: Vec2, b: Vec2| {
        m.block(vec3(a.x, 0.59, a.y), vec3(b.x, 0.625, b.y), HIGHLIGHT);
    };
    edge(from, vec2(from.x + WIDE, to.y));
    edge(from, vec2(to.x, from.y + WIDE));
    edge(vec2(from.x, to.y - WIDE), to);
}

fn nightstand(m: &mut Mesh, piece: &Piece) {
    let Area { from, to } = piece.floor;
    let top = 0.55;
    m.block(
        vec3(from.x, 0.0, from.y),
        vec3(to.x, top, to.y),
        rgb(0xa5683f),
    );
    let front = Place {
        centre: vec3(from.x, 0.3, piece.floor.middle().y),
        angle: -FRAC_PI_2,
        size: vec2(0.48, 0.5),
    };
    let drawer = front.raised(0.006);
    m.rect(&drawer, vec2(0.1, 0.1), vec2(0.9, 0.45), rgb(0xb97a4d));
    let pull = drawer.raised(0.006);
    m.rect(&pull, vec2(0.42, 0.24), vec2(0.58, 0.31), rgb(0xf8dfae));

    let lamp = piece.floor.middle() + vec2(0.01, 0.0);
    let stem = vec3(lamp.x, top, lamp.y);
    let (thin, wide) = (vec3(0.03, 0.0, 0.03), vec3(0.13, 0.0, 0.13));
    m.block(stem - thin, stem + thin + Vec3::Y * 0.23, WOOD);
    let shade = stem + Vec3::Y * 0.23;
    let tall = Vec3::Y * (piece.height - shade.y);
    m.block(shade - wide, shade + wide + tall, rgb(0xffe3a0));
}

/// Against the left-hand wall, like the desk.
fn dresser(m: &mut Mesh, piece: &Piece) {
    let Area { from, to } = piece.floor;
    let top = 0.88;
    m.block(
        vec3(from.x, 0.0, from.y),
        vec3(to.x, top, to.y),
        rgb(0x8d5a38),
    );
    let front = Place {
        centre: vec3(to.x, top / 2.0, piece.floor.middle().y),
        angle: FRAC_PI_2,
        size: vec2(to.y - from.y, top),
    };
    for i in 0..6 {
        let corner = vec2(0.035 + (i % 2) as f32 * 0.485, 0.06 + (i / 2) as f32 * 0.3);
        let drawer = front.raised(0.006);
        let far = corner + vec2(0.445, 0.27);
        m.rect(&drawer, corner, far, rgb(0xa36b45));
        let (a, b) = (corner + vec2(0.165, 0.115), corner + vec2(0.28, 0.155));
        m.rect(&drawer.raised(0.006), a, b, rgb(0xf0d9a8));
    }

    // Some books, and a picture of a hill.
    let (x, z) = (from.x + 0.03, from.y + 0.1);
    for (y, tall, inset, colour) in [
        (0.0, 0.06, 0.0, 0x35506e),
        (0.06, 0.05, 0.03, 0xc4523a),
        (0.11, 0.04, 0.04, 0xe9d9b6),
    ] {
        let a = vec3(x + inset, top + y, z + inset);
        let b = vec3(x + 0.27 - inset / 2.0, top + y + tall, z + 0.4 - inset);
        m.block(a, b, rgb(colour));
    }
    let picture = Place {
        centre: vec3(from.x + 0.09, top + 0.185, from.y + 1.22),
        angle: FRAC_PI_2,
        size: vec2(0.35, 0.37),
    };
    m.slab(&picture, 0.03, CREAM);
    let inside = picture.raised(0.034);
    m.rect(&inside, vec2(0.1, 0.1), vec2(0.9, 0.9), rgb(0xb4deee));
    let hill = [
        vec2(0.1, 0.62),
        vec2(0.4, 0.42),
        vec2(0.9, 0.7),
        vec2(0.9, 0.9),
        vec2(0.1, 0.9),
    ];
    m.on(&inside.raised(0.003), &hill, rgb(0x84bb72));
}

/// With a computer that does nothing yet.
fn desk(m: &mut Mesh, piece: &Piece) {
    const PLASTIC: Colour = rgb(0xe3dac4);
    let Area { from, to } = piece.floor;
    let (back, top) = (from.x, 0.78);
    let at = |x: f32, y: f32, z: f32| vec3(back + x, y, from.y + z);
    for z in [0.05, 1.45] {
        m.block(at(0.02, 0.0, z - 0.03), at(0.68, 0.72, z + 0.03), WOOD);
    }
    m.block(at(0.03, 0.0, 1.0), at(0.58, 0.72, 1.36), rgb(0x9a6139));
    let surface = vec3(to.x, top, to.y);
    m.block(at(0.0, 0.72, 0.0), surface, rgb(0xb0754c));

    // The box, the back of the tube, and its front.
    m.block(at(0.08, top, 0.47), at(0.56, 0.9, 0.97), rgb(0xd8cfb8));
    m.block(at(0.02, 0.96, 0.55), at(0.26, 1.24, 0.89), rgb(0xc4baa1));
    m.block(at(0.26, 0.9, 0.49), at(0.54, piece.height, 0.95), PLASTIC);
    let screen = Place {
        centre: at(0.54, 1.115, 0.72),
        angle: FRAC_PI_2,
        size: vec2(0.46, 0.43),
    };
    let layer = |i: i32| screen.raised(0.004 * i as f32);
    m.rect(&layer(1), vec2(0.09, 0.08), vec2(0.91, 0.83), rgb(0xb9af96));
    let glass = [
        vec2(0.13, 0.14),
        vec2(0.5, 0.11),
        vec2(0.87, 0.14),
        vec2(0.89, 0.46),
        vec2(0.87, 0.78),
        vec2(0.5, 0.8),
        vec2(0.13, 0.78),
        vec2(0.11, 0.46),
    ];
    m.on(&layer(2), &glass, rgb(0x26332f));
    let gleam = [
        vec2(0.18, 0.18),
        vec2(0.42, 0.16),
        vec2(0.26, 0.5),
        vec2(0.17, 0.52),
    ];
    m.on(&layer(3), &gleam, Colour(0xd6f0e2, 0.28));
    m.rect(&layer(2), vec2(0.8, 0.88), vec2(0.86, 0.94), rgb(0x7bd88f));
    let slot = Place {
        centre: at(0.56, 0.84, 0.72),
        size: vec2(0.5, 0.12),
        ..screen
    };
    m.rect(
        &slot.raised(0.006),
        vec2(0.56, 0.35),
        vec2(0.92, 0.5),
        rgb(0x6d6654),
    );

    // Keyboard, mouse and lamp.
    m.block(at(0.6, top, 0.49), at(0.72, top + 0.025, 0.91), PLASTIC);
    m.block(at(0.62, top, 1.0), at(0.7, top + 0.03, 1.06), PLASTIC);
    m.block(at(0.12, top, 0.1), at(0.18, 1.1, 0.16), rgb(0xc4523a));
    m.block(at(0.08, 1.1, 0.04), at(0.32, 1.2, 0.22), rgb(0xd9694f));
}

/// Facing the desk, which is to its left as you come in.
fn chair(m: &mut Mesh, piece: &Piece) {
    let Area { from, to } = piece.floor;
    for x in [from.x + 0.04, to.x - 0.04] {
        for z in [from.y + 0.04, to.y - 0.04] {
            let foot = vec3(x, 0.0, z);
            let thin = vec3(0.02, 0.0, 0.02);
            m.block(foot - thin, foot + thin + Vec3::Y * 0.44, rgb(0x6f4a30));
        }
    }
    m.block(vec3(from.x, 0.44, from.y), vec3(to.x, 0.49, to.y), BLANKET);
    let back = vec3(to.x, piece.height, to.y - 0.01);
    m.block(vec3(to.x - 0.06, 0.49, from.y + 0.01), back, WOOD);
}

/// The signs over the bed. `sure` once Shut down has been clicked.
pub fn choices(
    m: &mut Mesh,
    signs: &mut Vec<Sign>,
    home: &Home,
    picked: Option<Choice>,
    sure: bool,
) {
    const DENSITY: f32 = 600.0;
    for choice in Choice::ALL {
        let quad = home.sign(choice);
        let (across, down) = (quad.across / 2.0, quad.down / 2.0);
        let mut board = |x: [f32; 2], y: [f32; 2], colour| {
            let at = |x: f32, y: f32| quad.centre + across * x + down * y;
            let corners = [
                at(x[0], y[0]),
                at(x[1], y[0]),
                at(x[1], y[1]),
                at(x[0], y[1]),
            ];
            m.polygon(&corners, Vec3::NEG_Y, colour);
        };
        let here = picked == Some(choice);
        let paper = if here { WHITE } else { CREAM };
        board([-1.04, 1.04], [-1.1, 1.1], FRAME);
        board([-1.0, 1.0], [-1.0, 1.0], paper);
        if here {
            board([-1.0, 1.0], [0.84, 1.0], HIGHLIGHT);
        }
        let (words, height) = match choice {
            Choice::Sleep => ("Sleep", 110),
            Choice::ShutDown if sure => ("Really shut down?", 82),
            Choice::ShutDown => ("Shut down", 110),
            Choice::GetUp => ("Get up", 110),
        };
        signs.push(Sign {
            text: Text::line(words, height, (quad.across.length() * DENSITY) as u16),
            centre: quad.centre - down * 0.08,
            before: 0.5,
            right: quad.across.normalize() / DENSITY,
            down: quad.down.normalize() / DENSITY,
            paper,
            ink: INK,
            marker: paper,
        });
    }
}
