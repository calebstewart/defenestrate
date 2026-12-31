//! The open filing cabinet: a drawer of folders, one per file.

use crate::{
    camera::{Camera, HALF_WIDTH},
    hands::basis,
    room::{CABINET, Place, Quad, Room},
};
use glam::{Vec2, Vec3, vec2, vec3};

/// How many folders show at once.
pub const SHOWN: usize = 15;
/// How far the open drawer comes out.
pub const REACH: f32 = 0.95;
/// The drawer's height, and that of its middle above the floor.
pub const DRAWER: f32 = 0.43;
pub const TOP_DRAWER: f32 = 1.24;
/// The shape of a shut folder, and how large it is if it is one high.
pub const FOLDER: Vec2 = vec2(1.25, 1.0);
/// The shape of an open one.
const SPREAD: Vec2 = vec2(1.0, 0.6);
/// Tabs are staggered across this many columns.
const COLUMNS: usize = 3;

/// One visible folder.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Folder {
    /// Which of the room's files.
    pub file: usize,
    pub card: Place,
    pub tab: Place,
}

impl Room {
    /// The cabinet's front face.
    pub fn cabinet_front(&self) -> Option<Place> {
        let body = Place {
            centre: self.cabinet? + Vec3::Y * CABINET.y / 2.0,
            angle: 0.0,
            size: vec2(CABINET.x, CABINET.y),
        };
        Some(body.raised(CABINET.z / 2.0))
    }

    /// The folders showing when `first` files have been flicked past. The
    /// first is nearest to you.
    pub fn folders(&self, first: usize) -> Vec<Folder> {
        let Some(front) = self.cabinet_front() else {
            return Vec::new();
        };
        let base = Place {
            centre: vec3(front.centre.x, TOP_DRAWER, front.centre.z),
            ..front
        };
        let width = CABINET.x - 0.16;
        let column = width / COLUMNS as f32;
        (first..self.files.len().min(first + SHOWN))
            .map(|file| {
                let i = file - first;
                let back = REACH - 0.07 - i as f32 * (REACH - 0.12) / SHOWN as f32;
                let card = Place {
                    size: vec2(width, DRAWER - 0.04),
                    ..base.raised(back)
                };
                let aside = ((file % COLUMNS) as f32 - (COLUMNS - 1) as f32 / 2.0) * column;
                let tab = Place {
                    centre: card.centre
                        + card.right() * aside
                        + Vec3::Y * (card.size.y / 2.0 + 0.027),
                    size: vec2(column - 0.012, 0.054),
                    ..card
                };
                Folder { file, card, tab }
            })
            .collect()
    }

    /// Standing at the open drawer, looking down into it.
    pub fn at_cabinet(&self) -> Option<Camera> {
        let front = self.cabinet_front()?;
        let mut at = front.centre + front.normal() * (REACH + 0.12);
        at.y = 2.18;
        Some(Camera {
            at,
            yaw: (-front.angle).rem_euclid(std::f32::consts::TAU),
            pitch: -0.98,
        })
    }
}

/// Where a folder is while it lies open in front of you: large, whatever the
/// shape of the picture, and nearer than anything in the drawer.
pub fn spread(camera: &Camera, view: Vec2) -> Quad {
    const AWAY: f32 = 0.4;
    let [right, up, ahead] = basis(camera);
    let half = vec2(HALF_WIDTH, HALF_WIDTH * view.y / view.x) * AWAY;
    let size = SPREAD * (2.0 * half * vec2(0.74, 0.7) / SPREAD).min_element();
    Quad {
        centre: camera.at + ahead * AWAY + up * half.y * 0.06,
        across: right * size.x,
        down: -up * size.y,
    }
}

/// How far flicking by `by` folders from `first` gets among `files`.
pub fn flick(first: usize, by: i32, files: usize) -> usize {
    let last = files.saturating_sub(SHOWN);
    first.saturating_add_signed(by as isize).min(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        aim::along,
        scan::{Entry, Kind, Listing},
    };
    fn room(files: usize, dirs: usize) -> Room {
        let entry = |name: String, kind| Entry {
            name: name.into(),
            kind,
        };
        let mut entries: Vec<_> = (0..files)
            .map(|i| entry(format!("f{i}"), Kind::File))
            .collect();
        entries.extend((0..dirs).map(|i| entry(format!("d{i}"), Kind::Dir)));
        Room::new(&Listing {
            path: "/x".into(),
            entries,
            crowded_above: false,
            home: false,
        })
    }

    #[test]
    fn every_tab_can_be_seen_and_picked() {
        let view = vec2(1280.0, 800.0);
        for dirs in [0, 20] {
            for first in [0, 7] {
                let room = room(40, dirs);
                let camera = room.at_cabinet().unwrap();
                let folders = room.folders(first);
                assert_eq!(folders.len(), SHOWN);
                let places = || folders.iter().flat_map(|f| [f.card, f.tab]);
                for folder in &folders {
                    for uv in [vec2(0.1, 0.2), vec2(0.5, 0.5), vec2(0.9, 0.8)] {
                        let to = folder.tab.point(uv);
                        let ndc = camera.view_projection(view).project_point3(to);
                        let screen = vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0;
                        assert!(screen.cmpgt(Vec2::ZERO).all() && screen.cmplt(Vec2::ONE).all());
                        let hit = along(camera.at, (to - camera.at).normalize(), places()).unwrap();
                        assert_eq!(folders[hit.index / 2].file, folder.file, "{dirs} {uv}");
                    }
                }
            }
        }
    }

    #[test]
    fn an_open_folder_is_in_the_picture_and_before_the_drawer() {
        let room = room(40, 0);
        let camera = room.at_cabinet().unwrap();
        for view in [
            vec2(1280.0, 800.0),
            vec2(2560.0, 1080.0),
            vec2(900.0, 1200.0),
        ] {
            let quad = spread(&camera, view);
            for (x, y) in [(-0.5, -0.5), (0.5, 0.5)] {
                let at = quad.centre + quad.across * x + quad.down * y;
                let ndc = camera.view_projection(view).project_point3(at);
                assert!(ndc.x.abs() < 0.8 && ndc.y.abs() < 0.8, "{ndc}");
                assert!((ndc.x * x) > 0.0 && (ndc.y * y) < 0.0);
            }
            for folder in room.folders(0) {
                let away = folder.tab.point(vec2(0.5, 0.0)) - camera.at;
                assert!(away.dot(camera.forward()) > 0.45);
            }
        }
    }

    #[test]
    fn flicking_stops_at_both_ends() {
        assert_eq!(flick(0, -3, 40), 0);
        assert_eq!(flick(20, 9, 40), 40 - SHOWN);
        assert_eq!(flick(0, 5, 3), 0);
    }
}
