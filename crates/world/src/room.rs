//! Turning a directory listing into a room.

use crate::scan::{Kind, Listing};
use glam::{Mat3, Quat, Vec2, Vec3, vec2, vec3};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

/// More subdirectories than this and the room becomes a hallway.
pub const MAX_ROOM_DOORS: usize = 6;
/// Window pixels per metre of wall, at scale 1.
pub const PIXELS_PER_METRE: f32 = 200.0;

pub const HEIGHT: f32 = 3.2;
pub const DOOR: Vec2 = vec2(1.1, 2.26);
pub const PORTAL: Vec2 = vec2(1.24, 2.1);
pub const CABINET: Vec3 = vec3(0.84, 1.5, 0.88);

const ROOM: Vec2 = vec2(10.0, 10.0);
const HALL_WIDTH: f32 = 4.4;
/// The widest a sign over a door or portal may be, so as not to run into what
/// hangs beside it.
pub const SIGN_WIDTH: f32 = 1.3;
/// The stretch of hallway before the first door, where the windows hang.
const LOBBY: f32 = 5.6;
const DOOR_SPACING: f32 = 1.7;

/// A flat rectangle standing upright: a door, a window, a portal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub centre: Vec3,
    /// Rotation about +y, in radians. At 0 it faces +z, back at someone who
    /// has just come in.
    pub angle: f32,
    pub size: Vec2,
}

impl Place {
    /// The direction it faces.
    pub fn normal(&self) -> Vec3 {
        vec3(self.angle.sin(), 0.0, self.angle.cos())
    }

    /// Its right-hand direction, as seen by someone looking at it.
    pub fn right(&self) -> Vec3 {
        vec3(self.angle.cos(), 0.0, -self.angle.sin())
    }

    /// A point on it. (0, 0) is the top left and (1, 1) the bottom right.
    pub fn point(&self, uv: Vec2) -> Vec3 {
        self.centre
            + self.right() * ((uv.x - 0.5) * self.size.x)
            + Vec3::Y * ((0.5 - uv.y) * self.size.y)
    }

    /// The same place moved towards the viewer.
    pub fn raised(&self, by: f32) -> Place {
        Place {
            centre: self.centre + self.normal() * by,
            ..*self
        }
    }

    /// The same place `by` metres nearer to `eye`, and smaller to match, so
    /// that it looks no different but covers what it was level with.
    pub fn nearer(&self, eye: Vec3, by: f32) -> Place {
        let distance = (eye - self.centre).dot(self.normal());
        let shrink = ((distance - by) / distance.max(by)).max(0.3);
        Place {
            centre: eye + (self.centre - eye) * shrink,
            size: self.size * shrink,
            ..*self
        }
    }

    pub fn quad(&self) -> Quad {
        Quad {
            centre: self.centre,
            across: self.right() * self.size.x,
            down: -Vec3::Y * self.size.y,
        }
    }
}

/// A flat rectangle at any angle at all.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quad {
    pub centre: Vec3,
    /// From its left edge to its right.
    pub across: Vec3,
    /// From its top edge to its bottom.
    pub down: Vec3,
}

impl Quad {
    /// How it is turned, from upright and facing +z.
    pub fn turn(&self) -> Quat {
        let across = self.across.normalize();
        let normal = self.down.cross(across).normalize();
        Quat::from_mat3(&Mat3::from_cols(across, normal.cross(across), normal))
    }

    /// Turned clockwise, as you look at it.
    pub fn rolled(&self, by: f32) -> Quad {
        let normal = self.down.cross(self.across).normalize_or(Vec3::Z);
        let turn = Quat::from_axis_angle(normal, -by);
        Quad {
            centre: self.centre,
            across: turn * self.across,
            down: turn * self.down,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Door {
    pub name: OsString,
    pub to: PathBuf,
    pub place: Place,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Portal {
    pub name: OsString,
    pub to: PathBuf,
    pub broken: bool,
    pub place: Place,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileLook {
    Plain,
    Link,
    Broken,
}

/// A folder in the filing cabinet.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub name: OsString,
    pub path: PathBuf,
    pub look: FileLook,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    pub path: PathBuf,
    /// Width (x) and depth (z). The origin is the middle of the floor.
    pub size: Vec2,
    pub hallway: bool,
    pub doors: Vec<Door>,
    pub portals: Vec<Portal>,
    pub files: Vec<File>,
    /// The middle of the cabinet's base.
    pub cabinet: Vec3,
    /// The real window, to the outside.
    pub outside: Place,
    /// Where app windows hang, best spot first.
    pub slots: Vec<Place>,
}

#[derive(Clone, Copy)]
enum Wall {
    Front,
    Left,
    Right,
    Back,
}

/// A place on a wall, `along` metres from the wall's middle (along +x or +z).
fn on_wall(room: Vec2, wall: Wall, along: f32, y: f32, size: Vec2) -> Place {
    use std::f32::consts::{FRAC_PI_2, PI};
    let half = room / 2.0;
    let (centre, angle) = match wall {
        Wall::Front => (vec3(along, y, -half.y), 0.0),
        Wall::Left => (vec3(-half.x, y, along), FRAC_PI_2),
        Wall::Right => (vec3(half.x, y, along), -FRAC_PI_2),
        Wall::Back => (vec3(along, y, half.y), PI),
    };
    Place {
        centre,
        angle,
        size,
    }
}

const DOOR_SPOTS: [(Wall, f32); MAX_ROOM_DOORS] = [
    (Wall::Front, -4.2),
    (Wall::Left, -3.7),
    (Wall::Right, 0.3),
    (Wall::Left, 0.85),
    (Wall::Right, 1.9),
    (Wall::Left, 2.4),
];
const PORTAL_SPOTS: [(Wall, f32); 3] =
    [(Wall::Front, 3.25), (Wall::Right, 3.4), (Wall::Left, 3.85)];

impl Room {
    pub fn new(listing: &Listing) -> Room {
        let mut doors = Vec::new();
        let mut portals = Vec::new();
        let mut files = Vec::new();
        for entry in &listing.entries {
            match &entry.kind {
                Kind::Dir => doors.push((entry.name.clone(), listing.path.join(&entry.name))),
                Kind::DirLink(to) => portals.push((entry.name.clone(), to.clone(), false)),
                Kind::BrokenLink(to) if !names_a_file(to) => {
                    portals.push((entry.name.clone(), to.clone(), true));
                }
                other => files.push(File {
                    name: entry.name.clone(),
                    path: listing.path.join(&entry.name),
                    look: match other {
                        Kind::FileLink(_) => FileLook::Link,
                        Kind::BrokenLink(_) => FileLook::Broken,
                        _ => FileLook::Plain,
                    },
                }),
            }
        }

        let hallway = doors.len() > MAX_ROOM_DOORS || portals.len() > PORTAL_SPOTS.len();
        let rows = (doors.len() + portals.len()).div_ceil(2);
        let size = if hallway {
            vec2(HALL_WIDTH, LOBBY + rows as f32 * DOOR_SPACING + 0.6)
        } else {
            ROOM
        };
        let back = size.y / 2.0;
        let spot = |i: usize, spots: &[(Wall, f32)], offset: usize| {
            if hallway {
                let i = i + offset;
                let wall = if i.is_multiple_of(2) {
                    Wall::Left
                } else {
                    Wall::Right
                };
                let along = back - LOBBY - DOOR_SPACING / 2.0 - (i / 2) as f32 * DOOR_SPACING;
                (wall, along)
            } else {
                spots[i]
            }
        };

        let first_portal = doors.len();
        let mut doors: Vec<Door> = doors
            .into_iter()
            .enumerate()
            .map(|(i, (name, to))| {
                let (wall, along) = spot(i, &DOOR_SPOTS, 0);
                let place = on_wall(size, wall, along, DOOR.y / 2.0, DOOR);
                Door { name, to, place }
            })
            .collect();
        if let Some(parent) = listing.path.parent() {
            doors.push(Door {
                name: "..".into(),
                to: parent.to_owned(),
                place: on_wall(size, Wall::Back, 0.0, DOOR.y / 2.0, DOOR),
            });
        }
        let portals = portals
            .into_iter()
            .enumerate()
            .map(|(i, (name, to, broken))| {
                let (wall, along) = spot(i, &PORTAL_SPOTS, first_portal);
                Portal {
                    name,
                    to,
                    broken,
                    place: on_wall(size, wall, along, PORTAL.y / 2.0 + 0.11, PORTAL),
                }
            })
            .collect();

        let window = |wall, along, w, h| on_wall(size, wall, along, 1.7, vec2(w, h));
        let (outside, slots, cabinet) = if hallway {
            (
                on_wall(size, Wall::Right, back - 1.6, 1.75, vec2(1.7, 1.9)),
                vec![
                    window(Wall::Left, back - 3.3, 3.3, 2.1),
                    window(Wall::Right, back - 4.0, 2.3, 1.93),
                ],
                vec3(-size.x / 2.0 + 0.44, 0.0, back - 0.6),
            )
        } else {
            (
                on_wall(size, Wall::Right, -2.25, 1.75, vec2(2.5, 1.9)),
                vec![
                    window(Wall::Front, -1.75, 3.3, 2.1),
                    window(Wall::Front, 1.35, 2.3, 1.93),
                    window(Wall::Left, -1.65, 2.4, 1.84),
                    // Either side of the way out, behind you as you come in.
                    window(Wall::Back, 2.75, 2.4, 1.84),
                    window(Wall::Back, -2.75, 2.4, 1.84),
                ],
                vec3(4.42, 0.0, -4.5),
            )
        };

        Room {
            path: listing.path.clone(),
            size,
            hallway,
            doors,
            portals,
            files,
            cabinet,
            outside,
            slots,
        }
    }
}

/// Nothing says what a missing target was, so guess: files tend to have an
/// extension and directories do not.
fn names_a_file(target: &Path) -> bool {
    target.extension().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::Entry;

    pub(crate) fn listing(dirs: usize, links: usize) -> Listing {
        let entry = |prefix: &str, i, kind| Entry {
            name: format!("{prefix}{i:03}").into(),
            kind,
        };
        let mut entries: Vec<_> = (0..dirs).map(|i| entry("d", i, Kind::Dir)).collect();
        entries.extend((0..links).map(|i| entry("l", i, Kind::DirLink("/x".into()))));
        Listing {
            path: "/some/where".into(),
            entries,
        }
    }

    /// As wide as its sign can be.
    fn signed(place: Place) -> Place {
        let size = vec2(place.size.x.max(SIGN_WIDTH), place.size.y);
        Place { size, ..place }
    }

    /// Everything on a wall, as (wall angle, centre along the wall, width).
    fn on_walls(room: &Room) -> Vec<(i32, f32, f32)> {
        let places = room
            .doors
            .iter()
            .map(|d| signed(d.place))
            .chain(room.portals.iter().map(|p| signed(p.place)))
            .chain(room.slots.iter().copied())
            .chain([room.outside]);
        places
            .map(|p| {
                let along = p
                    .centre
                    .dot(vec3(p.angle.cos().abs(), 0.0, p.angle.sin().abs()));
                (p.angle.to_degrees().round() as i32, along, p.size.x)
            })
            .collect()
    }

    #[test]
    fn nothing_overlaps_or_leaves_its_wall() {
        for dirs in [0, 1, 6, 7, 8, 40] {
            for links in [0, 1, 3, 4, 9] {
                let room = Room::new(&listing(dirs, links));
                let items = on_walls(&room);
                for (i, a) in items.iter().enumerate() {
                    let wall = if a.0.abs() == 90 {
                        room.size.y
                    } else {
                        room.size.x
                    };
                    assert!(a.1.abs() + a.2 / 2.0 <= wall / 2.0, "{dirs}/{links}: {a:?}");
                    for b in &items[i + 1..] {
                        let apart = a.0 != b.0 || (a.1 - b.1).abs() >= (a.2 + b.2) / 2.0;
                        assert!(apart, "{dirs} dirs, {links} links: {a:?} overlaps {b:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn many_subdirectories_make_a_hallway() {
        assert!(!Room::new(&listing(MAX_ROOM_DOORS, 0)).hallway);
        let hall = Room::new(&listing(MAX_ROOM_DOORS + 1, 0));
        assert!(hall.hallway);
        assert!(Room::new(&listing(40, 0)).size.y > hall.size.y);
    }

    #[test]
    fn the_way_out_is_behind_you_except_at_the_root() {
        let room = Room::new(&listing(2, 0));
        let up = room.doors.last().unwrap();
        assert_eq!(up.to, PathBuf::from("/some"));
        assert!(up.place.normal().z < -0.99);

        let root = Room::new(&Listing {
            path: "/".into(),
            entries: vec![],
        });
        assert!(root.doors.is_empty());
    }

    #[test]
    fn broken_links_become_portals_or_folders() {
        let mut l = listing(0, 0);
        l.entries.push(Entry {
            name: "gone".into(),
            kind: Kind::BrokenLink("/nowhere".into()),
        });
        l.entries.push(Entry {
            name: "lost".into(),
            kind: Kind::BrokenLink("old/notes.txt".into()),
        });
        let room = Room::new(&l);
        assert_eq!(room.portals.len(), 1);
        assert!(room.portals[0].broken);
        assert_eq!(room.files[0].look, FileLook::Broken);
    }

    #[test]
    fn nearer_looks_the_same() {
        let place = Room::new(&listing(0, 0)).slots[1];
        let eye = vec3(-0.4, 1.65, 1.0);
        let near = place.nearer(eye, 0.1);
        assert!(((near.centre - place.centre).dot(place.normal()) - 0.1).abs() < 1e-4);
        for uv in [Vec2::ZERO, vec2(1.0, 0.3)] {
            let way = |p: &Place| (p.point(uv) - eye).normalize();
            assert!((way(&near) - way(&place)).length() < 1e-5);
        }
    }

    #[test]
    fn uv_starts_at_the_top_left_as_you_look_at_it() {
        let room = Room::new(&listing(0, 0));
        // On the left wall, "left" for the viewer is towards the back (+z).
        let left = room.slots[2];
        let corner = left.point(vec2(0.0, 0.0));
        assert!(corner.z > left.centre.z && corner.y > left.centre.y);
        // On the front wall it is -x.
        let front = room.slots[0];
        assert!(front.point(vec2(0.0, 0.0)).x < front.centre.x);
    }
}
