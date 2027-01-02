//! The portal gun, which opens a way home: where its portal fits, and how you
//! hold it.

use crate::{
    aim::onto,
    camera::{BODY, Camera},
    carry::Arms,
    room::{Area, CABINET, CLEAR, HEIGHT, PORTAL, PORTAL_MIDDLE, Place, Quad, Room, SIGN_WIDTH},
    travel::{before, out_of},
    workspace::Workspace,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::PI;

/// The wall a portal needs, a little wider than it is itself.
const WIDTH: f32 = 1.3;
/// How far it slides sideways to find that.
const SLIDE: f32 = 1.0;
/// Across, on the floor.
const ACROSS: f32 = 1.5;
/// Above the rug.
const OFF_FLOOR: f32 = 0.03;

/// Which gun it is, and so where its portal leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gun {
    Home,
    Workspace(Workspace),
}

/// Where a portal is open.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    Wall(Place),
    /// Its middle.
    Floor(Vec3),
}

impl Spot {
    pub fn quad(&self) -> Quad {
        match self {
            Spot::Wall(place) => place.quad(),
            Spot::Floor(centre) => Quad {
                centre: *centre,
                across: Vec3::X * ACROSS,
                down: Vec3::Z * ACROSS,
            },
        }
    }

    /// Your view just before you are through.
    pub fn before(&self, camera: &Camera) -> Camera {
        match self {
            Spot::Wall(place) => before(place),
            Spot::Floor(centre) => Camera {
                at: *centre + Vec3::Y * 0.4,
                yaw: camera.yaw,
                pitch: -1.2,
            },
        }
    }

    /// Where you stand after coming out of it.
    pub fn after(&self, room: &Room) -> Camera {
        let mut camera = match self {
            Spot::Wall(place) => out_of(place),
            // Beside it, with your back to it, where there is room to stand.
            Spot::Floor(centre) => {
                let mut camera = Camera::entering(room);
                if centre.z < 0.0 {
                    camera.look(PI, 0.0);
                }
                camera.at = centre.with_y(camera.at.y) + camera.forward() * 1.3;
                camera
            }
        };
        camera.settle(room);
        camera
    }

    /// Whether you just walked into it.
    pub fn walked_into(&self, camera: &Camera, ahead: f32, right: f32) -> bool {
        match self {
            Spot::Wall(place) => camera.walks_into(place, ahead, right),
            Spot::Floor(centre) => {
                let off = camera.at - *centre;
                (ahead, right) != (0.0, 0.0) && vec2(off.x, off.z).length() < 0.5
            }
        }
    }

    /// Whether it overlaps something hanging on the same wall.
    pub fn covers(&self, place: &Place) -> bool {
        let Spot::Wall(own) = self else {
            return false;
        };
        let along = (place.centre - own.centre).dot(own.right()).abs();
        let same = own.normal().dot(place.normal()) > 0.9
            && (place.centre - own.centre).dot(own.normal()).abs() < 0.5;
        same && along < (place.size.x + WIDTH) / 2.0
    }

    /// Whether the room has a wall or a floor there, with nothing of its own in the way.
    pub fn fits(&self, room: &Room) -> bool {
        match self {
            Spot::Wall(own) => {
                let on = |wall: &Place| {
                    let off = own.centre - wall.centre;
                    own.normal().dot(wall.normal()) > 0.9
                        && off.dot(wall.normal()).abs() < 0.01
                        && off.dot(wall.right()).abs() < wall.size.x / 2.0
                };
                room.walls().iter().any(on)
                    && !obstacles(room).iter().any(|place| self.covers(place))
            }
            Spot::Floor(centre) => {
                let on = vec2(centre.x, centre.z);
                room.floor.holds(on, Vec2::ZERO) && clear_of(&standing(room), on)
            }
        }
    }
}

/// Everything on the walls that a portal may not cover, but for app windows.
fn obstacles(room: &Room) -> Vec<Place> {
    let exits = room.exits().map(|exit| {
        let width = (exit.place.size.x + 0.2).max(SIGN_WIDTH);
        Place {
            size: exit.place.size.with_x(width),
            ..exit.place
        }
    });
    let glass = Place {
        size: room.outside.size + 0.18,
        ..room.outside
    };
    // The cabinet stands in a corner, against two walls.
    let front = room.cabinet_front();
    let behind = front.map(|front| front.raised(-CABINET.z));
    let beside = room.cabinet.map(|cabinet| Place {
        centre: cabinet.with_x(room.floor.to.x),
        size: vec2(CABINET.z, CABINET.y),
        ..glass
    });
    let machines = room.machines().map(|machine| {
        let front = machine.front();
        front.raised(front.centre.x - room.floor.to.x)
    });
    let arch = room.home.iter().map(|home| Place {
        size: home.arch.size + vec2(0.24, 0.0),
        ..home.arch
    });
    let furniture = room.home.iter().flat_map(|home| &home.furniture);
    let furniture = furniture.flat_map(|piece| in_the_way(room, &piece.floor));
    let solids = room.hall.iter().flat_map(|hall| hall.solids());
    let solids = solids.flat_map(|solid| in_the_way(room, &solid.floor));
    let rack = room.home.iter().map(|home| home.rack.board);
    exits
        .chain([glass])
        .chain(behind)
        .chain(beside)
        .chain(machines)
        .chain(arch)
        .chain(furniture)
        .chain(solids)
        .chain(rack)
        .collect()
}

/// The stretch of each wall that you could not walk up to, because this stands
/// there.
fn in_the_way(room: &Room, floor: &Area) -> impl Iterator<Item = Place> + use<> {
    let corners = [
        floor.from,
        floor.to,
        vec2(floor.from.x, floor.to.y),
        vec2(floor.to.x, floor.from.y),
    ]
    .map(|at| vec3(at.x, 0.0, at.y));
    room.walls().into_iter().filter_map(move |wall| {
        let off = corners.map(|at| at - wall.centre);
        let away = off.map(|off| off.dot(wall.normal()));
        if away.into_iter().fold(f32::MAX, f32::min) > 2.0 * BODY + 0.1 {
            return None;
        }
        let along = off.map(|off| off.dot(wall.right()));
        let from = along.into_iter().fold(f32::MAX, f32::min);
        let to = along.into_iter().fold(f32::MIN, f32::max);
        Some(Place {
            centre: wall.centre + wall.right() * (from + to) / 2.0,
            size: vec2(to - from, HEIGHT),
            ..wall
        })
    })
}

/// What a shot from here meets first, and the portal that opens there if there
/// is room for one. `hung` are the windows on the walls.
pub fn shoot(camera: &Camera, room: &Room, hung: &[Place]) -> (Vec3, Option<Spot>) {
    let way = camera.forward();
    if let Some(distance) = room.hall.and_then(|hall| hall.stops(camera.at, way)) {
        return (camera.at + way * distance, None);
    }
    // The foyer is too small for a portal.
    let foyer = room.home.as_ref().map(|home| &home.foyer);
    let foyer = foyer.filter(|_| camera.at.z > room.floor.to.y);
    let walls = foyer.map_or_else(|| room.walls(), Area::walls);
    let hit = walls
        .iter()
        .filter_map(|wall| {
            let distance = onto(camera.at, way, &wall.quad())?.1;
            (way.dot(wall.normal()) < 0.0).then_some((wall, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((wall, distance)) = hit {
        let at = camera.at + way * distance;
        let spot = foyer.is_none().then(|| on_wall(room, wall, at, hung));
        return (at, spot.flatten());
    }
    let level = if way.y < 0.0 { 0.0 } else { HEIGHT };
    let at = camera.at + way * ((level - camera.at.y) / way.y);
    let spot = (way.y < 0.0 && foyer.is_none()).then(|| on_floor(room, at));
    (at, spot)
}

fn on_wall(room: &Room, wall: &Place, at: Vec3, hung: &[Place]) -> Option<Spot> {
    let mut taken = obstacles(room);
    taken.extend(hung.iter().map(|place| Place {
        size: place.size + 0.12,
        ..*place
    }));
    let wanted = (at - wall.centre).dot(wall.right());
    let most = (wall.size.x - WIDTH) / 2.0;
    let steps = (SLIDE / 0.05) as i32;
    let slides = (0..=steps).flat_map(|i| [i as f32 * 0.05, i as f32 * -0.05]);
    let spots = slides
        .map(|by| wanted.clamp(-most, most) + by)
        .filter(|along| along.abs() <= most)
        .map(|along| {
            let centre = wall.centre + wall.right() * along;
            Spot::Wall(Place {
                centre: centre.with_y(PORTAL_MIDDLE),
                size: PORTAL,
                ..*wall
            })
        });
    // With clear wall around it, or else wherever it only just fits.
    [2.0 * CLEAR, 0.0].into_iter().find_map(|by| {
        let near = |place: &Place| Place {
            size: place.size + by,
            ..*place
        };
        spots
            .clone()
            .find(|spot| !taken.iter().any(|place| spot.covers(&near(place))))
    })
}

/// Where the portal home opens for someone who arrives through it, with these windows
/// on the walls: on a side wall near the entrance, where a symlink's portal would be, the
/// left one first. Or anywhere on the walls, or else in the floor just inside.
pub fn arrival(room: &Room, hung: &[Place]) -> Spot {
    let [_, left, right, _] = room.walls();
    let near = room.floor.to.y - 1.0;
    let sides = [left, right].map(|wall| (wall, wall.centre.with_z(near)));
    let others = room.walls().map(|wall| (wall, wall.centre));
    let on_a_wall =
        (sides.iter().chain(&others)).find_map(|(wall, at)| on_wall(room, wall, *at, hung));
    on_a_wall.unwrap_or_else(|| on_floor(room, vec3(0.0, 0.0, room.floor.to.y - 2.0)))
}

/// Whatever stands on the floor.
fn standing(room: &Room) -> Vec<Area> {
    let mut taken: Vec<Area> = room.machines().map(|machine| machine.floor).collect();
    taken.extend(room.cabinet.map(|cabinet| {
        let (middle, half) = (vec2(cabinet.x, cabinet.z), vec2(CABINET.x, CABINET.z) / 2.0);
        Area {
            from: middle - half,
            to: middle + half,
        }
    }));
    let furniture = room.home.iter().flat_map(|home| &home.furniture);
    taken.extend(furniture.map(|piece| piece.floor));
    let solids = room.hall.iter().flat_map(|hall| hall.solids());
    taken.extend(solids.map(|solid| solid.floor));
    taken
}

/// Whether a portal in the floor fits here, with a little room around it.
fn clear_of(taken: &[Area], on: Vec2) -> bool {
    let half = Vec2::splat(ACROSS / 2.0 + 0.05);
    let apart =
        |area: &Area| (on - half).cmpge(area.to).any() || (on + half).cmple(area.from).any();
    taken.iter().all(apart)
}

/// There is always room on the floor, clear of whatever stands there.
fn on_floor(room: &Room, at: Vec3) -> Spot {
    const STEP: f32 = 0.1;
    let taken = standing(room);
    let edge = Vec2::splat(ACROSS / 2.0 + 0.25);
    let (low, high) = (room.floor.from + edge, room.floor.to - edge);
    let wanted = vec2(at.x, at.z).clamp(low, high);
    let steps = ((high - low) / STEP).ceil().as_ivec2();
    let others = (0..=steps.x).flat_map(|x| (0..=steps.y).map(move |y| vec2(x as f32, y as f32)));
    let others = others.map(|step| (low + step * STEP).min(high));
    let on = [wanted]
        .into_iter()
        .chain(others)
        .filter(|on| clear_of(&taken, *on))
        .min_by(|a, b| a.distance(wanted).total_cmp(&b.distance(wanted)));
    let on = on.unwrap_or(wanted);
    Spot::Floor(vec3(on.x, OFF_FLOOR, on.y))
}

/// From end to end, and from the foot of its grip to its top.
const LONG: f32 = 0.195;
const HIGH: f32 = 0.133;

/// How the gun is turned and where, while you hold it.
///
/// In its own terms x is to its right, y up, and z out of its muzzle.
#[derive(Debug, Clone, Copy)]
pub struct Grip {
    at: Vec3,
    right: Vec3,
    up: Vec3,
    ahead: Vec3,
}

impl Grip {
    /// Lying on its side, this large.
    pub fn lying(on: &Quad) -> Grip {
        let (ahead, up) = (on.across / LONG, -on.down / HIGH);
        Grip {
            at: on.centre - ahead * 0.0775 + up * 0.0085,
            right: on.down.cross(on.across).normalize_or(Vec3::Y) * ahead.length(),
            up,
            ahead,
        }
    }

    pub fn point(&self, own: Vec3) -> Vec3 {
        self.at + self.right * own.x + self.up * own.y + self.ahead * own.z
    }

    pub fn muzzle(&self) -> Vec3 {
        self.point(vec3(0.0, 0.007, 0.18))
    }
}

/// Everything is this much smaller and nearer than it looks, so that the gun
/// never pokes through a wall you stand at.
const NEARER: f32 = 0.55;

impl Arms {
    /// Where the gun is. `kick` is 1 just after a shot, and then falls to 0.
    pub fn grip(&self, camera: &Camera, kick: f32) -> Grip {
        let sway = self.sway();
        let (yaw, pitch, roll) = (-0.2 - 0.05 * sway.lead, 0.1 + 0.25 * kick, 0.04 * sway.side);
        let turned = |v: Vec3| {
            let (sin, cos) = roll.sin_cos();
            let (x, y) = (v.x * cos - v.y * sin, v.x * sin + v.y * cos);
            let (sin, cos) = pitch.sin_cos();
            let (y, z) = (y * cos + v.z * sin, v.z * cos - y * sin);
            let (sin, cos) = yaw.sin_cos();
            vec3(x * cos + z * sin, y, z * cos - x * sin)
        };
        let (sin, cos) = camera.yaw.sin_cos();
        let right = vec3(cos, 0.0, sin);
        let ahead = camera.forward();
        let up = right.cross(ahead);
        let seen = |v: Vec3| (right * v.x + up * v.y + ahead * v.z) * NEARER;
        let at = vec3(
            0.145 + 0.012 * sway.side,
            -0.105 - 0.008 * sway.step - 0.003 * sway.swing + 0.01 * kick - 0.3 * sway.lowered,
            0.26 + 0.008 * sway.lead - 0.04 * kick,
        );
        Grip {
            at: camera.at + seen(at),
            right: seen(turned(Vec3::X)),
            up: seen(turned(Vec3::Y)),
            ahead: seen(turned(Vec3::Z)),
        }
    }
}

const _: () = assert!(NEARER * 0.5 < BODY);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{camera::EYE, room::tests::listing, scan::Listing};
    use std::f32::consts::FRAC_PI_2;

    fn looking(yaw: f32, pitch: f32) -> Camera {
        Camera {
            at: vec3(0.0, EYE, 0.0),
            yaw,
            pitch,
        }
    }

    fn room(dirs: usize, links: usize) -> Room {
        Room::new(&listing(dirs, links))
    }

    fn wall(shot: (Vec3, Option<Spot>)) -> Option<Place> {
        match shot.1 {
            Some(Spot::Wall(place)) => Some(place),
            _ => None,
        }
    }

    /// Every way you might shoot from the middle of the room.
    fn all_round() -> impl Iterator<Item = Camera> {
        (0..200).map(|i| looking(i as f32 * 0.0314, 0.0))
    }

    #[test]
    fn opens_where_you_aim_on_a_bare_wall() {
        let room = room(0, 0);
        let camera = looking(0.1, 0.0);
        let shot = shoot(&camera, &room, &[]);
        let place = wall(shot).unwrap();
        assert!((place.centre.x - shot.0.x).abs() < 1e-3);
        assert!((shot.0.z - room.floor.from.y).abs() < 1e-3);
        assert!(place.normal().z > 0.99);
    }

    fn home() -> Room {
        Room::new(&Listing {
            home: true,
            ..listing(6, 2)
        })
    }

    #[test]
    fn at_home_it_keeps_clear_of_the_furniture() {
        let room = home();
        let home = room.home.as_ref().unwrap();
        let mut opened = [0, 0];
        for at in [
            vec3(0.0, EYE, 7.5),
            vec3(-1.5, EYE, 6.0),
            vec3(1.0, EYE, 1.0),
        ] {
            for (mut camera, pitch) in all_round().flat_map(|c| [(c, 0.0), (c, -0.6), (c, -1.2)]) {
                (camera.at, camera.pitch) = (at, pitch);
                let Some(spot) = shoot(&camera, &room, &room.slots[1..]).1 else {
                    continue;
                };
                let taken = home.furniture.iter().map(|piece| piece.floor);
                let taken = taken.chain(room.machines().map(|machine| machine.floor));
                let (low, high) = match spot {
                    Spot::Wall(place) => {
                        opened[0] += 1;
                        assert!(spot.fits(&room) && !spot.covers(&home.rack.board));
                        // Where you stand as you come out.
                        let on = out_of(&place).at;
                        let on = vec2(on.x, on.z);
                        assert!(spot.after(&room).at.with_y(0.0) == vec3(on.x, 0.0, on.y));
                        (on, on)
                    }
                    Spot::Floor(on) => {
                        opened[1] += 1;
                        let on = vec2(on.x, on.z);
                        (on - ACROSS / 2.0, on + ACROSS / 2.0)
                    }
                };
                for area in taken {
                    let apart = low.cmpge(area.to).any() || high.cmple(area.from).any();
                    assert!(apart, "{spot:?} is in {area:?}");
                }
            }
        }
        assert!(opened.iter().all(|count| *count > 0), "{opened:?}");
    }

    #[test]
    fn nothing_opens_in_the_foyer() {
        let room = home();
        for (mut camera, pitch) in all_round().flat_map(|c| [(c, 0.0), (c, -0.9)]) {
            (camera.at, camera.pitch) = (vec3(0.3, EYE, 10.8), pitch);
            let (to, spot) = shoot(&camera, &room, &[]);
            assert_eq!(spot, None);
            assert!(to.is_finite() && to.distance(camera.at) < 5.0);
        }
    }

    #[test]
    fn a_workspace_has_walls_and_floor_for_it() {
        let room = crate::room::tests::workspace();
        let (mut walls, mut floors) = (0, 0);
        for camera in all_round() {
            if let Some(place) = wall(shoot(&camera, &room, &[])) {
                walls += 1;
                assert!(Spot::Wall(place).fits(&room));
            }
            let mut down = camera;
            down.pitch = -0.8;
            floors += matches!(shoot(&down, &room, &room.slots).1, Some(Spot::Floor(_))) as i32;
        }
        assert!(walls > 100 && floors == 200);
    }

    #[test]
    fn never_overlaps_anything_and_stays_on_its_wall() {
        for (dirs, links) in [(0, 0), (3, 1), (6, 2), (9, 0), (9, 9)] {
            let room = room(dirs, links);
            for hung in [0, 2, room.slots.len()] {
                let hung = &room.slots[..hung];
                let mut opened = 0;
                for camera in all_round() {
                    let shot = shoot(&camera, &room, hung);
                    let Some(place) = wall(shot) else { continue };
                    opened += 1;
                    let spot = Spot::Wall(place);
                    assert!(spot.fits(&room));
                    assert!(!hung.iter().any(|slot| spot.covers(slot)));
                    for x in [0.0, 1.0] {
                        let end = place.point(vec2(x, 0.5));
                        assert!(end.x.abs() < 5.001 && end.z.abs() < 5.001);
                    }
                    assert!((place.centre - shot.0).with_y(0.0).length() < SLIDE + 1.0);
                }
                let crowded = dirs == 6 && hung.len() == room.slots.len();
                assert!(crowded || opened > 0, "{dirs}/{links}, {} hung", hung.len());
            }
        }
    }

    #[test]
    fn a_crowded_room_has_no_wall_left_but_always_a_floor() {
        let room = room(6, 2);
        let hung = room.slots.clone();
        for mut camera in all_round() {
            assert_eq!(shoot(&camera, &room, &hung).1, None);
            for pitch in [-0.5, -0.8, -1.4] {
                camera.pitch = pitch;
                let Some(Spot::Floor(at)) = shoot(&camera, &room, &hung).1 else {
                    panic!("no portal in the floor at {pitch}");
                };
                assert!(at.x.abs() < 4.3 && at.z.abs() < 4.3);
                let cabinet = (at - room.cabinet.unwrap()).abs() - CABINET / 2.0;
                assert!(
                    cabinet.x > 0.7 || cabinet.z > 0.7,
                    "{at} is under the cabinet"
                );
                for machine in room.machines() {
                    let from = machine.floor.from - vec2(at.x, at.z);
                    let to = vec2(at.x, at.z) - machine.floor.to;
                    assert!(
                        from.max(to).max_element() > 0.7,
                        "{at} is under {machine:?}"
                    );
                }
            }
            camera.pitch = 1.2;
            assert_eq!(shoot(&camera, &room, &hung).1, None, "in the ceiling");
        }
    }

    #[test]
    fn a_new_door_can_be_in_the_way() {
        // The first door's spot is free until there is a door.
        let camera = looking((-4.2f32 / 5.0).atan(), 0.0);
        let spot = shoot(&camera, &room(0, 0), &[]).1.unwrap();
        assert!(spot.fits(&room(0, 0)));
        assert!(!spot.fits(&room(1, 0)));
    }

    #[test]
    fn you_go_in_and_come_out_beside_it() {
        let room = room(2, 1);
        for camera in all_round().chain([looking(0.3, -0.6), looking(2.0, -1.4), looking(PI, -0.5)])
        {
            let Some(spot) = shoot(&camera, &room, &[]).1 else {
                continue;
            };
            let out = spot.after(&room);
            assert!(!spot.walked_into(&out, 1.0, 0.0), "straight back in");
            let mut back = out;
            back.look(PI, 0.0);
            let mut entered = false;
            for _ in 0..90 {
                back.walk(&room, 1.0, 0.0, 1.0 / 60.0);
                entered |= spot.walked_into(&back, 1.0, 0.0);
            }
            assert!(entered, "could not walk into {spot:?} from {}", out.at);
        }
    }

    #[test]
    fn you_hold_it_low_on_the_right_and_out_of_the_walls() {
        let view = vec2(1280.0, 800.0);
        let mut arms = Arms::default();
        for i in 0..300 {
            arms.walk(3.8 / 60.0, 1.0 / 60.0);
            let camera = looking(i as f32 * 0.1, (i as f32 * 0.07).sin() * 1.4);
            for kick in [0.0, 1.0] {
                let grip = arms.grip(&camera, kick);
                let tip = grip.muzzle();
                assert!((tip - camera.at).length() < BODY);
                for own in [vec3(0.0, 0.0, -0.02), vec3(0.0, 0.0, 0.18)] {
                    let depth = (grip.point(own) - camera.at).dot(camera.forward());
                    assert!(depth > 0.085, "too near to be drawn: {depth}");
                }
                let ndc = camera.view_projection(view).project_point3(tip);
                assert!(ndc.x > 0.1 && ndc.y < 0.0, "{ndc}");
            }
        }
        assert!(arms.grip(&looking(0.0, 0.0), 0.0).muzzle().z < 0.0);
    }

    #[test]
    fn who_arrives_comes_out_of_a_side_wall_near_the_entrance() {
        for (dirs, links) in [(0, 0), (3, 1), (9, 2)] {
            let room = room(dirs, links);
            for hung in [0, 3, room.slots.len()] {
                let hung = &room.slots[..hung];
                let spot = arrival(&room, hung);
                let full = hung.len() == room.slots.len() && links == 2;
                if full && matches!(spot, Spot::Floor(_)) {
                    continue;
                }
                let Spot::Wall(place) = spot else {
                    panic!("{dirs}/{links} with {} hung: {spot:?}", hung.len());
                };
                assert!(spot.fits(&room) && !hung.iter().any(|slot| spot.covers(slot)));
                // Two symlinks' portals take both places.
                if links < 2 {
                    assert!(place.normal().x.abs() > 0.99, "on a side wall: {place:?}");
                    assert!(place.centre.z > 2.0, "near the entrance: {place:?}");
                }
                let out = spot.after(&room);
                assert!(!spot.walked_into(&out, 1.0, 0.0));
            }
        }
        let room = room(6, 2);
        assert!(matches!(arrival(&room, &room.slots), Spot::Floor(_)));
        let workspace = crate::room::tests::workspace();
        assert!(matches!(arrival(&workspace, &[]), Spot::Wall(_)));
        assert!(matches!(
            arrival(&workspace, &workspace.slots),
            Spot::Floor(_)
        ));
    }

    #[test]
    fn no_wall_is_out_of_reach_at_home() {
        let room = Room::new(&Listing {
            home: true,
            ..listing(0, 0)
        });
        let camera = looking(FRAC_PI_2, 0.0);
        assert!(shoot(&camera, &room, &[]).0.x > 4.9);
    }

    /// Racks may come to stand on it.
    #[test]
    fn a_portal_in_the_floor_does_not_fit_under_a_rack() {
        let room = crate::hall::tests::hall([9, 5]);
        let rack = room.hall.unwrap().solids()[0].floor;
        let middle = (rack.from + rack.to) / 2.0;
        assert!(!Spot::Floor(vec3(middle.x, OFF_FLOOR, middle.y)).fits(&room));
        let found = on_floor(&room, vec3(middle.x, 0.0, middle.y));
        assert!(found.fits(&room), "{found:?}");
    }
}
