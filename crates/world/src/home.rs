//! What only the home room has: a bedroom at its back, and a foyer behind that
//! with the front door.
//!
//! The front of the room is like any other, so its doors and windows are where
//! they always are.

use crate::{
    aim::{meets, onto},
    camera::{BODY, Camera, EYE},
    room::{Area, DOOR, LIFT, PORTAL, PORTAL_MIDDLE, Place, Quad, Room},
    workspace::Workspace,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// How far back the back wall is. In other rooms it is at 5.
pub(crate) const BACK: f32 = 9.5;
/// The opening between the room and the foyer.
const ARCH: Vec2 = vec2(2.6, 2.7);
/// How thick the wall around it is.
const THICK: f32 = 0.12;
const FOYER_WIDTH: f32 = 3.4;
const FOYER_BACK: f32 = 12.7;
/// Where along the foyer `../` and the portal face each other.
const ASIDE: f32 = 11.1;
/// The door to the server room, between the bed and the back wall.
const SERVERS: f32 = 8.54;
pub(crate) const FRONT_DOOR: Vec2 = vec2(1.3, 2.34);
const BUTTON: Vec2 = vec2(0.62, 0.62);
const KEY: Vec2 = vec2(0.42, 0.74);

#[derive(Debug, Clone, PartialEq)]
pub struct Home {
    pub foyer: Area,
    /// The opening to the foyer, in the room's back wall.
    pub arch: Place,
    /// Leads out of the world altogether.
    pub front_door: Place,
    /// Shuts down. On the front door's knob side, like a light switch.
    pub button: Place,
    /// On a hook on the door's other side. It locks.
    pub key: Place,
    /// Leads to the server room, beside the bed.
    pub servers: Place,
    /// Where the way back opens after you come home by portal.
    pub way_back: Place,
    pub furniture: Vec<Piece>,
    /// Where the workspaces' guns hang, over the dresser.
    pub rack: Rack,
}

/// A board with a row for each workspace: its number, its gun, and how many
/// windows it has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rack {
    pub board: Place,
}

/// Rows in a column, and the size of one.
const ROWS: usize = 5;
const ROW: Vec2 = vec2(1.3, 0.29);

impl Rack {
    fn new() -> Rack {
        let columns = Workspace::all().len().div_ceil(ROWS);
        let size = vec2(ROW.x * columns as f32, ROW.y * ROWS as f32 + 0.05);
        Rack {
            board: Place {
                // More columns would go on over the desk.
                centre: vec3(-5.0, 2.06, 5.05 + size.x / 2.0),
                angle: FRAC_PI_2,
                size,
            },
        }
    }

    pub fn row(&self, workspace: Workspace) -> Place {
        let index = workspace.number() as usize - 1;
        let (column, row) = (index / ROWS, index % ROWS);
        let right = (column as f32 + 0.5) * ROW.x - self.board.size.x / 2.0;
        let down = (row as f32 + 0.5 - ROWS as f32 / 2.0) * ROW.y;
        Place {
            centre: self.board.centre + self.board.right() * right - Vec3::Y * down,
            size: ROW - vec2(0.04, 0.015),
            ..self.board
        }
        .raised(0.045)
    }

    /// The gun in a row, seen from its side.
    pub fn gun(&self, workspace: Workspace) -> Quad {
        let row = self.row(workspace);
        Quad {
            centre: row.point(vec2(0.4, 0.5)) + row.normal() * 0.045,
            across: row.right() * 0.37,
            down: Vec3::NEG_Y * 0.2523,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bed,
    Nightstand,
    Dresser,
    /// With a monitor for each display but the main one.
    Desk,
    Chair,
    /// Two of them, up to the window.
    Steps,
}

/// A piece of furniture. You cannot walk through it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub kind: Kind,
    /// The floor it takes up.
    pub floor: Area,
    pub height: f32,
}

impl Piece {
    /// How far along a ray it is, if the ray meets it.
    pub fn hit(&self, from: Vec3, way: Vec3) -> Option<f32> {
        let low = vec3(self.floor.from.x, 0.0, self.floor.from.y);
        let high = vec3(self.floor.to.x, self.height, self.floor.to.y);
        meets(low, high, from, way)
    }
}

/// How high the desk's top is.
pub const DESKTOP: f32 = 0.78;

/// The most monitors that fit on the desk.
pub const MOST: usize = 6;
/// How wide the frame around a monitor's screen is.
pub const BEZEL: f32 = 0.024;
/// Between two screens, frames included.
const GAP: f32 = 0.05;
/// The most that all screens in a row take up.
const ROW_WIDTH: f32 = 1.72;
/// The widest a screen may be, and the highest: alone in its row's height, and
/// with another row over it.
const WIDEST: f32 = 0.84;
const HIGHEST: [f32; 2] = [0.62, 0.4];
/// From the desk to the lowest screens, and between the rows.
const FOOT: f32 = 0.1;
const SHELF: f32 = 0.075;

/// The least a screen may measure, as a share of the largest. Any smaller and you
/// could not sit at it.
const LEAST: f32 = 0.35;

/// Where the desk stands.
fn desk() -> Area {
    Area {
        from: vec2(-4.98, 6.6),
        to: vec2(-4.24, 8.5),
    }
}

/// A screen on the desk.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub place: Place,
    /// Whether it is in the row over the first.
    pub upper: bool,
}

/// The screens on the desk, from left to right and the lower row first, for
/// displays of these sizes. They share one scale, as large as fits, but for one
/// that would be tiny. Those beyond `MOST` get none.
pub fn screens(sizes: &[Vec2]) -> Vec<Screen> {
    let sizes = &sizes[..sizes.len().min(MOST)];
    let largest = sizes.iter().map(|size| size.max_element());
    let least = largest.fold(0.0, f32::max) * LEAST;
    let grown = |size: &Vec2| *size * (least / size.max_element()).max(1.0);
    let sizes: Vec<Vec2> = sizes.iter().map(grown).collect();
    let first = match sizes.len() {
        4 => 2,
        few => few.min(3),
    };
    let rows = [&sizes[..first], &sizes[first..]];
    let two = !rows[1].is_empty();
    let most = vec2(WIDEST, HIGHEST[two as usize]);
    let gaps = |row: &[Vec2]| GAP * row.len().saturating_sub(1) as f32;
    let scale = rows
        .iter()
        .filter(|row| !row.is_empty())
        .flat_map(|row| {
            let wide = row.iter().map(|size| size.x).sum::<f32>();
            let each = row.iter().map(|size| (most / *size).min_element());
            each.chain([(ROW_WIDTH - gaps(row)) / wide])
        })
        .fold(f32::INFINITY, f32::min);

    let desk = desk();
    let mut all = Vec::new();
    let mut foot = DESKTOP + FOOT;
    for (index, row) in rows.into_iter().enumerate() {
        let high = row.iter().map(|size| size.y * scale).fold(0.0, f32::max);
        let wide = row.iter().map(|size| size.x * scale).sum::<f32>() + gaps(row);
        let mut left = -wide / 2.0;
        for size in row {
            let size = *size * scale;
            let along = left + size.x / 2.0;
            left += size.x + GAP;
            // The outer ones stand further forward, turned in to the chair.
            let out = along / (ROW_WIDTH / 2.0);
            let back = if two { 0.14 } else { 0.2 };
            all.push(Screen {
                place: Place {
                    centre: vec3(
                        desk.from.x + back + out * out * 0.11,
                        foot + high / 2.0,
                        // Its right is towards -z.
                        desk.middle().y - along,
                    ),
                    angle: FRAC_PI_2 - out * 0.34,
                    size,
                },
                upper: index > 0,
            });
        }
        foot += high + SHELF;
    }
    all
}

impl Home {
    pub(crate) fn new() -> Home {
        let half = FOYER_WIDTH / 2.0;
        let facing_in = |y: f32, z, size| Place {
            centre: vec3(0.0, y, z),
            angle: PI,
            size,
        };
        let piece = |kind, from: (f32, f32), to: (f32, f32), height| Piece {
            kind,
            floor: Area {
                from: from.into(),
                to: to.into(),
            },
            height,
        };
        Home {
            foyer: Area {
                from: vec2(-half, BACK + THICK),
                to: vec2(half, FOYER_BACK),
            },
            arch: facing_in(ARCH.y / 2.0, BACK, ARCH),
            front_door: facing_in(FRONT_DOOR.y / 2.0, FOYER_BACK, FRONT_DOOR),
            button: Place {
                centre: vec3(-1.24, 1.4, FOYER_BACK),
                angle: PI,
                size: BUTTON,
            },
            key: Place {
                centre: vec3(1.2, 1.43, FOYER_BACK),
                angle: PI,
                size: KEY,
            },
            servers: Place {
                centre: vec3(5.0, DOOR.y / 2.0, SERVERS),
                angle: -FRAC_PI_2,
                size: DOOR,
            },
            way_back: Place {
                centre: vec3(half, PORTAL_MIDDLE, ASIDE),
                angle: -FRAC_PI_2,
                size: PORTAL,
            },
            rack: Rack::new(),
            furniture: vec![
                piece(Kind::Bed, (2.82, 5.36), (4.98, 7.04), 1.1),
                piece(Kind::Nightstand, (4.5, 4.81), (4.98, 5.29), 1.03),
                piece(Kind::Nightstand, (4.5, 7.11), (4.98, 7.59), 1.03),
                piece(Kind::Dresser, (-4.98, 4.9), (-4.48, 6.5), 1.25),
                Piece {
                    kind: Kind::Desk,
                    floor: desk(),
                    height: DESKTOP,
                },
                piece(Kind::Chair, (-4.0, 7.32), (-3.51, 7.78), 0.95),
                piece(Kind::Steps, (4.1, -2.75), (4.98, -1.75), 0.44),
            ],
        }
    }

    /// `../`, on a side wall of the foyer.
    pub(crate) fn way_up(lift: bool) -> Place {
        let size = if lift { LIFT } else { DOOR };
        Place {
            centre: vec3(-FOYER_WIDTH / 2.0, size.y / 2.0, ASIDE),
            angle: FRAC_PI_2,
            size,
        }
    }

    fn the(&self, kind: Kind) -> &Piece {
        let mut pieces = self.furniture.iter();
        pieces
            .find(|piece| piece.kind == kind)
            .expect("a home has all of its furniture")
    }

    pub fn bed(&self) -> &Piece {
        self.the(Kind::Bed)
    }

    pub fn dresser(&self) -> &Piece {
        self.the(Kind::Dresser)
    }

    /// Standing behind the chair, looking down at this screen.
    pub fn behind_chair(&self, screen: &Place) -> Camera {
        let chair = self.the(Kind::Chair).floor;
        let at = vec3(chair.to.x + BODY + 0.1, EYE, chair.middle().y);
        let to = screen.centre - at;
        Camera {
            at,
            yaw: to.x.atan2(-to.z).rem_euclid(TAU),
            pitch: (to.y / to.with_y(0.0).length()).atan(),
        }
    }

    /// Whether you can stand here, as far as the foyer is concerned.
    pub(crate) fn open(&self, at: Vec2) -> bool {
        let passage = Area {
            from: vec2(-ARCH.x / 2.0, BACK - BODY),
            to: vec2(ARCH.x / 2.0, BACK + THICK + BODY),
        };
        let beside = vec2(BODY, 0.0);
        self.foyer.holds(at, Vec2::splat(BODY)) || passage.holds(at, beside)
    }

    /// Whether furniture is in the way of standing here.
    pub(crate) fn furnished(&self, at: Vec2) -> bool {
        let mut pieces = self.furniture.iter();
        pieces.any(|piece| piece.floor.holds(at, Vec2::splat(-BODY)))
    }

    /// Just inside the front door.
    pub fn at_front_door(&self) -> Camera {
        Camera {
            at: vec3(0.0, EYE, FOYER_BACK - 0.7),
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    /// In the middle of the foyer, looking into the room.
    pub(crate) fn in_foyer(&self) -> Camera {
        Camera {
            at: vec3(0.0, EYE, ASIDE),
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    /// On your back, looking at the ceiling.
    pub fn lying(&self) -> Camera {
        let bed = self.bed().floor;
        Camera {
            at: vec3(bed.to.x - 0.58, 0.9, bed.middle().y),
            yaw: TAU - FRAC_PI_2,
            pitch: 1.13,
        }
    }

    /// Standing beside the bed, facing away from it into the room.
    pub fn beside_bed(&self) -> Camera {
        let bed = self.bed().floor;
        Camera {
            at: vec3(bed.from.x + 0.8, EYE, bed.from.y - 0.7),
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    /// Where a choice hangs over the bed, readable by someone lying in it.
    pub fn sign(&self, choice: Choice) -> Quad {
        let bed = self.bed().floor;
        let along = Choice::ALL.iter().position(|c| *c == choice).unwrap_or(0);
        Quad {
            centre: vec3(bed.to.x - 1.24 - along as f32 * 0.52, 3.0, bed.middle().y),
            across: vec3(0.0, 0.0, -1.35),
            down: vec3(-0.4, 0.0, 0.0),
        }
    }

    /// Getting up, from 0 to 1: as far as you see it before you blink.
    pub fn sitting_up(&self, up: f32) -> Camera {
        Camera::between(&self.lying(), &self.beside_bed(), up * 0.8)
    }

    /// The choice in this direction, for someone lying down.
    pub fn choice(&self, camera: &Camera, way: Vec3) -> Option<Choice> {
        let mut choices = Choice::ALL.into_iter();
        choices.find(|c| onto(camera.at, way, &self.sign(*c)).is_some())
    }
}

/// What you can do in bed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Sleep,
    GetUp,
}

impl Choice {
    pub const ALL: [Choice; 2] = [Choice::Sleep, Choice::GetUp];
}

impl Room {
    /// Whether nothing is in between: the wall with the arch at home, or the racks in the
    /// server room.
    pub fn in_sight(&self, from: Vec3, to: Vec3) -> bool {
        if let Some(hall) = &self.hall {
            return hall.stops(from, to - from).is_none_or(|t| t >= 1.0);
        }
        let Some(home) = &self.home else {
            return true;
        };
        let (a, b) = (from.z - BACK, to.z - BACK);
        if a * b >= 0.0 {
            return true;
        }
        let through = from.lerp(to, a / (a - b));
        through.x.abs() < home.arch.size.x / 2.0 && through.y < home.arch.size.y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        aim::aim,
        monitor::tests::snaps,
        room::{HEIGHT, SIGN_WIDTH},
        scan::{Entry, Kind as Entered, Listing},
        travel::{self, before},
    };
    use std::path::Path;

    fn home(dirs: usize, links: usize, crowded_above: bool) -> Room {
        let entry = |prefix: &str, i, kind| Entry {
            name: format!("{prefix}{i}").into(),
            kind,
        };
        let mut entries: Vec<_> = (0..dirs).map(|i| entry("d", i, Entered::Dir)).collect();
        entries.extend((0..links).map(|i| entry("l", i, Entered::DirLink("/x".into()))));
        Room::new(&Listing {
            path: "/home/me".into(),
            entries,
            crowded_above,
            home: true,
        })
    }

    fn kinds() -> [Room; 4] {
        [
            home(0, 0, false),
            home(6, 2, true),
            home(9, 2, false),
            home(6, 9, true),
        ]
    }

    #[test]
    fn the_front_is_like_any_other_room() {
        for room in kinds() {
            let mut listing = Listing {
                path: room.id.dir().unwrap().to_owned(),
                entries: Vec::new(),
                crowded_above: false,
                home: false,
            };
            listing.entries = (0..9)
                .map(|i| Entry {
                    name: format!("d{i}").into(),
                    kind: Entered::Dir,
                })
                .collect();
            let other = Room::new(&listing);
            for (i, (slot, plain)) in room.slots.iter().zip(&other.slots).enumerate() {
                let behind = plain.normal().z < -0.9;
                let moved = if behind { BACK - 5.0 } else { 0.0 };
                let expected = plain.centre + Vec3::Z * moved;
                assert!((slot.centre - expected).length() < 1e-5, "spot {i}");
            }
            assert_eq!(room.outside, other.outside);
            assert_eq!(room.cabinet, other.cabinet);
        }
    }

    #[test]
    fn furniture_covers_nothing() {
        for room in kinds() {
            let furniture = &room.home.as_ref().unwrap().furniture;
            // As wide as its sign, and with room to stand in front.
            let exits: Vec<_> = room
                .exits()
                .map(|exit| (exit.place, exit.place.size.x.max(SIGN_WIDTH), 1.0))
                .collect();
            let slots = room.slots.iter().map(|slot| (*slot, slot.size.x, 0.0));
            for (place, width, out) in exits.into_iter().chain(slots) {
                let side = place.right() * width / 2.0;
                let ends = [
                    place.centre - side,
                    place.centre + side + place.normal() * out,
                ];
                let flat = ends.map(|at| vec2(at.x, at.z));
                for piece in furniture {
                    let (a, b) = (flat[0].min(flat[1]), flat[0].max(flat[1]));
                    let apart = b.cmple(piece.floor.from).any() || a.cmpge(piece.floor.to).any();
                    assert!(apart, "{:?} is in front of {place:?}", piece.kind);
                }
            }
            for (i, a) in furniture.iter().enumerate() {
                assert!(room.floor.holds(a.floor.from, Vec2::ZERO));
                assert!(room.floor.holds(a.floor.to, Vec2::ZERO));
                for b in &furniture[i + 1..] {
                    let apart = a.floor.to.cmple(b.floor.from).any()
                        || b.floor.to.cmple(a.floor.from).any();
                    assert!(apart, "{:?} is in {:?}", a.kind, b.kind);
                }
            }
        }
    }

    /// Snapped to a window, nothing stands between you and it.
    #[test]
    fn furniture_blocks_no_view_of_a_window() {
        for room in kinds() {
            let furniture = &room.home.as_ref().unwrap().furniture;
            for slot in &room.slots {
                for (slot, camera) in snaps(&room, slot) {
                    for corner in [vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), Vec2::ONE] {
                        let way = slot.point(corner) - camera.at;
                        for piece in furniture {
                            let hit = piece.hit(camera.at, way);
                            assert!(hit.is_none_or(|t| t > 1.0), "{:?} {slot:?}", piece.kind);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_rack_has_a_place_of_its_own() {
        for room in kinds() {
            let rack = room.home.as_ref().unwrap().rack;
            let board = rack.board;
            let others = room.exits().map(|e| Place {
                size: e.place.size.with_x(e.place.size.x.max(SIGN_WIDTH)),
                ..e.place
            });
            for other in others.chain(room.slots.clone()) {
                let off = other.centre - board.centre;
                let apart = other.normal().dot(board.normal()) < 0.9
                    || off.dot(board.normal()).abs() > 0.5
                    || off.dot(board.right()).abs() > (other.size.x + board.size.x) / 2.0;
                assert!(apart, "{other:?}");
            }
            assert!(board.point(Vec2::ONE).y > 1.25 && board.point(Vec2::ZERO).y < HEIGHT);
            // Every row can be picked, from close by and from the arch.
            for at in [vec3(-2.8, EYE, 5.7), vec3(0.0, EYE, 8.5)] {
                for (i, workspace) in Workspace::all().enumerate() {
                    let to = rack.row(workspace).centre - at;
                    let mut camera = home_view(at);
                    camera.look(to.x.atan2(-to.z), (to.y / to.with_y(0.0).length()).atan());
                    let hit = aim(&camera, Workspace::all().map(|w| rack.row(w))).unwrap();
                    assert_eq!(hit.index, i);
                }
            }
        }
    }

    fn home_view(at: Vec3) -> Camera {
        Camera {
            at,
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    #[test]
    fn the_button_has_a_place_of_its_own() {
        for room in kinds() {
            let home = room.home.as_ref().unwrap();
            let button = home.button;
            let beside = (button.centre.x - home.front_door.centre.x).abs();
            // The door's own frame is 0.1 wide.
            assert!(beside - (button.size.x + home.front_door.size.x) / 2.0 > 0.15);
            assert!(home.foyer.holds(
                vec2(button.centre.x, button.centre.z),
                vec2(button.size.x / 2.0, 0.0)
            ));
            let up = room.doors.last().unwrap().place;
            assert!(button.centre.z - up.centre.z > SIGN_WIDTH / 2.0 + 0.5);

            // From where you come out of the portal, once you turn round.
            let mut camera = home.in_foyer();
            let to = button.centre - camera.at;
            camera.look(to.x.atan2(-to.z), (to.y / to.with_y(0.0).length()).atan());
            let places = room.exits().map(|e| e.place).chain([button]);
            let hit = aim(&camera, places).unwrap();
            assert_eq!(hit.index, room.exits().count());
        }
    }

    #[test]
    fn the_key_has_a_place_of_its_own() {
        for room in kinds() {
            let home = room.home.as_ref().unwrap();
            let key = home.key;
            let beside = (key.centre.x - home.front_door.centre.x).abs();
            assert!(beside - (key.size.x + home.front_door.size.x) / 2.0 > 0.15);
            let back = home.way_back;
            assert!(key.centre.x + key.size.x / 2.0 < back.centre.x);
            assert!(key.centre.z - back.centre.z > SIGN_WIDTH / 2.0 + 0.5);

            // From where you come out of the portal, once you turn round.
            let mut camera = home.in_foyer();
            let to = key.centre - camera.at;
            camera.look(to.x.atan2(-to.z), (to.y / to.with_y(0.0).length()).atan());
            let others = room.exits().map(|e| e.place).chain([back, home.button]);
            let hit = aim(&camera, others.chain([key])).unwrap();
            assert_eq!(hit.index, room.exits().count() + 2);
        }
    }

    /// Displays as people have them, and some that nobody has.
    fn desks() -> Vec<Vec<Vec2>> {
        let (wide, tall) = (vec2(1920.0, 1080.0), vec2(1080.0, 1920.0));
        let (large, flat) = (vec2(2560.0, 1440.0), vec2(3440.0, 1440.0));
        let mut all: Vec<_> = (0..=8).map(|count| vec![wide; count]).collect();
        all.extend([
            vec![tall, large, wide],
            vec![flat, tall],
            vec![tall; 6],
            vec![flat; 5],
            vec![vec2(320.0, 200.0), large, flat, tall],
        ]);
        all
    }

    #[test]
    fn a_desk_has_a_screen_for_each_display() {
        for sizes in desks() {
            let screens = screens(&sizes);
            assert_eq!(screens.len(), sizes.len().min(MOST));
            // All to one scale, but for one that nobody could read.
            let sound = screens
                .iter()
                .zip(&sizes)
                .filter(|(_, size)| size.x > 1000.0);
            let scales: Vec<_> = sound.map(|(s, size)| s.place.size / *size).collect();
            for scale in &scales {
                assert!((*scale - scales[0]).abs().max_element() < 1e-6);
            }
        }
        assert!(!screens(&[vec2(1920.0, 1080.0); 3])[2].upper);
        assert!(screens(&[vec2(1920.0, 1080.0); 4])[2].upper);
    }

    #[test]
    fn the_screens_stand_on_the_desk_and_apart() {
        let room = home(3, 0, false);
        let home = room.home.as_ref().unwrap();
        let desk = home.the(Kind::Desk).floor;
        let corners = [vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), Vec2::ONE];
        let rack = home.rack.board;
        for sizes in desks() {
            let screens = screens(&sizes);
            for (i, screen) in screens.iter().enumerate() {
                let cased = Place {
                    size: screen.place.size + 2.0 * BEZEL,
                    ..screen.place
                };
                for corner in corners.map(|uv| cased.point(uv)) {
                    assert!(desk.holds(vec2(corner.x, corner.z), Vec2::ZERO), "{corner}");
                    // Room for its foot, and for the lamp over it.
                    assert!(corner.y > DESKTOP + 0.05 && corner.y < 2.0, "{corner}");
                    assert!(corner.z > rack.centre.z + rack.size.x / 2.0);
                }
                for other in &screens[i + 1..] {
                    let along = |uv: Vec2| [cased.point(uv), other.place.point(uv)];
                    let ([left, l], [right, r]) = (along(vec2(0.0, 1.0)), along(vec2(1.0, 0.0)));
                    let beside = right.z > l.z || r.z > left.z;
                    let over = left.y > r.y || l.y > right.y;
                    assert!(beside || over, "{screen:?} {other:?}");
                }
            }
        }
    }

    /// Sitting down brings your eye in front of a screen, not too near to see
    /// what stands out from it, and with no other in between.
    #[test]
    fn there_is_room_to_sit_at_every_screen() {
        let room = home(3, 0, false);
        for sizes in desks() {
            let screens = screens(&sizes);
            for (i, (screen, size)) in screens.iter().zip(&sizes).enumerate() {
                for view in [
                    vec2(1920.0, 1080.0),
                    vec2(1440.0, 900.0),
                    vec2(900.0, 1200.0),
                ] {
                    let camera = Camera::snapped(&room, &screen.place, *size, 1.0, view);
                    let off = camera.at - screen.place.centre;
                    let away = off.dot(screen.place.normal());
                    assert!(away > 0.15, "{size} of {}: {away}", sizes.len());
                    assert!(room.floor.holds(vec2(camera.at.x, camera.at.z), Vec2::ZERO));
                    let hit = aim(&camera, screens.iter().map(|s| s.place)).unwrap();
                    assert_eq!(hit.index, i);
                }
            }
        }
    }

    /// Nor do they hide a window on the wall once you snapped to that.
    #[test]
    fn screens_block_no_view_of_a_window() {
        for room in kinds() {
            for screen in desks().iter().flat_map(|sizes| screens(sizes)) {
                for (slot, camera) in room.slots.iter().flat_map(|slot| snaps(&room, slot)) {
                    for corner in [vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), Vec2::ONE] {
                        let way = slot.point(corner) - camera.at;
                        let hit = onto(camera.at, way, &screen.place.quad());
                        assert!(hit.is_none_or(|(_, t)| t > 1.0), "{screen:?} {slot:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn you_can_stand_behind_the_chair() {
        for room in kinds() {
            let home = room.home.as_ref().unwrap();
            for sizes in desks() {
                let screens = screens(&sizes);
                for (i, screen) in screens.iter().enumerate() {
                    let there = home.behind_chair(&screen.place);
                    let mut camera = there;
                    camera.settle(&room);
                    assert_eq!(camera, there);
                    // Over the chair's back, straight at the screen.
                    let (at, way) = (camera.at, camera.forward());
                    let hit = aim(&camera, screens.iter().map(|s| s.place)).unwrap();
                    assert_eq!(hit.index, i);
                    assert!((hit.uv - 0.5).length() < 0.01, "{}", hit.uv);
                    let chair = home.the(Kind::Chair).hit(at, way);
                    assert!(chair.is_none_or(|chair| chair > hit.distance));
                }
            }
        }
    }

    #[test]
    fn you_can_stand_beside_the_bed() {
        for room in kinds() {
            let there = room.home.as_ref().unwrap().beside_bed();
            let mut camera = there;
            camera.settle(&room);
            assert_eq!(camera, there);
            assert_eq!(room.walked_into(&camera, 1.0, 0.0), None);
        }
    }

    #[test]
    fn walks_through_the_arch_but_not_beside_it() {
        let room = home(3, 0, false);
        for (x, through) in [
            (0.0, true),
            (0.9, true),
            (-0.9, true),
            (1.2, false),
            (2.5, false),
        ] {
            let mut camera = Camera::entering(&room);
            camera.at.x = x;
            camera.at.z = 8.0;
            for _ in 0..60 {
                camera.walk(&room, -1.0, 0.0, 1.0 / 60.0);
            }
            assert_eq!(camera.at.z > BACK + 1.0, through, "from {x}: {}", camera.at);
            // And back in.
            for _ in 0..120 {
                camera.walk(&room, 1.0, 0.0, 1.0 / 60.0);
            }
            assert!(camera.at.z < BACK, "from {x}: {}", camera.at);
        }
    }

    #[test]
    fn furniture_is_solid() {
        let room = home(3, 0, false);
        for piece in &room.home.as_ref().unwrap().furniture {
            let middle = piece.floor.middle();
            let mut camera = Camera::entering(&room);
            camera.at = vec3(0.0, EYE, middle.y);
            camera.yaw = if middle.x > 0.0 {
                FRAC_PI_2
            } else {
                -FRAC_PI_2
            };
            for _ in 0..180 {
                camera.walk(&room, 1.0, 0.0, 1.0 / 60.0);
                let at = vec2(camera.at.x, camera.at.z);
                assert!(!piece.floor.holds(at, Vec2::ZERO), "in {:?}", piece.kind);
            }
        }
    }

    #[test]
    fn up_and_out_are_different_doors() {
        for room in kinds() {
            let home = room.home.as_ref().unwrap();
            let out: Vec<_> = room
                .exits()
                .filter(|exit| exit.kind == travel::Kind::FrontDoor)
                .collect();
            assert_eq!(out.len(), 1);
            let up = room.doors.last().unwrap();
            assert_eq!(up.to, Path::new("/home"));
            for (place, others) in [(home.front_door, up.place), (up.place, home.front_door)] {
                let mut camera = before(&place);
                camera.at += place.normal() * 0.5;
                for _ in 0..30 {
                    camera.walk(&room, 1.0, 0.0, 1.0 / 60.0);
                }
                let into = room.walked_into(&camera, 1.0, 0.0).unwrap();
                assert_eq!(into.place, place);
                assert_ne!(into.place, others);
            }
        }
    }

    #[test]
    fn the_wall_hides_the_foyer() {
        let room = home(3, 0, false);
        let home = room.home.as_ref().unwrap();
        let door = home.front_door.centre;
        assert!(room.in_sight(vec3(0.0, EYE, 0.0), door));
        assert!(!room.in_sight(vec3(4.0, EYE, 7.0), door));
        assert!(room.in_sight(vec3(4.0, EYE, 7.0), room.slots[3].centre));
        assert!(room.in_sight(home.at_front_door().at, home.way_back.centre));
        assert!(!room.in_sight(home.at_front_door().at, vec3(-4.9, 1.0, 6.0)));
    }

    #[test]
    fn every_choice_can_be_read_and_picked_in_bed() {
        let room = home(3, 0, false);
        let home = room.home.as_ref().unwrap();
        let camera = home.lying();
        for view in [
            vec2(1280.0, 800.0),
            vec2(1920.0, 1080.0),
            vec2(900.0, 1200.0),
        ] {
            for choice in Choice::ALL {
                let sign = home.sign(choice);
                assert!(sign.centre.y < HEIGHT - 0.14, "it is in the beams");
                for (x, y) in [(-0.45, -0.45), (0.0, 0.0), (0.45, 0.45)] {
                    let at = sign.centre + sign.across * x + sign.down * y;
                    let ndc = camera.view_projection(view).project_point3(at);
                    assert!(ndc.x.abs() < 1.0 && ndc.y.abs() < 1.0, "{choice:?}: {ndc}");
                    let way = camera.through(vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0, view);
                    assert_eq!(home.choice(&camera, way), Some(choice));
                }
                // The right way up, and not mirrored.
                let screen = |at| camera.view_projection(view).project_point3(at);
                assert!(screen(sign.centre + sign.across).x > screen(sign.centre).x);
                assert!(screen(sign.centre + sign.down).y < screen(sign.centre).y);
            }
        }
    }

    #[test]
    fn the_bed_can_be_aimed_at() {
        let room = home(3, 0, false);
        let bed = room.home.as_ref().unwrap().bed();
        let mut camera = Camera::entering(&room);
        camera.at = vec3(1.0, EYE, 6.2);
        camera.look(FRAC_PI_2, -0.4);
        assert!(bed.hit(camera.at, camera.forward()).is_some());
        assert!(aim(&camera, room.exits().map(|e| e.place)).is_none());
        camera.look(PI, 0.0);
        assert!(bed.hit(camera.at, camera.forward()).is_none());
    }
}
