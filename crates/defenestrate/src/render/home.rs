//! The home room's own things: its foyer and front door, and the furniture.

use super::{
    Sign,
    cozy::{self, CREAM, FRAME, HIGHLIGHT, INK, WHITE},
    gun::{Palette, gun, number},
    light::{Light, NIGHT_SKY},
    mesh::{Colour, Mesh, rgb},
    porch::key as draw_key,
    text::Text,
};
use defenestrate_world::{
    gun::{Grip, Gun},
    home::{BEZEL, Choice, DESKTOP, Home, Kind, Piece, Rack, Screen},
    lens::DRESSER,
    porch::Key,
    room::{Area, Place, Quad},
    workspace::Workspace,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::FRAC_PI_2;

pub const RED: Colour = rgb(0xa63d2f);
const WOOD: Colour = rgb(0x8a5636);
const LINEN: Colour = rgb(0xfbf0dc);
const BLANKET: Colour = rgb(0x3f7264);
const BRASS: Colour = rgb(0xf4c04e);

/// Everything beyond the four walls of the room, and what stands in it. The bulbs
/// of its lamps go to what `shines`.
pub fn home(m: &mut Mesh, shines: &mut Mesh, home: &Home, way_up: Option<Place>, light: Light) {
    foyer(m, home, way_up);
    front_door(m, &home.front_door, light);
    hook(m, &home.key);
    super::servers::steel_door(m, &home.servers);
    bedside_rug(m, &home.bed().floor);
    for piece in &home.furniture {
        match piece.kind {
            Kind::Bed => bed(m, piece),
            Kind::Nightstand => nightstand(m, shines, piece, light),
            Kind::Dresser => dresser(m, piece),
            Kind::Desk => desk(m, shines, piece, light),
            Kind::Chair => chair(m, piece),
            Kind::Steps => steps(m, piece),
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

fn front_door(m: &mut Mesh, place: &Place, light: Light) {
    cozy::door(m, place, RED);
    let leaf = place.raised(0.04);
    fanlight(m, &leaf, light.sky(0xbfe4f2, NIGHT_SKY[0]), RED);
    m.rect(
        &leaf.raised(0.004),
        vec2(0.36, 0.62),
        vec2(0.64, 0.655),
        BRASS,
    );
}

/// The front door from outside, without what is on its knob side.
pub fn front_door_leaf(m: &mut Mesh, leaf: &Place, glass: Colour) {
    m.fill(leaf, RED);
    let gleam = [Vec2::ZERO, vec2(0.9, 0.0), vec2(0.15, 1.0), vec2(0.0, 1.0)];
    m.on(&leaf.raised(0.002), &gleam, Colour(0xffffff, 0.1));
    fanlight(m, &leaf.raised(0.004), glass, RED);
    m.rect(
        &leaf.raised(0.006),
        vec2(0.36, 0.62),
        vec2(0.64, 0.655),
        BRASS,
    );
}

/// The window in the front door.
pub fn fanlight(m: &mut Mesh, leaf: &Place, glass: Colour, bars: Colour) {
    let light = [
        vec2(0.12, 0.27),
        vec2(0.12, 0.17),
        vec2(0.25, 0.09),
        vec2(0.5, 0.05),
        vec2(0.75, 0.09),
        vec2(0.88, 0.17),
        vec2(0.88, 0.27),
    ];
    m.on(leaf, &light, glass);
    let bar = leaf.raised(0.004);
    m.rect(&bar, vec2(0.485, 0.05), vec2(0.515, 0.27), bars);
}

/// Where the key hangs. It is blank until you type.
fn hook(m: &mut Mesh, place: &Place) {
    const SCALE: f32 = 0.7;
    let top = place.point(vec2(0.5, 0.0));
    let board = Place {
        centre: top - Vec3::Y * 0.05,
        size: vec2(place.size.x, 0.1),
        ..*place
    };
    m.slab(&board, 0.03, WOOD);
    let bow = top - Vec3::Y * 0.2 + place.normal() * 0.06;
    let key = Key {
        bow,
        tip: Vec3::NEG_Y,
        up: place.right(),
    };
    draw_key(m, &key, SCALE, 0);
    // Through the hole in its bow.
    let hang = bow + Vec3::Y * 0.045;
    let wall = hang - place.normal() * 0.05;
    m.bar(wall, hang + place.normal() * 0.03, 0.022, rgb(0x5d5d60));
    let end = hang + place.normal() * 0.03;
    m.bar(end, end + Vec3::Y * 0.04, 0.022, rgb(0x5d5d60));
}

/// The board that the workspaces' guns hang on.
pub fn rack(m: &mut Mesh, rack: &Rack) {
    let board = rack.board;
    let edge = Place {
        size: board.size + 0.08,
        ..board
    };
    m.slab(&edge, 0.03, rgb(0x6f4427));
    m.slab(&board.raised(0.03), 0.012, rgb(0xc99a68));
}

/// One row of it: the number, the gun or the shape it left, and a lit pane for
/// each window.
pub fn rack_row(m: &mut Mesh, rack: &Rack, workspace: Workspace, taken: bool, windows: usize) {
    const LIT: Colour = rgb(0xffe48a);
    let row = rack.row(workspace);
    let part = |x: f32, y: f32, size: Vec2| Place {
        centre: row.point(vec2(x, y)),
        size,
        ..row
    };
    // A groove under it.
    m.fill(&part(0.5, 1.0, vec2(row.size.x, 0.008)), rgb(0x9b6c40));
    let plate = part(0.09, 0.5, vec2(0.17, 0.17));
    m.fill(&plate, Palette::of(workspace).middle);
    let digit = plate.raised(0.003).quad();
    let digit = Quad {
        down: digit.down * 0.7,
        ..digit
    };
    number(m, &digit, workspace.number(), CREAM);

    let hangs = rack.gun(workspace);
    if taken {
        gun_shape(m, &row, &hangs);
    } else {
        gun(m, &Grip::lying(&hangs), Gun::Workspace(workspace), false);
    }
    for i in 0..windows.min(10) {
        let (x, y) = (i % 5, i / 5);
        // One line in the middle, or two.
        let y = if windows > 5 {
            0.32 + 0.36 * y as f32
        } else {
            0.5
        };
        let pane = part(0.665 + 0.069 * x as f32, y, vec2(0.074, 0.06));
        m.slab(&pane, 0.004, FRAME);
        let glass = Place {
            size: pane.size - 0.012,
            ..pane
        };
        m.fill(&glass.raised(0.006), LIT);
    }
}

/// Where a gun hung, in darker wood, and the pegs it hung on.
fn gun_shape(m: &mut Mesh, row: &Place, hangs: &Quad) {
    let grip = Grip::lying(hangs);
    let flat = |own: Vec3| {
        let at = grip.point(own);
        at - row.normal() * ((at - row.centre).dot(row.normal()) - 0.002)
    };
    // In the gun's own terms: along it, and up.
    for (from, to) in [
        (vec2(-0.02, -0.02), vec2(0.08, 0.03)),
        (vec2(-0.01, -0.075), vec2(0.022, -0.02)),
        (vec2(0.08, -0.009), vec2(0.175, 0.023)),
        (vec2(0.0, 0.03), vec2(0.008, 0.072)),
    ] {
        let corners = [from, vec2(to.x, from.y), to, vec2(from.x, to.y)];
        let corners = corners.map(|at| flat(vec3(0.0, at.y, at.x)));
        m.polygon(&corners, row.normal(), rgb(0x6a4526));
    }
    for along in [0.01, 0.1] {
        let foot = flat(vec3(0.0, 0.0, along));
        m.bar(foot, foot + row.normal() * 0.06, 0.02, INK);
    }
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

fn nightstand(m: &mut Mesh, shines: &mut Mesh, piece: &Piece, light: Light) {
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
    let bulb = light.bulb(rgb(0xffe3a0));
    shines.block(shade - wide, shade + wide + tall, bulb);
}

/// Against the left-hand wall, like the desk.
fn dresser(m: &mut Mesh, piece: &Piece) {
    let Area { from, to } = piece.floor;
    let top = DRESSER;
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
        centre: vec3(from.x + 0.09, top + 0.185, from.y + 1.39),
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

/// Without the monitors, which come and go.
fn desk(m: &mut Mesh, shines: &mut Mesh, piece: &Piece, light: Light) {
    let Area { from, to } = piece.floor;
    let (back, top) = (from.x, piece.height);
    let under = top - 0.06;
    let at = |x: f32, y: f32, z: f32| vec3(back + x, y, z);
    for z in [from.y + 0.05, to.y - 0.05] {
        m.block(at(0.02, 0.0, z - 0.03), at(0.68, under, z + 0.03), WOOD);
    }
    let (a, b) = (to.y - 0.5, to.y - 0.14);
    m.block(at(0.03, 0.0, a), at(0.58, under, b), rgb(0x9a6139));
    for i in 0..3 {
        let drawer = Place {
            centre: at(0.581, 0.6 - i as f32 * 0.21, (a + b) / 2.0),
            angle: FRAC_PI_2,
            size: vec2(0.32, 0.18),
        };
        m.slab(&drawer, 0.008, rgb(0xa86f45));
        let pull = drawer.raised(0.012);
        m.rect(&pull, vec2(0.38, 0.42), vec2(0.62, 0.58), rgb(0xf0d9a8));
    }
    let surface = vec3(to.x, top, to.y);
    m.block(at(0.0, under, from.y), surface, rgb(0xb0754c));

    // The lamp hangs on the wall, clear of any monitor.
    const LAMP: Colour = rgb(0xc4523a);
    let z = piece.floor.middle().y;
    m.block(vec3(-5.0, 2.3, z - 0.07), vec3(-4.97, 2.5, z + 0.07), LAMP);
    m.block(
        vec3(-4.97, 2.44, z - 0.02),
        vec3(-4.66, 2.48, z + 0.02),
        LAMP,
    );
    let shade = [vec3(-4.78, 2.26, z - 0.17), vec3(-4.54, 2.44, z + 0.17)];
    m.block(shade[0], shade[1], rgb(0xd9694f));
    let bulb = [vec3(-4.76, 2.25, z - 0.15), vec3(-4.56, 2.262, z + 0.15)];
    shines.block(bulb[0], bulb[1], light.bulb(rgb(0xffe3a0)));
}

/// Little windows, with a sill and a wooden foot, and what you type on. Nothing
/// if there are none.
pub fn monitors(m: &mut Mesh, screens: impl Iterator<Item = Screen> + Clone) {
    const PLASTIC: Colour = rgb(0xe3dac4);
    let Some(first) = screens.clone().next() else {
        return;
    };
    for Screen { place, upper } in screens.clone() {
        let cased = place.size + 2.0 * BEZEL;
        let back = Place {
            size: cased,
            ..place.raised(-0.045)
        };
        // Clear of the glass, or that would not show.
        m.slab(&back, 0.043, rgb(0xd8cfb8));
        m.frame(&place.raised(-0.012), BEZEL, 0.024, CREAM);
        let mut sill = place.raised(0.012);
        sill.centre.y -= cased.y / 2.0 + 0.008;
        sill.size = vec2(cased.x + 0.03, 0.018);
        m.cuboid(&sill, 0.06, CREAM);
        if upper {
            continue;
        }
        let mut pole = place.raised(-0.055);
        pole.size = vec2(0.05, pole.centre.y - DESKTOP);
        pole.centre.y = DESKTOP + pole.size.y / 2.0;
        m.slab(&pole, 0.025, WOOD);
        let mut foot = place.raised(-0.03);
        foot.centre.y = DESKTOP + 0.01;
        foot.size = vec2((place.size.x * 0.6).min(0.26), 0.02);
        m.cuboid(&foot, 0.2, WOOD);
    }

    // The upper row has two poles behind it.
    let middle = desk_middle(&first, screens.clone());
    let highest = screens.filter(|screen| screen.upper);
    let highest = highest.map(|screen| screen.place.centre.y);
    if let Some(top) = highest.reduce(f32::max) {
        for aside in [-0.3, 0.3] {
            let foot = vec3(-4.95, DESKTOP, middle + aside);
            m.bar(foot, foot.with_y(top), 0.035, WOOD);
        }
        let (a, b) = (vec2(-4.96, middle - 0.42), vec2(-4.72, middle + 0.42));
        m.block(
            vec3(a.x, DESKTOP, a.y),
            vec3(b.x, DESKTOP + 0.02, b.y),
            WOOD,
        );
    }

    let at = |x: f32, y: f32, z: f32| vec3(-4.98 + x, DESKTOP + y, middle + z);
    m.block(at(0.58, 0.0, -0.21), at(0.7, 0.025, 0.21), PLASTIC);
    m.block(at(0.6, 0.0, -0.36), at(0.68, 0.03, -0.3), PLASTIC);
}

/// The outer edges of a row are as far from the middle of the desk.
fn desk_middle(first: &Screen, screens: impl Iterator<Item = Screen>) -> f32 {
    let edge =
        |screen: &Screen, side: f32| screen.place.centre.z - side * screen.place.size.x / 2.0;
    let last = screens.take_while(|screen| !screen.upper).last();
    let last = last.unwrap_or(*first);
    (edge(first, -1.0) + edge(&last, 1.0)) / 2.0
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

/// Up to the window.
fn steps(m: &mut Mesh, piece: &Piece) {
    const CARPET: Colour = rgb(0xc4523a);
    let Area { from, to } = piece.floor;
    let middle = (from.x + to.x) / 2.0;
    for (x, top, wood) in [
        ([from.x, middle], piece.height / 2.0, 0xb0754c),
        ([middle, to.x], piece.height, 0x9a6139),
    ] {
        m.block(vec3(x[0], 0.0, from.y), vec3(x[1], top, to.y), rgb(wood));
        let (a, b) = (
            vec2(x[0] + 0.02, from.y + 0.15),
            vec2(x[1] - 0.02, to.y - 0.15),
        );
        m.flat(a, b, top + 0.005, true, CARPET);
    }
}

/// Where the sign over the window says that you can shut down there.
pub fn window_label(window: &Place) -> Place {
    let mut label = window.raised(0.055);
    label.centre.y = 2.925;
    label.centre += window.right() * 0.13;
    label
}

/// And the one under the button, clear of its cover.
pub fn button_label(button: &Place) -> Place {
    let mut label = button.raised(0.03);
    label.centre.y -= 0.52;
    label
}

/// The same for the key.
pub fn key_label(key: &Place) -> Place {
    let mut label = key.raised(0.03);
    label.centre.y -= 0.57;
    label
}

/// The home room's window, wide open: frame, sashes, curtains and sign.
pub fn open_window(m: &mut Mesh, window: &Place, light: Light) {
    const DEEP: f32 = 0.12;
    let (right, out) = (window.right(), -window.normal());
    let (w, h) = (window.size.x, window.size.y);
    m.frame(window, 0.09, 0.08, CREAM);
    // The thickness of the wall.
    for (x, y, size) in [
        (0.0, h / 2.0 + 0.02, vec2(w + 0.08, 0.04)),
        (-(w / 2.0 + 0.02), 0.0, vec2(0.04, h)),
        (w / 2.0 + 0.02, 0.0, vec2(0.04, h)),
    ] {
        let side = Place {
            centre: window.centre + right * x + Vec3::Y * y + out * DEEP / 2.0,
            size,
            ..*window
        };
        m.cuboid(&side, DEEP, CREAM);
    }
    let sill = Place {
        centre: window.centre - Vec3::Y * (h / 2.0 + 0.04),
        size: vec2(w + 0.24, 0.08),
        ..*window
    };
    m.cuboid(&sill, 0.28, CREAM);

    let rod = Place {
        centre: window.centre + Vec3::Y * (h / 2.0 + 0.055) - out * 0.13,
        size: vec2(w + 0.8, 0.05),
        ..*window
    };
    m.cuboid(&rod, 0.05, WOOD);
    for side in [-1.0, 1.0] {
        for (i, colour) in [0xe08a5a, 0xd9794a, 0xe08a5a].into_iter().enumerate() {
            let along = side * (w / 2.0 + 0.06 + i as f32 * 0.1);
            // Each fold hangs a little farther out than the last.
            let fold = Place {
                centre: window.centre + right * along
                    - out * (0.13 + 0.02 * (i % 2) as f32)
                    - Vec3::Y * 0.1,
                size: vec2(0.11, h + 0.3),
                ..*window
            };
            m.fill(&fold, rgb(colour));
        }
    }

    // The board the sign is on, with someone going out head first.
    let board = Place {
        centre: window.centre.with_y(2.925),
        size: vec2(1.3, 0.24),
        ..*window
    };
    m.slab(&board, 0.04, FRAME);
    let paper = board.raised(0.043);
    m.rect(&paper, vec2(0.015, 0.08), vec2(0.985, 0.92), CREAM);
    let at = |x: f32, y: f32| board.raised(0.05).centre + right * (x - 0.43) + Vec3::Y * y;
    let corners = [
        at(-0.13, -0.08),
        at(-0.13, 0.08),
        at(0.0, 0.08),
        at(0.0, -0.08),
    ];
    for i in 0..4 {
        m.bar(corners[i], corners[(i + 1) % 4], 0.012, INK);
    }
    const FIGURE: Colour = rgb(0xd8402c);
    for (a, b) in [
        ((-0.03, 0.035), (0.06, -0.015)),
        ((-0.03, 0.035), (-0.1, 0.06)),
        ((-0.03, 0.035), (-0.09, 0.005)),
        ((0.05, -0.01), (0.1, 0.02)),
    ] {
        m.bar(at(a.0, a.1), at(b.0, b.1), 0.02, FIGURE);
    }
    let head = Place {
        centre: at(0.095, -0.05),
        size: Vec2::splat(0.045),
        ..*window
    };
    m.ellipse(&head.raised(0.01), Vec2::splat(0.5), Vec2::ONE, FIGURE);

    // The sashes, swung outwards. Last, for the glass.
    for side in [-1.0f32, 1.0] {
        const WIDE: f32 = 1.1;
        // To this far past straight out.
        let swung = side * 0.48;
        let along = out * swung.abs().cos() + right * swung.sin();
        let hinge = window.centre + right * side * (w / 2.0) + out * (DEEP + 0.05);
        let sash = Place {
            centre: hinge + along * WIDE / 2.0,
            angle: (-along.z).atan2(along.x),
            size: vec2(WIDE, h - 0.1),
        };
        for x in [-0.5, 0.0, 0.5] {
            let foot = sash.centre + along * x * WIDE;
            let half = Vec3::Y * sash.size.y / 2.0;
            m.bar(foot - half, foot + half, 0.06, CREAM);
        }
        for y in [-0.5, 0.0, 0.5] {
            let middle = sash.centre + Vec3::Y * y * sash.size.y;
            let half = along * (WIDE / 2.0 + 0.03);
            m.bar(middle - half, middle + half, 0.06, CREAM);
        }
        m.fill(&sash, GLASS.towards(rgb(NIGHT_SKY[0]), light.night));
    }
}

const GLASS: Colour = Colour(0xcfeaf5, 0.3);

/// The big red button. `cover` is how far it is open, from 0 to 1.
pub fn button(m: &mut Mesh, place: &Place, cover: f32, pressed: bool) {
    let middle = Vec2::splat(0.5);
    m.slab(place, 0.06, BRASS);
    let plate = place.raised(0.063);
    for i in 0..6 {
        for y in [0.02, 0.91] {
            let x = 0.02 + i as f32 / 6.0;
            let stripe = [
                vec2(x + 0.03, y),
                vec2(x + 0.11, y),
                vec2(x + 0.08, y + 0.07),
                vec2(x, y + 0.07),
            ];
            m.on(&plate, &stripe, rgb(0x33302c));
        }
    }
    m.ellipse(
        &plate.raised(0.003),
        middle,
        Vec2::splat(0.78),
        rgb(0x5d5d60),
    );
    let out = if pressed { 0.03 } else { 0.12 };
    for i in 0..8 {
        let layer = plate.raised(0.006 + out * i as f32 / 8.0);
        m.ellipse(&layer, middle, CAP, rgb(0x9c2a1c));
    }
    let top = plate.raised(0.006 + out);
    let red = if pressed { LIT } else { rgb(0xe23a26) };
    m.ellipse(&top, middle, CAP, red);
    let gleam = Colour(0xffffff, 0.35);
    m.ellipse(
        &top.raised(0.003),
        vec2(0.42, 0.38),
        vec2(0.24, 0.16),
        gleam,
    );

    // The cover hangs from a hinge along its top edge.
    let angle = cover * 1.95;
    let (normal, right) = (place.normal(), place.right());
    let down = normal * angle.sin() - Vec3::Y * angle.cos();
    let away = normal * angle.cos() + Vec3::Y * angle.sin();
    let hinge = place.point(vec2(0.5, 0.0)) + normal * 0.065;
    let at = |x: f32, y: f32, z: f32| {
        hinge + right * x * place.size.x * 0.48 + down * y * place.size.y + away * z * 0.22
    };
    const EDGE: Colour = rgb(0xf6fbfd);
    for x in [-1.0, 1.0] {
        let side = [
            at(x, 0.0, 0.0),
            at(x, 0.0, 1.0),
            at(x, 1.0, 1.0),
            at(x, 1.0, 0.0),
        ];
        for i in 0..4 {
            m.bar(side[i], side[(i + 1) % 4], 0.018, EDGE);
        }
    }
    for (y, z) in [(0.0, 1.0), (1.0, 1.0)] {
        m.bar(at(-1.0, y, z), at(1.0, y, z), 0.018, EDGE);
    }
    m.bar(
        at(-0.25, 1.03, 1.0),
        at(0.25, 1.03, 1.0),
        0.05,
        rgb(0xc4523a),
    );
    for x in [-1.0, 1.0] {
        let side = [
            at(x, 0.0, 0.0),
            at(x, 0.0, 1.0),
            at(x, 1.0, 1.0),
            at(x, 1.0, 0.0),
        ];
        m.polygon(&side, right, GLASS);
    }
    let face = [
        at(-1.0, 0.0, 1.0),
        at(1.0, 0.0, 1.0),
        at(1.0, 1.0, 1.0),
        at(-1.0, 1.0, 1.0),
    ];
    m.polygon(&face, away, GLASS);
}

const CAP: Vec2 = Vec2::splat(0.64);
const LIT: Colour = rgb(0xff6a3d);

/// The pressed button, still lit when the lights are out.
pub fn glow(m: &mut Mesh, place: &Place) {
    let top = place.raised(0.1);
    let middle = Vec2::splat(0.5);
    for i in 0..10 {
        let size = 2.6 - i as f32 * 0.2;
        m.ellipse(&top, middle, Vec2::splat(size), Colour(0xff5a2d, 0.05));
    }
    m.ellipse(&top, middle, CAP, LIT);
    m.ellipse(&top, middle, CAP * 0.6, Colour(0xffb27a, 0.5));
}

/// The signs over the bed.
pub fn choices(m: &mut Mesh, signs: &mut Vec<Sign>, home: &Home, picked: Option<Choice>) {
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
        let words = match choice {
            Choice::Sleep => "Sleep",
            Choice::GetUp => "Get up",
        };
        signs.push(Sign {
            text: Text::line(words, 110, (quad.across.length() * DENSITY) as u16),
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
