//! The cozy office: warm wood, flat colours, daylight, and lamps by night.

use super::{
    folder,
    gun::{Palette, number},
    home, lift,
    light::{self, Light, NIGHT_SKY, star},
    mesh::{Colour, Mesh, rgb},
    outdoors::outdoors,
    roof, servers,
};
use defenestrate_world::{
    cabinet::{DRAWER, Folder, TOP_DRAWER},
    ladder::Dial,
    room::{Area, CABINET, HEIGHT, Look, Place, Quad, Room, beams},
    workspace::Workspace,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

pub const HIGHLIGHT: Colour = rgb(0xff7a3d);
pub const FRAME: Colour = rgb(0x8a5636);
pub const CREAM: Colour = rgb(0xfbf0dc);
pub const INK: Colour = rgb(0x4a3324);
pub const FADED: Colour = rgb(0x5d5d60);
pub const WHITE: Colour = rgb(0xffffff);
const SKIRTING: Colour = rgb(0x8f5d3e);

/// The shapes of a room.
#[derive(Default)]
pub struct Shapes {
    /// What its lamps light.
    pub inside: Mesh,
    /// What they do not: their own bulbs.
    pub shining: Mesh,
    /// The outdoors: all of it in the home room, and elsewhere a picture of it on the
    /// wall. Draw it first, as the panes of the open window are see-through.
    pub view: Mesh,
}

/// Everything in a room that stays put.
pub fn room(room: &Room, light: Light) -> Shapes {
    if room.is_roof() {
        return roof::roof(light);
    }
    if let Some(hall) = &room.hall {
        return servers::room(room, hall, light);
    }
    let Shapes {
        inside: mut m,
        shining: mut shines,
        mut view,
    } = Shapes::default();
    let up = room.lift_up();
    let down = room.lift.map(|lift| lift.place);
    let arch = room.home.as_ref().map(|home| home.arch);
    let [front, left, right, back] = room.walls();
    let open = room.home.is_some().then_some(room.outside);
    if let Some(window) = &open {
        outdoors(&mut view, window, light);
    }
    wall(&mut m, &front, 0xe6c294, down);
    wall(&mut m, &left, 0xd8ad80, None);
    wall(&mut m, &right, 0xefd2a9, open);
    wall(&mut m, &back, 0xdbb285, arch.or(up));
    floor(&mut m, &room.floor);
    ceiling(&mut m, &room.floor);
    if let Some(home) = &room.home {
        home::home(&mut m, &mut shines, home, up, light);
        roof::hatch_edge(&mut m);
    }
    match room.id.workspace() {
        Some(workspace) => {
            let palette = Palette::of(workspace);
            for wall in room.walls() {
                painted_skirting(&mut m, &wall, palette.middle);
            }
            numbered_rug(&mut m, workspace, &palette);
        }
        None => rug(&mut m),
    }
    for (place, goes_up) in [(down, false), (up, true)] {
        if let Some(place) = place {
            lift::car(&mut m, &place, goes_up);
        }
    }
    for door in room.doors.iter().filter(|door| !door.lift) {
        self::door(&mut m, &door.place, rgb(0x4f8576));
    }
    for portal in &room.portals {
        self::portal(&mut m, &portal.place, portal.broken);
    }
    if open.is_some() {
        home::open_window(&mut m, &room.outside, light);
    } else {
        outside(&mut m, &mut view, &room.outside, light);
    }
    clock(&mut m, &room.clock());
    if let Some(at) = room.cabinet {
        cabinet(&mut m, at);
    }
    if let Some(copier) = room.copier() {
        folder::copier(&mut m, &copier);
    }

    // What is see-through last, and the lowest first: the light on the floor.
    if light.night < 1.0 {
        sunlight(&mut m, room, light);
    }
    light::lamps(&mut m, &mut shines, room, light);
    Shapes {
        inside: m,
        shining: shines,
        view,
    }
}

fn sunlight(m: &mut Mesh, room: &Room, light: Light) {
    let sun = room.outside;
    let inwards = sun.normal();
    let across = sun.right() * sun.size.x / 2.0;
    let foot = vec3(sun.centre.x, 0.006, sun.centre.z);
    let drift = vec3(0.0, 0.0, 1.0);
    m.polygon(
        &[
            foot + inwards * 1.6 - across,
            foot + inwards * 1.6 + across,
            foot + inwards * 4.6 + across + drift,
            foot + inwards * 4.6 - across + drift,
        ],
        Vec3::Y,
        Colour(0xffe9b0, 0.28 * (1.0 - light.night)),
    );
}

/// A wall, which may have a hole for a lift, an arch or a window.
pub fn wall(m: &mut Mesh, wall: &Place, colour: u32, hole: Option<Place>) {
    let width = wall.size.x;
    // Where the hole starts and ends, as shares of the width.
    let (from, to) = hole.map_or((1.0, 1.0), |hole| {
        let at = (hole.centre - wall.centre).dot(wall.right()) / width + 0.5;
        let half = hole.size.x / width / 2.0;
        (at - half, at + half)
    });
    if let Some(hole) = hole {
        let level = |y: f32| 1.0 - y / HEIGHT;
        let top = level(hole.centre.y + hole.size.y / 2.0);
        m.rect(wall, vec2(from, 0.0), vec2(to, top), rgb(colour));
        let sill = hole.centre.y - hole.size.y / 2.0;
        if sill > 0.01 {
            m.rect(wall, vec2(from, level(sill)), vec2(to, 1.0), rgb(colour));
            skirting(m, wall, from, to);
        }
    }
    for (from, to) in [(0.0, from), (to, 1.0)] {
        if from < to {
            skirting(m, wall, from, to);
            m.rect(wall, vec2(from, 0.0), vec2(to, 1.0), rgb(colour));
        }
    }
    if hole.is_some_and(|hole| hole.size.x > width / 4.0) {
        // It would show in the arch.
        return;
    }
    // One big facet of lighter paint.
    m.on(
        &wall.raised(0.003),
        &[
            vec2(0.58, 0.0),
            vec2(1.0, 0.0),
            vec2(1.0, 1.0),
            vec2(0.74, 1.0),
        ],
        Colour(0xffffff, 0.08),
    );
}

/// Along the foot of a wall, between these shares of its width.
fn skirting(m: &mut Mesh, wall: &Place, from: f32, to: f32) {
    skirting_board(m, wall, from, to, 0.02, SKIRTING);
}

/// A workspace's own, all along a wall and over the usual one.
fn painted_skirting(m: &mut Mesh, wall: &Place, colour: Colour) {
    skirting_board(m, wall, 0.0, 1.0, 0.024, colour);
}

fn skirting_board(m: &mut Mesh, wall: &Place, from: f32, to: f32, depth: f32, colour: Colour) {
    let board = Place {
        centre: wall.point(vec2((from + to) / 2.0, 1.0)) + Vec3::Y * 0.07,
        size: vec2((to - from) * wall.size.x, 0.1 + depth * 2.0),
        ..*wall
    };
    m.slab(&board, depth, colour);
}

pub fn floor(m: &mut Mesh, floor: &Area) {
    const BOARDS: [u32; 5] = [0xb67b51, 0xa96f47, 0xbd845a, 0xb0754c, 0xa56b44];
    const WIDTH: f32 = 0.44;
    // Laid from the left wall of the room, wherever this part of it starts.
    for i in 0..23 {
        let x = -5.0 + i as f32 * WIDTH;
        let (from, to) = (x.max(floor.from.x), (x + WIDTH).min(floor.to.x));
        if from < to {
            let colour = rgb(BOARDS[i * 7 % 5]);
            m.flat(
                vec2(from, floor.from.y),
                vec2(to, floor.to.y),
                0.0,
                true,
                colour,
            );
        }
    }
}

pub fn ceiling(m: &mut Mesh, over: &Area) {
    m.flat(over.from, over.to, HEIGHT, false, rgb(0xfff3df));
    for z in beams(over) {
        let beam = Place {
            centre: vec3(over.middle().x, HEIGHT - 0.07, z),
            angle: 0.0,
            size: vec2(over.size().x, 0.14),
        };
        m.cuboid(&beam, 0.18, rgb(0xd8bb93));
    }
}

fn rug(m: &mut Mesh) {
    for (i, (size, colour)) in [
        (1.0, 0x3f7264),
        (0.72, 0xf0dcb4),
        (0.64, 0xc4523a),
        (0.38, 0xf0dcb4),
    ]
    .into_iter()
    .enumerate()
    {
        let centre = vec3(-0.6, 0.01 + i as f32 * 0.004, 0.9);
        m.floor_ellipse(centre, vec2(2.1, 1.5) * size, rgb(colour));
    }
}

/// With the workspace's number woven in, to be read as you come in.
fn numbered_rug(m: &mut Mesh, workspace: Workspace, palette: &Palette) {
    let layer = |i: i32| vec3(0.0, 0.01 + i as f32 * 0.004, 0.4);
    for (i, (size, colour)) in [
        (1.0, palette.deep),
        (0.9, CREAM),
        (0.84, palette.middle),
        (0.5, CREAM),
    ]
    .into_iter()
    .enumerate()
    {
        m.floor_ellipse(layer(i as i32), vec2(2.2, 1.6) * size, colour);
    }
    let on = Quad {
        centre: layer(4),
        across: Vec3::X,
        down: Vec3::Z,
    };
    number(m, &on, workspace.number(), palette.deep);
}

pub fn door(m: &mut Mesh, place: &Place, colour: Colour) {
    // Clear of the skirting board, which runs on behind it.
    let leaf = place.raised(0.035);
    m.fill(&leaf, colour);
    m.on(
        &leaf.raised(0.004),
        &[Vec2::ZERO, vec2(0.9, 0.0), vec2(0.15, 1.0), vec2(0.0, 1.0)],
        Colour(0xffffff, 0.1),
    );
    // Posts and a lintel: a frame without the bar you would trip over.
    let (w, h) = (place.size.x, place.size.y);
    for (x, y, size) in [
        (-(w / 2.0 + 0.05), 0.0, vec2(0.1, h)),
        (w / 2.0 + 0.05, 0.0, vec2(0.1, h)),
        (0.0, h / 2.0 + 0.05, vec2(w + 0.2, 0.1)),
    ] {
        let bar = Place {
            centre: place.centre + place.right() * x + Vec3::Y * y,
            size,
            ..*place
        };
        m.slab(&bar, 0.07, CREAM);
    }
    let knob = Place {
        centre: leaf.point(vec2(0.86, 0.52)),
        size: vec2(0.09, 0.09),
        ..leaf
    };
    m.slab(&knob, 0.07, rgb(0xf4c04e));
}

pub fn portal(m: &mut Mesh, place: &Place, broken: bool) {
    let middle = vec2(0.5, 0.5);
    let rings: &[(f32, u32)] = if broken {
        &[(1.0, 0xb9ae9c), (0.86, 0x26262b)]
    } else {
        &[
            (1.0, 0xfbf0dc),
            (0.86, 0x0b3f86),
            (0.72, 0x0a6aa8),
            (0.58, 0x18bcc0),
            (0.42, 0x5fe9d5),
            (0.22, 0xeafffb),
        ]
    };
    for (i, (size, colour)) in rings.iter().enumerate() {
        let layer = place.raised(0.02 + i as f32 * 0.006);
        m.ellipse(&layer, middle, Vec2::splat(*size), rgb(*colour));
    }
    if broken {
        for (y, tilt, colour) in [
            (0.3, 0.08, 0xa07d53),
            (0.52, -0.1, 0x8b6b45),
            (0.72, 0.06, 0x96744c),
        ] {
            m.on(
                &place.raised(0.05),
                &[
                    vec2(0.02, y - tilt),
                    vec2(0.98, y + tilt),
                    vec2(0.98, y + tilt + 0.1),
                    vec2(0.02, y - tilt + 0.1),
                ],
                rgb(colour),
            );
        }
    }
}

/// The view painted on the wall, and the frame around it.
pub fn outside(frame: &mut Mesh, m: &mut Mesh, place: &Place, light: Light) {
    let layer = |i: i32| place.raised(0.01 + i as f32 * 0.005);
    let (high, low) = (
        light.sky(0x8fcdea, NIGHT_SKY[1]),
        light.sky(0xb4deee, NIGHT_SKY[0]),
    );
    m.fill(&layer(0), high);
    m.rect(&layer(1), vec2(0.0, 0.35), Vec2::ONE, low);
    if light.night > 0.0 {
        for (x, y) in [
            (0.07, 0.2),
            (0.17, 0.09),
            (0.26, 0.28),
            (0.36, 0.13),
            (0.44, 0.24),
            (0.56, 0.08),
            (0.86, 0.1),
            (0.93, 0.27),
        ] {
            let size = vec2(0.008, 0.008 * place.size.x / place.size.y);
            m.ellipse(&layer(2), vec2(x, y), size, star(high, light));
        }
    }
    let sun = vec2(0.13, 0.13 * place.size.x / place.size.y);
    let disc = |at: Vec2| layer(2).point(vec2(0.7, 0.24) + at * vec2(0.5, -0.5) * sun);
    light::sun(m, disc, place.normal(), 0.002, high, light);
    let from = m.vertices.len();
    m.on(
        &layer(2),
        &[
            vec2(0.0, 0.62),
            vec2(0.32, 0.46),
            vec2(1.0, 0.8),
            vec2(1.0, 1.0),
            vec2(0.0, 1.0),
        ],
        rgb(0x84bb72),
    );
    m.on(
        &layer(3),
        &[vec2(0.2, 1.0), vec2(1.0, 0.56), vec2(1.0, 1.0)],
        rgb(0x5f9e63),
    );
    light.darken(m, from);
    // Its halves open when something flies out, so they are not part of the room.
    frame.frame(place, 0.09, 0.08, CREAM);
}

/// Between a window's four panes.
pub fn crossbars(m: &mut Mesh, place: &Place) {
    let bar = |size| Place { size, ..*place };
    m.slab(&bar(vec2(0.06, place.size.y)), 0.05, CREAM);
    m.slab(&bar(vec2(place.size.x, 0.06)), 0.05, CREAM);
}

/// How far the clock's dial is off the wall, and each layer on it.
const DIAL: f32 = 0.025;
const LAYER: f32 = 0.004;

/// The clock on the wall, without its hands.
pub fn clock(m: &mut Mesh, place: &Place) {
    let middle = Vec2::splat(0.5);
    let edge = |i: usize| Vec2::from_angle(i as f32 / 28.0 * TAU);
    for (a, b) in (0..28).map(|i| (edge(i), edge(i + 1))) {
        let (from, to) = (place.point(middle + a / 2.0), place.point(middle + b / 2.0));
        let out = place.normal() * DIAL;
        let normal = ((from + to) / 2.0 - place.centre).normalize();
        m.polygon(&[from, to, to + out, from + out], normal, FRAME);
    }
    m.ellipse(&place.raised(DIAL), middle, Vec2::ONE, FRAME);
    m.ellipse(
        &place.raised(DIAL + LAYER),
        middle,
        Vec2::splat(0.86),
        CREAM,
    );
    for i in 0..12 {
        let (from, wide) = if i % 3 == 0 {
            (0.6, 0.09)
        } else {
            (0.68, 0.055)
        };
        hand(m, place, 2.0, i as f32 / 12.0, [from, 0.78], wide, INK);
    }
}

/// Its hands. They move, so they are not part of
/// the room.
pub fn hands(m: &mut Mesh, room: &Room, dial: Dial) {
    let place = room.clock();
    hand(m, &place, 3.0, dial.hour, [-0.12, 0.48], 0.15, INK);
    hand(m, &place, 4.0, dial.minute, [-0.12, 0.72], 0.09, INK);
    let hub = place.raised(DIAL + 5.0 * LAYER);
    m.ellipse(&hub, Vec2::splat(0.5), Vec2::splat(0.09), OUT);
}

/// A bar on the dial, this many turns clockwise from the top. It reaches from one
/// distance to another, as shares of the clock's radius, as is its width.
fn hand(
    m: &mut Mesh,
    place: &Place,
    layer: f32,
    turns: f32,
    [from, to]: [f32; 2],
    wide: f32,
    colour: Colour,
) {
    let up = Vec2::from_angle(turns.fract() * TAU - FRAC_PI_2);
    let side = up.perp() * wide / 2.0;
    let corners = [
        up * from - side,
        up * to - side,
        up * to + side,
        up * from + side,
    ];
    let corners = corners.map(|at| Vec2::splat(0.5) + at / 2.0);
    m.on(&place.raised(DIAL + layer * LAYER), &corners, colour);
}

/// A folder's colour: card, then tab.
pub fn folder_colours(look: Look) -> (Colour, Colour) {
    match look {
        Look::Plain => (rgb(0xe2c583), rgb(0xf6e6bd)),
        Look::Link => (rgb(0x7ccfc0), rgb(0xc4fff4)),
        Look::Broken => (rgb(0x8e8e90), rgb(0xc3c3c5)),
    }
}

/// A file that you have with you has a card in its place.
pub const OUT: Colour = rgb(0xc4523a);
const OUT_CARD: Colour = rgb(0xe58a72);

/// The top drawer, `out` metres open and full of folders. Of some there `is_out`
/// the file.
pub fn open_drawer(
    m: &mut Mesh,
    room: &Room,
    folders: &[Folder],
    picked: Option<usize>,
    out: f32,
    is_out: impl Fn(usize) -> bool,
) {
    let Some(front) = room.cabinet_front() else {
        return;
    };
    let middle = front.centre + front.normal() * out / 2.0;
    let mid = vec3(middle.x, TOP_DRAWER, middle.z);
    let width = CABINET.x - 0.1;
    for side in [-1.0, 1.0] {
        let wall = Place {
            centre: mid + front.right() * side * (width / 2.0 - 0.01),
            angle: front.angle + FRAC_PI_2,
            size: vec2(out, DRAWER - 0.05),
        };
        m.cuboid(&wall, 0.02, rgb(0xa8432f));
    }
    // The floor's top is just above the ends of the walls and the folders, and
    // its sides are inside the walls, so that no two faces are level.
    let floor = Place {
        centre: mid - Vec3::Y * (DRAWER / 2.0 - 0.02),
        size: vec2(width - 0.02, 0.02),
        ..front
    };
    m.cuboid(&floor, out, rgb(0x7d3022));
    let face = Place {
        centre: vec3(front.centre.x, TOP_DRAWER, front.centre.z),
        size: vec2(width, DRAWER),
        ..front
    };
    // The dark hole it came out of, and its own front.
    m.fill(&face.raised(0.005), rgb(0x3b1a13));
    drawer_front(m, &face.raised(out));

    for folder in folders {
        let look = room.files[folder.file].look;
        let (card, tab) = if is_out(folder.file) {
            (OUT_CARD, OUT)
        } else {
            folder_colours(look)
        };
        let lift = |place: &Place| Place {
            centre: place.centre + Vec3::Y * lifted(picked == Some(folder.file)),
            ..*place
        };
        m.fill(&lift(&folder.card), card);
        m.fill(&lift(&folder.tab), tab);
        if look == Look::Link && !is_out(folder.file) {
            // The dashed edge that says it leads elsewhere.
            for i in 0..8 {
                let x = i as f32 / 8.0;
                let edge = lift(&folder.tab).raised(0.002);
                m.rect(&edge, vec2(x, 0.0), vec2(x + 0.07, 0.09), rgb(0x0a8f80));
            }
        }
    }
}

/// The top drawer while it is shut. It is not part of the room, since that stays
/// put.
pub fn shut_drawer(m: &mut Mesh, room: &Room) {
    let Some(front) = room.cabinet_front() else {
        return;
    };
    let face = Place {
        centre: vec3(front.centre.x, TOP_DRAWER, front.centre.z),
        size: vec2(CABINET.x - 0.1, DRAWER),
        ..front
    };
    drawer_front(m, &face);
}

/// A drawer's front, standing out from `face`, and its handle.
fn drawer_front(m: &mut Mesh, face: &Place) {
    m.slab(face, 0.025, rgb(0xd9694f));
    let handle = Place {
        size: vec2(0.34, 0.07),
        ..face.raised(0.025)
    };
    m.slab(&handle, 0.04, rgb(0xf8dfae));
}

/// How far a folder rises when you point at it.
pub fn lifted(picked: bool) -> f32 {
    if picked { 0.035 } else { 0.0 }
}

/// The cabinet without its top drawer, which moves.
fn cabinet(m: &mut Mesh, at: Vec3) {
    let body = Place {
        centre: at + Vec3::Y * CABINET.y / 2.0,
        angle: 0.0,
        size: vec2(CABINET.x, CABINET.y),
    };
    m.cuboid(&body, CABINET.z, rgb(0xc4523a));
    for i in 1..3 {
        let drawer = Place {
            centre: body.centre
                + body.normal() * CABINET.z / 2.0
                + Vec3::Y * (0.49 - i as f32 * 0.485),
            size: vec2(CABINET.x - 0.1, 0.43),
            ..body
        };
        drawer_front(m, &drawer);
    }

    // A plant on top.
    let top = at + Vec3::Y * CABINET.y;
    let pot = Place {
        centre: top + Vec3::Y * 0.12,
        size: vec2(0.26, 0.24),
        ..body
    };
    m.cuboid(&pot, 0.26, rgb(0xb4654a));
    for i in 0..9 {
        let turn = i as f32 * 2.4;
        let out = vec3(turn.cos(), 0.0, turn.sin());
        let side = vec3(-out.z, 0.0, out.x) * 0.08;
        let base = top + Vec3::Y * 0.22;
        let lift = 0.34 + (i % 3) as f32 * 0.11;
        let middle = base + out * 0.13 + Vec3::Y * lift * 0.6;
        let tip = base + out * 0.3 + Vec3::Y * lift;
        let colours = [0x3f8a55, 0x5fac6b, 0x4c9a5f];
        let normal = (out + Vec3::Y).normalize();
        m.polygon(
            &[base, middle - side, tip, middle + side],
            normal,
            rgb(colours[i % 3]),
        );
    }
}
