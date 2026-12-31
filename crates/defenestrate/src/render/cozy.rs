//! The cozy office: warm wood, flat colours, daylight.

use super::{
    lift,
    mesh::{Colour, Mesh, rgb},
};
use defenestrate_world::{
    cabinet::{DRAWER, Folder, REACH, TOP_DRAWER},
    room::{CABINET, HEIGHT, Look, Place, Room},
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, PI};

pub const HIGHLIGHT: Colour = rgb(0xff7a3d);
pub const FRAME: Colour = rgb(0x8a5636);
pub const CREAM: Colour = rgb(0xfbf0dc);
pub const INK: Colour = rgb(0x4a3324);
pub const FADED: Colour = rgb(0x5d5d60);
pub const WHITE: Colour = rgb(0xffffff);
const SKIRTING: Colour = rgb(0x8f5d3e);

/// Everything in a room that stays put.
pub fn room(room: &Room) -> Mesh {
    let mut m = Mesh::default();
    let half = room.size / 2.0;

    let up = room.lift_up();
    let down = room.lift.map(|lift| lift.place);
    walls(&mut m, half, down, up);
    floor(&mut m, half);
    ceiling(&mut m, half);
    rug(&mut m);
    for (place, goes_up) in [(down, false), (up, true)] {
        if let Some(place) = place {
            lift::car(&mut m, &place, goes_up);
        }
    }
    for door in room.doors.iter().filter(|door| !door.lift) {
        self::door(&mut m, &door.place);
    }
    for portal in &room.portals {
        self::portal(&mut m, &portal.place, portal.broken);
    }
    outside(&mut m, &room.outside);
    cabinet(&mut m, room);

    // Sunlight last: it is see-through, and lies over the floorboards.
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
        Colour(0xffe9b0, 0.28),
    );
    m
}

/// Four walls, with holes for lifts in the front and the back one.
fn walls(m: &mut Mesh, half: Vec2, front: Option<Place>, back: Option<Place>) {
    for (centre, angle, width, colour, hole) in [
        (vec3(0.0, 0.0, -half.y), 0.0, half.x * 2.0, 0xe6c294, front),
        (
            vec3(-half.x, 0.0, 0.0),
            FRAC_PI_2,
            half.y * 2.0,
            0xd8ad80,
            None,
        ),
        (
            vec3(half.x, 0.0, 0.0),
            -FRAC_PI_2,
            half.y * 2.0,
            0xefd2a9,
            None,
        ),
        (vec3(0.0, 0.0, half.y), PI, half.x * 2.0, 0xdbb285, back),
    ] {
        let wall = Place {
            centre: centre + Vec3::Y * HEIGHT / 2.0,
            angle,
            size: vec2(width, HEIGHT),
        };
        // Where the hole starts and ends, as shares of the width.
        let (from, to) = hole.map_or((1.0, 1.0), |hole| {
            let at = (hole.centre - wall.centre).dot(wall.right()) / width + 0.5;
            let half = hole.size.x / width / 2.0;
            (at - half, at + half)
        });
        if let Some(hole) = hole {
            let top = 1.0 - hole.size.y / HEIGHT;
            m.rect(&wall, vec2(from, 0.0), vec2(to, top), rgb(colour));
        }
        for (from, to) in [(0.0, from), (to, 1.0)] {
            if from < to {
                let skirting = Place {
                    centre: wall.point(vec2((from + to) / 2.0, 1.0)) + Vec3::Y * 0.07,
                    angle,
                    size: vec2((to - from) * width, 0.14),
                };
                m.slab(&skirting, 0.02, SKIRTING);
                m.rect(&wall, vec2(from, 0.0), vec2(to, 1.0), rgb(colour));
            }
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
}

fn floor(m: &mut Mesh, half: Vec2) {
    const BOARDS: [u32; 5] = [0xb67b51, 0xa96f47, 0xbd845a, 0xb0754c, 0xa56b44];
    const WIDTH: f32 = 0.44;
    let mut x = -half.x;
    let mut i = 0;
    while x < half.x {
        let end = (x + WIDTH).min(half.x);
        let colour = rgb(BOARDS[i * 7 % 5]);
        m.flat(vec2(x, -half.y), vec2(end, half.y), 0.0, true, colour);
        x = end;
        i += 1;
    }
}

fn ceiling(m: &mut Mesh, half: Vec2) {
    m.flat(-half, half, HEIGHT, false, rgb(0xfff3df));
    let beams = (half.y * 2.0 / 2.0) as i32;
    for i in 0..beams {
        let z = -half.y + (i as f32 + 0.5) * half.y * 2.0 / beams as f32;
        let beam = Place {
            centre: vec3(0.0, HEIGHT - 0.07, z),
            angle: 0.0,
            size: vec2(half.x * 2.0, 0.14),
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

fn door(m: &mut Mesh, place: &Place) {
    // Clear of the skirting board, which runs on behind it.
    let leaf = place.raised(0.035);
    m.fill(&leaf, rgb(0x4f8576));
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

fn outside(m: &mut Mesh, place: &Place) {
    let layer = |i: i32| place.raised(0.01 + i as f32 * 0.005);
    m.fill(&layer(0), rgb(0x8fcdea));
    m.rect(&layer(1), vec2(0.0, 0.35), Vec2::ONE, rgb(0xb4deee));
    let sun = vec2(0.13, 0.13 * place.size.x / place.size.y);
    m.ellipse(&layer(2), vec2(0.7, 0.24), sun, rgb(0xfff6c8));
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
    m.frame(place, 0.09, 0.08, CREAM);
    let bar = |size| Place { size, ..*place };
    m.slab(&bar(vec2(0.06, place.size.y)), 0.05, CREAM);
    m.slab(&bar(vec2(place.size.x, 0.06)), 0.05, CREAM);
}

/// A folder's colour: card, then tab.
pub fn folder_colours(look: Look) -> (Colour, Colour) {
    match look {
        Look::Plain => (rgb(0xe2c583), rgb(0xf6e6bd)),
        Look::Link => (rgb(0x7ccfc0), rgb(0xc4fff4)),
        Look::Broken => (rgb(0x8e8e90), rgb(0xc3c3c5)),
    }
}

/// The top drawer, open and full of folders.
pub fn open_drawer(m: &mut Mesh, room: &Room, folders: &[Folder], picked: Option<usize>) {
    let front = room.cabinet_front();
    let middle = front.centre + front.normal() * REACH / 2.0;
    let mid = vec3(middle.x, TOP_DRAWER, middle.z);
    let width = CABINET.x - 0.1;
    for side in [-1.0, 1.0] {
        let wall = Place {
            centre: mid + front.right() * side * (width / 2.0 - 0.01),
            angle: front.angle + FRAC_PI_2,
            size: vec2(REACH, DRAWER - 0.05),
        };
        m.cuboid(&wall, 0.02, rgb(0xa8432f));
    }
    let face = Place {
        centre: vec3(front.centre.x, TOP_DRAWER, front.centre.z),
        size: vec2(width, DRAWER),
        ..front
    };
    // The dark hole it came out of, and its own front.
    m.fill(&face.raised(0.03), rgb(0x3b1a13));
    m.slab(&face.raised(REACH), 0.025, rgb(0xd9694f));
    let handle = Place {
        size: vec2(0.34, 0.07),
        ..face
    };
    m.slab(&handle.raised(REACH + 0.025), 0.04, rgb(0xf8dfae));

    for folder in folders {
        let look = room.files[folder.file].look;
        let (card, tab) = folder_colours(look);
        let lift = |place: &Place| Place {
            centre: place.centre + Vec3::Y * lifted(picked == Some(folder.file)),
            ..*place
        };
        m.fill(&lift(&folder.card), card);
        m.fill(&lift(&folder.tab), tab);
        if look == Look::Link {
            // The dashed edge that says it leads elsewhere.
            for i in 0..8 {
                let x = i as f32 / 8.0;
                let edge = lift(&folder.tab).raised(0.002);
                m.rect(&edge, vec2(x, 0.0), vec2(x + 0.07, 0.09), rgb(0x0a8f80));
            }
        }
    }
}

/// How far a folder rises when you point at it.
pub fn lifted(picked: bool) -> f32 {
    if picked { 0.035 } else { 0.0 }
}

fn cabinet(m: &mut Mesh, room: &Room) {
    let body = Place {
        centre: room.cabinet + Vec3::Y * CABINET.y / 2.0,
        angle: 0.0,
        size: vec2(CABINET.x, CABINET.y),
    };
    m.cuboid(&body, CABINET.z, rgb(0xc4523a));
    for i in 0..3 {
        let drawer = Place {
            centre: body.centre
                + body.normal() * CABINET.z / 2.0
                + Vec3::Y * (0.49 - i as f32 * 0.485),
            size: vec2(CABINET.x - 0.1, 0.43),
            ..body
        };
        m.slab(&drawer, 0.025, rgb(0xd9694f));
        let handle = Place {
            centre: drawer.centre + drawer.normal() * 0.025,
            size: vec2(0.34, 0.07),
            ..drawer
        };
        m.slab(&handle, 0.04, rgb(0xf8dfae));
    }

    // A plant on top.
    let top = room.cabinet + Vec3::Y * CABINET.y;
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
