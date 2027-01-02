//! The map in your bag. Unfolded, it shows home, every room with windows and the room
//! you are in. Pick one and you go there as if through the portal gun's portal from home,
//! with that portal behind you.
//!
//! Nothing of it is kept: it is drawn afresh from where the windows are.

use crate::{
    app::{App, Id, Subject},
    gun::Gate,
    render::{
        Contents, Leaf,
        hands::outline,
        map::{THUMB, Tag, back},
        rolodex::Face,
        surface::Flat,
    },
    sound::Noise,
    windows::{AppWindow, Spot},
};
use defenestrate_world::{
    camera::Camera,
    clerk::plain,
    gun::{Gun, arrival},
    hands::Item,
    map::{self as sheet, Plan, Pose, Sheet, Side, Visit, lay_out, path_of},
    room::{Place, Room},
    scan,
    workspace::RoomId,
};
use glam::vec2;

const KEY_ESC: u32 = 1;
const KEY_ENTER: u32 = 28;
const KEY_KEYPAD_ENTER: u32 = 96;
const KEY_UP: u32 = 103;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_DOWN: u32 = 108;

/// Seconds to unfold it, and to fold it again.
const UNFOLD: f32 = 0.6;
const FOLD: f32 = 0.4;
/// How many windows a tag names.
const ROWS: usize = 6;
/// How far in front of the sheet the tag is, in its units.
const RAISED: f32 = 40.0;

#[derive(Default)]
pub struct Map {
    /// How far it is open, from 0 to 1.
    open: f32,
    /// The room you point at, by the mouse or the keys, by its place on the sheet.
    picked: Option<usize>,
    /// You moved the mouse since you last pressed a key.
    pointing: bool,
    /// What you tried that was not there, until you fold it.
    gone: Vec<RoomId>,
}

/// A window that is in a room: on a wall there, or on a monitor at home.
enum Where {
    Wall(usize),
    Desk(Place),
}

impl App {
    pub fn at_map(&self) -> bool {
        self.focus.on() == Some(&Subject::Map)
    }

    pub fn open_map(&mut self) {
        // It names apps as their cards do.
        self.find_rolodex();
        self.map.picked = None;
        self.map.pointing = false;
        self.map.gone.clear();
        self.focus.stand(Subject::Map);
        self.cursor = vec2(0.5, 0.5);
        self.notice = None;
        self.sounds.play(Noise::Flatten);
        self.stale = true;
    }

    /// Fold it again, and keep it in your hands.
    pub fn fold_map(&mut self) {
        if self.at_map() {
            self.sounds.play(Noise::Flatten);
            self.release();
        }
    }

    /// Nobody outside sees it, and it is folded when you are back.
    pub fn put_map_away(&mut self) {
        if self.at_map() {
            self.focus.release(&self.camera);
        }
        self.map.open = 0.0;
        self.map.gone.clear();
    }

    /// The windows in each room, in the order they were opened.
    fn rooms_with_windows(&self) -> Vec<(RoomId, Vec<(Id, Where)>)> {
        let mut rooms: Vec<(RoomId, Vec<(Id, Where)>)> = Vec::new();
        for window in &self.windows {
            // A dialog goes where its window goes, and one on its way out is gone.
            if !matches!(window.spot, Spot::Wall(_) | Spot::Display(_)) || window.thrown.is_some() {
                continue;
            }
            let at = match window.spot {
                Spot::Wall(slot) => Where::Wall(slot),
                Spot::Display(id) => match self.displays.place(id) {
                    Some(place) => Where::Desk(place),
                    None => continue,
                },
                _ => continue,
            };
            match rooms.iter_mut().find(|(room, _)| *room == window.room) {
                Some((_, all)) => all.push((window.id, at)),
                None => rooms.push((window.room.clone(), vec![(window.id, at)])),
            }
        }
        rooms
    }

    /// The map as it is now.
    pub fn map_sheet(&self) -> Sheet {
        let home = scan::home();
        let rooms = self.rooms_with_windows();
        let ids = sheet::rooms(
            home.as_deref(),
            &self.room.id,
            rooms.iter().map(|(id, _)| id),
        );
        let visits: Vec<Visit> = (ids.into_iter())
            .map(|id| {
                let windows = rooms.iter().find(|(room, _)| *room == id);
                let windows = windows.map_or(&[][..], |(_, all)| &all[..]);
                let slots: Vec<usize> = (windows.iter())
                    .filter_map(|(_, at)| match at {
                        Where::Wall(slot) => Some(*slot),
                        Where::Desk(_) => None,
                    })
                    .collect();
                let desk: Vec<Place> = (windows.iter())
                    .filter_map(|(_, at)| match at {
                        Where::Desk(place) => Some(*place),
                        Where::Wall(_) => None,
                    })
                    .collect();
                let is_home = id.dir().is_some() && id.dir() == home.as_deref();
                let plan = if id == self.room.id {
                    let walls: Vec<Place> = (slots.iter())
                        .map(|slot| self.room.slots[slot % self.room.slots.len()])
                        .collect();
                    Plan::of(&self.room, &walls, &desk)
                } else {
                    match &id {
                        RoomId::Workspace(which) => Plan::of_workspace(*which, &slots),
                        RoomId::Dir(_) => Plan::of_dir(is_home, &slots, &desk),
                        // Nothing of it is on the map.
                        RoomId::Roof => Plan::of(&Room::roof(), &[], &[]),
                        // Only on it while you are there, as no window hangs in it.
                        RoomId::Servers => Plan::of(&self.room, &[], &[]),
                    }
                };
                Visit {
                    here: id == self.room.id,
                    gone: self.map.gone.contains(&id),
                    home: is_home,
                    windows: windows.len(),
                    plan,
                    id,
                }
            })
            .collect();
        lay_out(&visits)
    }

    fn map_pose(&self, open: f32) -> Pose {
        self.arms.hold_map(&self.camera, open, self.view_size())
    }

    /// The room under the mouse.
    fn room_under_mouse(&self, sheet: &Sheet) -> Option<usize> {
        let pose = self.map_pose(self.map.open);
        let way = self.camera.through(self.cursor, self.view_size());
        sheet.at(pose.pointed(self.camera.at, way)?)
    }

    pub fn point_at_map(&mut self) {
        self.map.pointing = true;
        self.stale = true;
    }

    /// What you point at now.
    fn picked_on(&self, sheet: &Sheet) -> Option<usize> {
        if self.map.open < 1.0 {
            return None;
        }
        if self.map.pointing {
            return self.room_under_mouse(sheet);
        }
        self.map.picked.filter(|i| *i < sheet.stops.len())
    }

    pub fn click_map(&mut self) {
        // Nor does the second half of a double click.
        if self.map.open < 1.0 {
            return;
        }
        let sheet = self.map_sheet();
        match self.room_under_mouse(&sheet) {
            Some(index) => self.go_on_map(&sheet, index),
            None => self.fold_map(),
        }
    }

    pub fn map_key(&mut self, code: u32) {
        let sheet = self.map_sheet();
        match code {
            KEY_ESC => self.fold_map(),
            KEY_ENTER | KEY_KEYPAD_ENTER => {
                if let Some(index) = self.picked_on(&sheet) {
                    self.go_on_map(&sheet, index);
                }
            }
            KEY_UP | KEY_LEFT => self.step_on_map(&sheet, -1),
            KEY_DOWN | KEY_RIGHT => self.step_on_map(&sheet, 1),
            _ => {}
        }
    }

    pub fn map_wheel(&mut self, y: f64) {
        let by = self.hands.turn(y);
        if by != 0 {
            let sheet = self.map_sheet();
            self.step_on_map(&sheet, by);
        }
    }

    /// To the next room in the order of the map, or the one before, starting where you are.
    fn step_on_map(&mut self, sheet: &Sheet, by: isize) {
        let count = sheet.stops.len() as isize;
        if count == 0 || self.map.open < 1.0 {
            return;
        }
        let from = self
            .picked_on(sheet)
            .or(sheet.stops.iter().position(|stop| stop.here));
        let from = from.map_or(if by > 0 { -1 } else { 0 }, |i| i as isize);
        self.map.picked = Some((from + by).rem_euclid(count) as usize);
        self.map.pointing = false;
        self.stale = true;
    }

    fn go_on_map(&mut self, sheet: &Sheet, index: usize) {
        let Some(stop) = sheet.stops.get(index) else {
            return;
        };
        if stop.here {
            return self.fold_map();
        }
        let id = stop.id.clone();
        match self.look_into(&id) {
            Ok(room) => {
                self.fold_map();
                self.travel(room);
            }
            Err(why) => {
                // It stays open, with the room struck out.
                self.sounds.play(Noise::Refused);
                self.map.gone.push(id);
                self.notice(why);
            }
        }
    }

    /// Go there as if through the portal from home, with that portal behind you.
    fn travel(&mut self, room: Room) {
        self.sounds.play(Noise::Portal);
        self.bolt = None;
        if room.home.is_some() {
            // Which is where that portal leads, and so needs none.
            let landing = Camera::entering(&room);
            return self.land(room, landing);
        }
        // As the gun would see them there.
        let hung = self.hanging_in(&room);
        let spot = arrival(&room, &hung);
        self.gate = Some(Gate::new(Gun::Home, room.id.clone(), spot));
        let landing = spot.after(&room);
        self.land(room, landing);
    }

    /// Move it on by `dt` seconds.
    pub fn work_map(&mut self, dt: f32) {
        // Whatever came to your hands meanwhile folds it.
        if self.at_map() && self.hands.held() != Item::Map {
            self.release();
        }
        let up = self.at_map() && self.hands.shown() == Item::Map;
        let by = if up { dt / UNFOLD } else { -dt / FOLD };
        self.map.open = (self.map.open + by).clamp(0.0, 1.0);
        if !self.at_map() && self.map.open == 0.0 {
            self.map.gone.clear();
        }
    }

    /// Whether it is on its way open or shut.
    pub fn unfolding(&self) -> bool {
        let up = self.at_map() && self.hands.shown() == Item::Map;
        self.map.open != up as u8 as f32
    }

    pub fn map_caption(&self) -> Option<String> {
        if let Some((news, _)) = &self.notice {
            return Some(news.clone());
        }
        Some("Click a room to go there, Esc to fold it".into())
    }

    /// What goes on the tag beside this room.
    fn map_tag(&self, sheet: &Sheet, index: usize) -> (Tag, Vec<Id>) {
        let stop = &sheet.stops[index];
        let rooms = self.rooms_with_windows();
        let windows = rooms.into_iter().find(|(id, _)| *id == stop.id);
        let windows = windows.map(|(_, all)| all).unwrap_or_default();
        let home = scan::home();
        let rows: Vec<(String, String, Id)> = (windows.iter().take(ROWS))
            .filter_map(|(id, at)| {
                let window = self.window(*id)?;
                let (app, title) = self.names(window);
                let title = match at {
                    Where::Desk(_) => match window.spot {
                        Spot::Display(display) => {
                            let number = self.displays.number(display);
                            format!("Display {number}: {title}")
                        }
                        _ => title,
                    },
                    Where::Wall(_) => title,
                };
                Some((app, title, *id))
            })
            .collect();
        let ids = rows.iter().map(|row| row.2).collect();
        let tag = Tag {
            path: path_of(&stop.id, home.as_deref()),
            more: windows.len().saturating_sub(rows.len()),
            rows: rows
                .into_iter()
                .map(|(app, title, _)| (app, title))
                .collect(),
            here: stop.here,
            gone: stop.gone,
        };
        (tag, ids)
    }

    /// What an app is called, and what its window says it is.
    fn names(&self, window: &AppWindow) -> (String, String) {
        let app = crate::launcher::app_id(window);
        let named = app.as_deref().and_then(|id| self.app_named(id));
        let app = named.or(app).unwrap_or_default();
        let title = window.own_title().unwrap_or_default();
        (plain(&app, 30), plain(&title, 60))
    }

    pub fn map_contents(&self, contents: &mut Contents) {
        if self.hands.shown() != Item::Map || self.arms.away() {
            return;
        }
        let pose = self.map_pose(self.map.open);
        let sheet = (self.map.open > 0.0).then(|| Box::new(self.map_sheet()));
        for piece in pose.pieces(self.camera.at) {
            let face = match (piece.side, &sheet) {
                (Side::Panel(panel), Some(sheet)) => Face::Map {
                    sheet: sheet.clone(),
                    panel,
                },
                (Side::Cover(fold), _) => Face::MapCover(fold),
                _ => {
                    back(&mut contents.props, &piece.quad);
                    continue;
                }
            };
            contents.faces.push((piece.quad, face));
        }
        let Some(sheet) = sheet.filter(|_| self.at_map()) else {
            return;
        };
        let Some(index) = self.picked_on(&sheet) else {
            return;
        };
        let (from, size) = sheet.stops[index].area(sheet.name);
        let around = pose.over(from.as_vec2(), size.as_vec2(), 1.0);
        outline(&mut contents.props, &around);
        let (tag, ids) = self.map_tag(&sheet, index);
        let size = tag.size();
        let at = sheet.tag_at(index, size);
        // In front of every panel, however they are turned.
        contents
            .faces
            .push((pose.over(at, size, RAISED), Face::MapTag(tag)));
        for (row, id) in ids.into_iter().enumerate() {
            let Some(window) = self.window(id) else {
                continue;
            };
            let (slot, room) = THUMB;
            let pixels = window.pixels();
            let fits = (room.x / pixels.x).min(room.y / pixels.y);
            let shown = pixels * fits;
            let top_left = at + crate::render::map::Tag::row(row) + slot + (room - shown) / 2.0;
            contents.leaves.push(Leaf {
                quad: pose.over(top_left, shown, RAISED + 2.0),
                texture: window.picture.as_ref().and_then(Flat::id),
                framed: false,
            });
        }
    }

    /// The map as it lies in the bag.
    pub fn lying_map(&self, contents: &mut Contents, quad: &defenestrate_world::room::Quad) {
        let pose = Pose::lying(quad);
        for piece in pose.pieces(self.camera.at) {
            match piece.side {
                Side::Cover(fold) => contents.faces.push((piece.quad, Face::MapCover(fold))),
                _ => back(&mut contents.props, &piece.quad),
            }
        }
    }
}

#[cfg(test)]
impl App {
    /// Where on the picture, from 0 to 1, this point of the open sheet is.
    pub fn on_map(&self, on: glam::Vec2) -> glam::Vec2 {
        let pose = self.map_pose(1.0);
        let at = pose.over(on, glam::Vec2::ZERO, 0.0).centre;
        let ndc = self
            .camera
            .view_projection(self.view_size())
            .project_point3(at);
        vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0
    }

    pub fn map_open(&self) -> f32 {
        self.map.open
    }

    pub fn map_pointed(&self) -> Option<usize> {
        self.picked_on(&self.map_sheet())
    }
}
