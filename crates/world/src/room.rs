//! Turning a directory listing into a room.

use crate::{
    hall::Hall,
    home::{BACK, Home},
    scan::{Kind, Listing, Role, crowded},
    workspace::{RoomId, Workspace},
};
use glam::{Mat3, Quat, Vec2, Vec3, vec2, vec3};
use std::{ffi::OsString, path::PathBuf};

/// More subdirectories than this, or more symlinks to directories than that,
/// and the room gets a lift for them instead.
pub const MAX_ROOM_DOORS: usize = 6;
pub const MAX_ROOM_PORTALS: usize = 2;

pub const HEIGHT: f32 = 3.2;
pub const DOOR: Vec2 = vec2(1.1, 2.26);
pub const PORTAL: Vec2 = vec2(1.24, 2.0);
/// How high the middle of one is: clear of the skirting, also with a glow.
pub(crate) const PORTAL_MIDDLE: f32 = PORTAL.y / 2.0 + 0.3;
/// The least bare wall between any two things on it, frames and signs included.
pub(crate) const CLEAR: f32 = 0.3;
/// The opening of a lift. Behind it is a car `LIFT_DEPTH` deep.
pub const LIFT: Vec2 = vec2(1.3, 2.26);
pub const LIFT_DEPTH: f32 = 1.5;
pub const CABINET: Vec3 = vec3(0.84, 1.5, 0.88);

const HALF: f32 = 5.0;
/// The wall clock, which fits between the ceiling and the frame of the tallest
/// window.
const CLOCK: f32 = 0.32;
/// The widest a sign over a door or portal may be, so as not to run into what
/// hangs beside it.
pub const SIGN_WIDTH: f32 = 1.3;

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

/// Part of the floor: a rectangle of x and z.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub from: Vec2,
    pub to: Vec2,
}

impl Area {
    pub fn size(&self) -> Vec2 {
        self.to - self.from
    }

    pub fn middle(&self) -> Vec2 {
        (self.from + self.to) / 2.0
    }

    /// Whether a point is in it, at least `margin` from its edges.
    pub fn holds(&self, at: Vec2, margin: Vec2) -> bool {
        at.cmpge(self.from + margin).all() && at.cmple(self.to - margin).all()
    }

    /// The walls around it, facing in: front, left, right and back.
    pub fn walls(&self) -> [Place; 4] {
        use std::f32::consts::{FRAC_PI_2, PI};
        let (middle, size, y) = (self.middle(), self.size(), HEIGHT / 2.0);
        [
            (vec3(middle.x, y, self.from.y), 0.0, size.x),
            (vec3(self.from.x, y, middle.y), FRAC_PI_2, size.y),
            (vec3(self.to.x, y, middle.y), -FRAC_PI_2, size.y),
            (vec3(middle.x, y, self.to.y), PI, size.x),
        ]
        .map(|(centre, angle, width)| Place {
            centre,
            angle,
            size: vec2(width, HEIGHT),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Door {
    pub name: OsString,
    pub to: PathBuf,
    pub place: Place,
    /// It is a lift. Only `../` can be, when the directory above has one.
    pub lift: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Portal {
    pub name: OsString,
    pub to: PathBuf,
    pub broken: bool,
    pub place: Place,
}

/// The lift down to what does not fit on the walls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lift {
    pub place: Place,
    /// How many subdirectories and symlinks to directories have no way out of
    /// their own.
    pub dirs: usize,
    pub links: usize,
}

/// Somewhere the lift goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    pub name: OsString,
    pub to: PathBuf,
    /// `Plain` for a directory, or what kind of symlink to one.
    pub look: Look,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Look {
    Plain,
    Link,
    Broken,
}

/// A folder in the filing cabinet.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub name: OsString,
    pub path: PathBuf,
    pub look: Look,
}

/// Back from a workspace to the last directory you were in.
#[derive(Debug, Clone, PartialEq)]
pub struct WayOut {
    pub to: PathBuf,
    pub place: Place,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    pub id: RoomId,
    /// Not counting a home's foyer.
    pub floor: Area,
    /// Only your home directory has these.
    pub home: Option<Home>,
    /// Only the server room has racks.
    pub hall: Option<Hall>,
    pub lift: Option<Lift>,
    /// Everywhere the lift goes, in order of name. That includes what also has
    /// a door or a portal, so that looking for a name never fails.
    pub stops: Vec<Stop>,
    pub doors: Vec<Door>,
    pub portals: Vec<Portal>,
    pub files: Vec<File>,
    /// The middle of the cabinet's base. A workspace has none, nor the machines
    /// that go with it, as there are no files.
    pub cabinet: Option<Vec3>,
    /// Only a workspace has this one.
    pub way_out: Option<WayOut>,
    /// The real window, to the outside. On the roof, which has none, the air over the
    /// railing at its front.
    pub outside: Place,
    /// Where app windows hang, best spot first. Each is the most a window may
    /// take up, and windows are scaled to fit. Only the roof has none.
    pub slots: Vec<Place>,
}

#[derive(Clone, Copy)]
enum Wall {
    Front,
    Left,
    Right,
    Back,
}

/// A place on a wall, at `along` metres along +x or +z.
fn on_wall(floor: &Area, wall: Wall, along: f32, y: f32, size: Vec2) -> Place {
    use std::f32::consts::{FRAC_PI_2, PI};
    let (from, to) = (floor.from, floor.to);
    let (centre, angle) = match wall {
        Wall::Front => (vec3(along, y, from.y), 0.0),
        Wall::Left => (vec3(from.x, y, along), FRAC_PI_2),
        Wall::Right => (vec3(to.x, y, along), -FRAC_PI_2),
        Wall::Back => (vec3(along, y, to.y), PI),
    };
    Place {
        centre,
        angle,
        size,
    }
}

/// How far along +z the beams below a ceiling over this floor are.
pub fn beams(over: &Area) -> impl Iterator<Item = f32> {
    let (from, size) = (over.from.y, over.size().y);
    let count = (size / 2.0) as i32;
    (0..count).map(move |i| from + (i as f32 + 0.5) * size / count as f32)
}

/// The real window is in the same place everywhere.
fn outside(floor: &Area) -> Place {
    on_wall(floor, Wall::Right, -2.25, 1.75, vec2(2.5, 1.9))
}

const LIFT_SPOT: f32 = -4.2;
const DOOR_SPOTS: [(Wall, f32); MAX_ROOM_DOORS] = [
    (Wall::Front, LIFT_SPOT),
    (Wall::Left, -3.98),
    (Wall::Right, 0.6),
    (Wall::Left, 0.85),
    (Wall::Right, 2.2),
    (Wall::Left, 2.45),
];
const PORTAL_SPOTS: [(Wall, f32); MAX_ROOM_PORTALS] = [(Wall::Right, 3.8), (Wall::Left, 4.06)];

impl Room {
    pub fn new(listing: &Listing) -> Room {
        let mut stops = Vec::new();
        let mut files = Vec::new();
        let (mut dirs, mut links) = (0, 0);
        for entry in &listing.entries {
            let name = entry.name.clone();
            let path = listing.path.join(&name);
            let (to, look) = match &entry.kind {
                Kind::DirLink(to) => (to.clone(), Look::Link),
                Kind::BrokenLink(to) => (to.clone(), Look::Broken),
                Kind::FileLink(_) => (path.clone(), Look::Link),
                Kind::Dir | Kind::File => (path.clone(), Look::Plain),
            };
            match entry.kind.role() {
                Role::Door => dirs += 1,
                Role::Portal => links += 1,
                Role::Folder => {
                    files.push(File { name, path, look });
                    continue;
                }
            }
            stops.push(Stop { name, to, look });
        }

        let floor = Area {
            from: vec2(-HALF, -HALF),
            to: vec2(HALF, if listing.home { BACK } else { HALF }),
        };
        let on_wall = |wall, along, y, size| on_wall(&floor, wall, along, y, size);

        let lift = crowded(dirs, links).then(|| Lift {
            place: on_wall(Wall::Front, LIFT_SPOT, LIFT.y / 2.0, LIFT),
            // Only the kind that does not fit on the walls.
            dirs: if dirs > MAX_ROOM_DOORS { dirs } else { 0 },
            links: if links > MAX_ROOM_PORTALS { links } else { 0 },
        });

        let mut doors = Vec::new();
        if dirs <= MAX_ROOM_DOORS {
            let mut spots = DOOR_SPOTS;
            if lift.is_some() {
                // The lift has the first door's spot. The portals have moved
                // into it, which leaves one of theirs.
                spots[0] = PORTAL_SPOTS[0];
            }
            let inner = stops.iter().filter(|s| s.look == Look::Plain);
            doors.extend(inner.zip(spots).map(|(stop, (wall, along))| Door {
                name: stop.name.clone(),
                to: stop.to.clone(),
                place: on_wall(wall, along, DOOR.y / 2.0, DOOR),
                lift: false,
            }));
        }
        if let Some(parent) = listing.path.parent() {
            let lift = listing.crowded_above;
            let size = if lift { LIFT } else { DOOR };
            doors.push(Door {
                name: "..".into(),
                to: parent.to_owned(),
                place: if listing.home {
                    Home::way_up(lift)
                } else {
                    on_wall(Wall::Back, 0.0, size.y / 2.0, size)
                },
                lift,
            });
        }
        let mut portals = Vec::new();
        if links <= MAX_ROOM_PORTALS {
            let links = stops.iter().filter(|s| s.look != Look::Plain);
            portals.extend(links.zip(PORTAL_SPOTS).map(|(stop, (wall, along))| Portal {
                name: stop.name.clone(),
                to: stop.to.clone(),
                broken: stop.look == Look::Broken,
                place: on_wall(wall, along, PORTAL_MIDDLE, PORTAL),
            }));
        }

        let window = |wall, along, w, h| on_wall(wall, along, 1.7, vec2(w, h));
        let mut slots = vec![
            window(Wall::Front, -1.35, 3.4, 2.1),
            window(Wall::Front, 2.2, 2.8, 1.9),
            window(Wall::Left, -1.57, 2.8, 1.9),
            // Either side of the way out, behind you as you come in. At home the
            // arch and the desk leave no room for more.
            window(Wall::Back, 3.2, 2.88, 1.9),
            window(Wall::Back, -3.2, 2.88, 1.9),
        ];
        if dirs > MAX_ROOM_DOORS {
            // Where the side doors would be. Last, so that no window moves
            // when the doors go.
            slots.push(window(Wall::Left, 1.65, 2.8, 1.9));
            slots.push(window(Wall::Right, 1.38, 2.8, 1.9));
        }

        Room {
            id: RoomId::Dir(listing.path.clone()),
            floor,
            home: listing.home.then(Home::new),
            hall: None,
            // Kept only where there is a board to list them on.
            stops: if lift.is_some() { stops } else { Vec::new() },
            lift,
            doors,
            portals,
            files,
            cabinet: Some(vec3(4.42, 0.0, -4.5)),
            way_out: None,
            outside: outside(&floor),
            slots,
        }
    }

    /// One that is not on disk. Its way out leads back to this directory.
    pub fn workspace(which: Workspace, back: PathBuf) -> Room {
        let floor = Area {
            from: Vec2::splat(-HALF),
            to: Vec2::splat(HALF),
        };
        let window = |wall, along, w, h| on_wall(&floor, wall, along, 1.7, vec2(w, h));
        Room {
            id: RoomId::Workspace(which),
            floor,
            home: None,
            hall: None,
            lift: None,
            stops: Vec::new(),
            doors: Vec::new(),
            portals: Vec::new(),
            files: Vec::new(),
            cabinet: None,
            way_out: Some(WayOut {
                to: back,
                place: on_wall(&floor, Wall::Back, 0.0, PORTAL_MIDDLE, PORTAL),
            }),
            outside: outside(&floor),
            slots: vec![
                window(Wall::Front, 0.0, 3.4, 2.1),
                window(Wall::Front, -3.43, 2.62, 1.9),
                window(Wall::Front, 3.43, 2.62, 1.9),
                window(Wall::Left, -3.22, 2.8, 1.9),
                window(Wall::Left, 0.0, 2.8, 1.9),
                window(Wall::Left, 3.22, 2.8, 1.9),
                window(Wall::Right, 0.665, 2.43, 1.9),
                window(Wall::Right, 3.515, 2.43, 1.9),
                window(Wall::Back, 3.2, 2.88, 1.9),
                window(Wall::Back, -3.2, 2.88, 1.9),
            ],
        }
    }

    /// The server room, with so many racks. Its door leads to this directory.
    pub fn servers(hall: Hall, home: PathBuf) -> Room {
        let floor = hall.floor();
        Room {
            id: RoomId::Servers,
            floor,
            home: None,
            hall: Some(hall),
            lift: None,
            stops: Vec::new(),
            doors: vec![Door {
                name: "~".into(),
                to: home,
                place: hall.door(),
                lift: false,
            }],
            portals: Vec::new(),
            files: Vec::new(),
            cabinet: None,
            way_out: None,
            // By the door, as there are racks where it is elsewhere.
            outside: Place {
                centre: vec3(floor.to.x, 1.75, 3.4),
                ..outside(&floor)
            },
            // The walls are for racks.
            slots: Vec::new(),
        }
    }

    /// Where the clock hangs: straight ahead as you come in, over the windows, and
    /// in the same place in every room. There is none on the roof.
    pub fn clock(&self) -> Place {
        on_wall(&self.floor, Wall::Front, 0.0, 3.02, Vec2::splat(CLOCK))
    }

    /// Its own four walls, not counting a home's foyer.
    pub fn walls(&self) -> [Place; 4] {
        self.floor.walls()
    }
}

#[cfg(test)]
pub(crate) mod tests {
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
            crowded_above: false,
            home: false,
        }
    }

    pub(crate) fn workspace() -> Room {
        let which = Workspace::numbered(2).unwrap();
        Room::workspace(which, "/some/where".into())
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
            .chain(room.lift.map(|l| signed(l.place)))
            .chain(room.way_out.iter().map(|w| signed(w.place)))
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
            for links in [0, 1, 2, 3, 9] {
                let mut listing = listing(dirs, links);
                listing.crowded_above = dirs % 2 == 0;
                let room = Room::new(&listing);
                all_apart(&room, &format!("{dirs} dirs, {links} links"));
            }
        }
        all_apart(&workspace(), "workspace");
    }

    /// Everything that hangs or stands against a wall, as wide as it looks with its
    /// frame and sign.
    fn framed(room: &Room) -> Vec<Place> {
        let wider = |place: Place, by: f32| Place {
            size: place.size + 2.0 * by,
            ..place
        };
        // The cabinet stands in a corner, with its back to the front wall.
        let cabinet = room.cabinet_front().map(|front| front.raised(-CABINET.z));
        let hung = room.slots.iter().map(|slot| wider(*slot, 0.06));
        hung.chain(room.doors.iter().map(|d| signed(wider(d.place, 0.1))))
            .chain(room.lift.map(|lift| wider(lift.place, 0.1)))
            .chain(room.portals.iter().map(|p| signed(p.place)))
            .chain(room.way_out.iter().map(|w| signed(w.place)))
            .chain([wider(room.outside, 0.09)])
            .chain(room.home.iter().map(|home| wider(home.arch, 0.1)))
            .chain(cabinet)
            .collect()
    }

    /// Every kind of room, as full as it gets and less so.
    fn all_kinds() -> Vec<Room> {
        let mut rooms = vec![workspace()];
        for home in [false, true] {
            for dirs in [0, 6, 9] {
                for links in [0, 2, 3, 9] {
                    for crowded_above in [false, true] {
                        rooms.push(Room::new(&Listing {
                            home,
                            crowded_above,
                            ..listing(dirs, links)
                        }));
                    }
                }
            }
        }
        rooms
    }

    #[test]
    fn everything_has_clear_wall_around_it() {
        for room in all_kinds() {
            let all = framed(&room);
            for (i, a) in all.iter().enumerate() {
                for b in &all[i + 1..] {
                    let off = b.centre - a.centre;
                    // The foyer's walls face the same ways as the room's.
                    let same = a.normal().dot(b.normal()) > 0.9 && off.dot(a.normal()).abs() < 0.5;
                    let clear = off.dot(a.right()).abs() - (a.size.x + b.size.x) / 2.0;
                    assert!(!same || clear > CLEAR - 1e-3, "{clear} from {a:?} to {b:?}");
                }
            }
        }
    }

    #[test]
    fn portals_are_clear_of_the_skirting() {
        // A workspace's is the highest. The glow of a gun's portal is the largest.
        const SKIRTING: f32 = 0.148;
        const GLOW: f32 = 1.09 * 1.05;
        const { assert!(PORTAL_MIDDLE - PORTAL.y / 2.0 * GLOW > SKIRTING) };
        for room in all_kinds() {
            let ways = room.portals.iter().map(|p| p.place);
            let ways = ways
                .chain(room.way_out.iter().map(|w| w.place))
                .chain(room.home.iter().map(|home| home.way_back));
            for place in ways {
                assert_eq!((place.centre.y, place.size), (PORTAL_MIDDLE, PORTAL));
            }
        }
    }

    fn all_apart(room: &Room, what: &str) {
        clock_is_clear(room, what);
        let items = on_walls(room);
        for (i, a) in items.iter().enumerate() {
            assert!(a.1.abs() + a.2 / 2.0 <= HALF, "{what}: {a:?}");
            for b in &items[i + 1..] {
                let apart = a.0 != b.0 || (a.1 - b.1).abs() >= (a.2 + b.2) / 2.0;
                assert!(apart, "{what}: {a:?} overlaps {b:?}");
            }
        }
    }

    fn clock_is_clear(room: &Room, what: &str) {
        // Frames are 8 cm wide, those of doors 10, and signs end at 2.8 m.
        let around = |place: &Place, by: f32| Place {
            size: place.size + 2.0 * by,
            ..*place
        };
        let sign = |place: &Place| Place {
            centre: place.centre.with_y(1.4),
            size: vec2(place.size.x.max(SIGN_WIDTH), 2.8),
            ..*place
        };
        let exits = room.doors.iter().map(|d| d.place);
        let exits = exits
            .chain(room.portals.iter().map(|p| p.place))
            .chain(room.lift.map(|l| l.place))
            .chain(room.way_out.iter().map(|w| w.place));
        let taken = (room.slots.iter().map(|slot| around(slot, 0.08)))
            .chain([around(&room.outside, 0.09)])
            .chain(exits.map(|exit| sign(&around(&exit, 0.1))));
        // With its cable and the socket for that.
        let clock = crate::ladder::taken(&room.clock());
        assert!(clock.centre.y + clock.size.y / 2.0 < HEIGHT);
        for place in taken.filter(|p| p.normal().dot(clock.normal()) > 0.9) {
            let off = place.centre - clock.centre;
            let off = vec2(off.dot(clock.right()), off.y).abs();
            let clear = off.cmpge((place.size + clock.size) / 2.0 - 1e-4).any();
            assert!(clear, "{what}: {place:?} is behind the clock");
        }
    }

    #[test]
    fn the_clock_is_in_the_same_place_everywhere() {
        let mut home = listing(9, 4);
        home.home = true;
        let home = Room::new(&home);
        clock_is_clear(&home, "home");
        for room in [Room::new(&listing(2, 0)), workspace()] {
            assert_eq!(room.clock(), home.clock());
        }
    }

    #[test]
    fn a_workspace_is_all_windows() {
        let (room, usual) = (workspace(), Room::new(&listing(3, 1)));
        assert_eq!(room.id.dir(), None);
        assert_eq!(room.slots.len(), 2 * usual.slots.len());
        assert_eq!(room.outside, usual.outside);
        // The largest first, straight ahead as you come in.
        assert_eq!(room.slots[0].size, usual.slots[0].size);
        assert_eq!(room.slots[0].centre.x, 0.0);
        assert_eq!(room.exits().count(), 1);
        assert_eq!(room.machines().count(), 0);
        let exit = room.exits().next().unwrap();
        assert!(exit.to.is("/some/where".as_ref()) && exit.place.normal().z < -0.99);
    }

    #[test]
    fn what_does_not_fit_on_the_walls_goes_in_the_lift() {
        // Doors include `../`.
        for (dirs, links, doors, portals) in
            [(6, 2, 7, 2), (7, 2, 1, 2), (6, 3, 7, 0), (90, 9, 1, 0)]
        {
            let room = Room::new(&listing(dirs, links));
            assert_eq!((room.doors.len(), room.portals.len()), (doors, portals));
            assert_eq!(room.lift.is_some(), dirs > 6 || links > 2);
            if let Some(lift) = room.lift {
                assert_eq!(room.stops.len(), dirs + links, "the board lists everything");
                assert_eq!(lift.dirs, if dirs > 6 { dirs } else { 0 });
                assert_eq!(lift.links, if links > 2 { links } else { 0 });
            }
        }
    }

    #[test]
    fn a_lift_moves_no_window() {
        let small = Room::new(&listing(6, 2));
        let large = Room::new(&listing(7, 2));
        assert_eq!(large.slots[..small.slots.len()], small.slots);
        assert_eq!(large.slots.len(), small.slots.len() + 2);
        assert_eq!(
            (large.outside, large.cabinet),
            (small.outside, small.cabinet)
        );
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
            crowded_above: false,
            home: false,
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
        assert_eq!(room.files[0].look, Look::Broken);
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
