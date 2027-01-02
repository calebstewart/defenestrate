//! The map in your bag: which rooms have windows, where they are on a sheet of paper, and
//! how that sheet unfolds from a booklet in your hand.
//!
//! On the sheet, lengths are in units of its own, from its top left and down. The sheet is
//! four panels side by side, folded like an accordion and then once across the middle.
//! Nothing here is ever written to disk.

use crate::{
    aim::onto,
    camera::{Camera, HALF_WIDTH},
    carry::Arms,
    hands::{NEARER, basis},
    room::{Place, Quad, Room},
    scan::{Entry, Kind, Listing},
    workspace::{RoomId, Workspace},
};
use glam::{IVec2, Vec2, Vec3, ivec2, vec2, vec3};
use std::{
    collections::BTreeMap,
    f32::consts::PI,
    path::{Component, Path},
};

/// One panel of the sheet, and how many there are side by side.
pub const PANEL: Vec2 = vec2(280.0, 900.0);
pub const PANELS: usize = 4;
pub const SHEET: Vec2 = vec2(PANEL.x * PANELS as f32, PANEL.y);
/// The booklet it folds into: one panel, folded across the middle.
pub const BOOKLET: Vec2 = vec2(PANEL.x, PANEL.y / 2.0);
/// Where the title is, above everything else.
pub const TITLE: f32 = 74.0;
const MARGIN: f32 = 36.0;

/// A metre of floor on a room's plan.
const PLAN: f32 = 9.0;
/// How wide a room's column is, and how high its names are, before it all is made to fit.
const COLUMN: f32 = 150.0;
const NAME: f32 = 24.0;
/// Room above a plan for the directories on the way there, and below it for its name.
const ABOVE: f32 = 26.0;
const BELOW: f32 = 34.0;
/// Between one level of the tree and the next.
const GAP: f32 = 44.0;
/// Above the workspaces, for their heading.
const STRIP: f32 = 46.0;
/// It gets no larger than this, with few rooms, nor names smaller than so many units.
const LARGEST: f32 = 1.8;
const SMALLEST_NAME: i32 = 13;

/// A room seen from above: its size, and where windows hang in it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Plan {
    pub size: IVec2,
    /// From the plan's top left, and their size: those on its walls and on the desk.
    pub panes: Vec<(IVec2, IVec2)>,
}

impl Plan {
    /// The plan of this room, with these windows on its walls and these on the desk.
    pub fn of(room: &Room, walls: &[Place], desk: &[Place]) -> Plan {
        let floor = room.floor;
        let size = floor.size() * PLAN;
        let on_plan = |at: Vec3| (vec2(at.x, at.z) - floor.from) * PLAN;
        let mut panes = Vec::new();
        for place in walls {
            let at = on_plan(place.centre);
            let normal = place.normal();
            let long = (place.size.x * PLAN).max(8.0);
            let (from, pane) = if normal.z.abs() > normal.x.abs() {
                // Facing +z it is on the front wall, at the top of the plan.
                let y = if normal.z > 0.0 { 0.0 } else { size.y };
                (vec2(at.x - long / 2.0, y - 3.0), vec2(long, 6.0))
            } else {
                let x = if normal.x > 0.0 { 0.0 } else { size.x };
                (vec2(x - 3.0, at.y - long / 2.0), vec2(6.0, long))
            };
            panes.push((from.round().as_ivec2(), pane.round().as_ivec2()));
        }
        for place in desk {
            let at = on_plan(place.centre);
            panes.push(((at - vec2(6.0, 4.0)).round().as_ivec2(), ivec2(12, 8)));
        }
        Plan {
            size: size.round().as_ivec2(),
            panes,
        }
    }

    /// One of a directory that is not the room you are in, with windows in these spots
    /// and, at home, these on the desk.
    pub fn of_dir(home: bool, slots: &[usize], desk: &[Place]) -> Plan {
        let room = any_room(home);
        let walls: Vec<Place> = slots
            .iter()
            .map(|slot| room.slots[slot % room.slots.len()])
            .collect();
        Plan::of(&room, &walls, desk)
    }

    pub fn of_workspace(which: Workspace, slots: &[usize]) -> Plan {
        let room = Room::workspace(which, "/".into());
        let walls: Vec<Place> = slots
            .iter()
            .map(|slot| room.slots[slot % room.slots.len()])
            .collect();
        Plan::of(&room, &walls, &[])
    }
}

/// A room like any other, with a lift and so every spot for a window there is.
fn any_room(home: bool) -> Room {
    let entries = (0..8).map(|i| Entry {
        name: format!("d{i}").into(),
        kind: Kind::Dir,
    });
    Room::new(&Listing {
        path: "/".into(),
        entries: entries.collect(),
        crowded_above: false,
        home,
    })
}

/// A room that goes on the map.
#[derive(Debug, Clone)]
pub struct Visit {
    pub id: RoomId,
    pub plan: Plan,
    /// How many windows there are in it.
    pub windows: usize,
    /// It is your home directory.
    pub home: bool,
    /// You are in it.
    pub here: bool,
    /// It was not there when you tried to go.
    pub gone: bool,
}

/// A room on the sheet.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Stop {
    pub id: RoomId,
    /// What is written under it, and above it on the way there.
    pub name: String,
    pub via: String,
    pub home: bool,
    /// Its plan's top left, and its size.
    pub at: IVec2,
    pub size: IVec2,
    /// Lit panes, from the sheet's top left.
    pub panes: Vec<(IVec2, IVec2)>,
    pub windows: usize,
    pub here: bool,
    pub gone: bool,
}

impl Stop {
    /// Where a click on it counts: its plan, and the name below.
    pub fn area(&self, name: i32) -> (IVec2, IVec2) {
        let edge = IVec2::splat((self.size.x / 6).clamp(2, 8));
        (self.at - edge, self.size + edge * 2 + ivec2(0, name + 4))
    }

    pub fn workspace(&self) -> Option<Workspace> {
        self.id.workspace()
    }
}

/// A directory on the way, where paths part.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Dot {
    pub at: IVec2,
    pub name: String,
}

/// All of the map, as it is printed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Sheet {
    /// Those of the directories in the order of the tree, then the workspaces. The
    /// arrows go through them in this order.
    pub stops: Vec<Stop>,
    pub dots: Vec<Dot>,
    /// Footpaths, each through these points.
    pub paths: Vec<Vec<IVec2>>,
    /// How high names are.
    pub name: i32,
    /// Where the workspaces' heading is, if there are any.
    pub strip: Option<IVec2>,
}

/// A directory on its way to the sheet.
struct Branch {
    name: String,
    via: String,
    visit: Option<usize>,
    children: Vec<Branch>,
}

#[derive(Default)]
struct Trie {
    visit: Option<usize>,
    children: BTreeMap<String, Trie>,
}

impl Trie {
    fn insert(&mut self, path: &Path, visit: usize) {
        let mut at = self;
        for part in path.components() {
            if let Component::Normal(name) = part {
                let name = name.to_string_lossy().into_owned();
                at = at.children.entry(name).or_default();
            }
        }
        at.visit = Some(visit);
    }

    /// What is left once every directory that is neither a room on the map nor a place
    /// where paths part is only a name on the way.
    fn branch(&self, name: String, mut via: Vec<String>) -> Branch {
        if self.visit.is_none() && self.children.len() == 1 {
            let (child, below) = self.children.iter().next().expect("there is one");
            via.push(name);
            return below.branch(child.clone(), via);
        }
        let via = joined(&via);
        Branch {
            name,
            via,
            visit: self.visit,
            children: (self.children.iter())
                .map(|(name, below)| below.branch(name.clone(), Vec::new()))
                .collect(),
        }
    }
}

/// Directories on the way, as a path that leads on: `git/src/`, or `/` for the root.
fn joined(parts: &[String]) -> String {
    let Some(first) = parts.first() else {
        return String::new();
    };
    let rest: Vec<&str> = (parts.iter().map(String::as_str))
        .filter(|part| *part != "/")
        .collect();
    let lead = if first == "/" { "/" } else { "" };
    if rest.is_empty() {
        return lead.into();
    }
    format!("{lead}{}/", rest.join("/"))
}

/// Laid out before it is made to fit: centres of columns, tops of levels.
struct Drawing {
    stops: Vec<(usize, Vec2, String, String)>,
    dots: Vec<(Vec2, String)>,
    paths: Vec<Vec<Vec2>>,
    columns: usize,
    levels: Vec<f32>,
}

impl Drawing {
    /// Put this branch in its column, below the level `depth`. Returns its top middle, and
    /// where a path out of it starts.
    fn place(&mut self, branch: &Branch, depth: usize, visits: &[Visit]) -> (Vec2, Vec2) {
        let first = self.columns;
        let mut ends = Vec::new();
        for child in &branch.children {
            ends.push(self.place(child, depth + 1, visits));
        }
        if branch.children.is_empty() {
            self.columns += 1;
        }
        let x = (first as f32 + self.columns as f32) / 2.0 * COLUMN;
        let top = self.levels[depth] + ABOVE;
        let (middle, out) = match branch.visit {
            Some(index) => {
                let high = visits[index].plan.size.y as f32;
                let name = branch.name.clone();
                let at = vec2(x, top);
                self.stops.push((index, at, name, branch.via.clone()));
                (at, vec2(x, top + high + BELOW))
            }
            None => {
                let at = vec2(x, top + 10.0);
                self.dots
                    .push((at, format!("{}{}", branch.via, branch.name)));
                (at, at + vec2(0.0, 8.0))
            }
        };
        // Down from here, along, and down into each.
        let bend = self.levels[depth + 1] - GAP / 2.0;
        for (to, _) in ends {
            let bend = bend.max(out.y + 4.0);
            self.paths
                .push(vec![out, vec2(out.x, bend), vec2(to.x, bend), to]);
        }
        (middle, out)
    }
}

/// How deep each branch goes, and the highest plan at each depth.
fn heights(branch: &Branch, depth: usize, visits: &[Visit], into: &mut Vec<f32>) {
    if into.len() <= depth {
        into.resize(depth + 1, 20.0);
    }
    let high = branch.visit.map_or(20.0, |i| visits[i].plan.size.y as f32);
    into[depth] = into[depth].max(high);
    for child in &branch.children {
        heights(child, depth + 1, visits, into);
    }
}

/// Lay out these rooms. `home` is at the top, if it is on the map.
pub fn lay_out(visits: &[Visit]) -> Sheet {
    let mut trie = Trie::default();
    let mut spaces = Vec::new();
    for (index, visit) in visits.iter().enumerate() {
        match &visit.id {
            RoomId::Dir(path) => trie.insert(path, index),
            RoomId::Workspace(_) | RoomId::Servers => spaces.push(index),
            // See `rooms`.
            RoomId::Roof => {}
        }
    }
    spaces.sort_by_key(|i| visits[*i].id.workspace());
    let tree = (!trie.children.is_empty() || trie.visit.is_some())
        .then(|| trie.branch("/".into(), Vec::new()));

    let mut high = Vec::new();
    if let Some(tree) = &tree {
        heights(tree, 0, visits, &mut high);
    }
    let mut levels = vec![0.0];
    for high in &high {
        let last = *levels.last().expect("one at least");
        levels.push(last + ABOVE + high + BELOW + GAP);
    }
    levels.push(*levels.last().expect("one at least") + GAP);
    let mut drawing = Drawing {
        stops: Vec::new(),
        dots: Vec::new(),
        paths: Vec::new(),
        columns: 0,
        levels,
    };
    if let Some(tree) = &tree {
        drawing.place(tree, 0, visits);
    }
    let tree_bottom = match &tree {
        Some(_) => drawing.levels[high.len()] - GAP,
        None => 0.0,
    };
    let strip = (!spaces.is_empty()).then(|| {
        let top = if tree.is_some() {
            tree_bottom + GAP
        } else {
            0.0
        };
        vec2(0.0, top)
    });
    if let Some(strip) = strip {
        for (column, index) in spaces.iter().enumerate() {
            let at = vec2((column as f32 + 0.5) * COLUMN, strip.y + STRIP);
            drawing
                .stops
                .push((*index, at, String::new(), String::new()));
        }
    }
    let wide = drawing.columns.max(spaces.len()).max(1) as f32 * COLUMN;
    let deep = match strip {
        Some(strip) => strip.y + STRIP + 90.0 + 20.0,
        None => tree_bottom,
    }
    .max(1.0);

    let room = SHEET - vec2(2.0 * MARGIN, 2.0 * MARGIN + TITLE);
    let zoom = (room.x / wide).min(room.y / deep).min(LARGEST);
    let offset = vec2(MARGIN + (room.x - wide * zoom) / 2.0, MARGIN + TITLE);
    let fit = |at: Vec2| (offset + at * zoom).round().as_ivec2();
    let scale = |size: IVec2| (size.as_vec2() * zoom).round().as_ivec2().max(IVec2::ONE);

    // The directories first, in the order of the tree, then the workspaces.
    drawing.stops.sort_by_key(|(index, at, ..)| {
        let space = visits[*index].id.workspace().is_some();
        (space, (at.y * 10.0) as i32, (at.x * 10.0) as i32)
    });
    let stops = (drawing.stops.iter())
        .map(|(index, at, name, via)| {
            let visit = &visits[*index];
            let size = scale(visit.plan.size);
            let top_left = fit(*at) - ivec2(size.x / 2, 0);
            let panes = (visit.plan.panes.iter())
                .map(|(from, pane)| (top_left + scale(*from), scale(*pane)))
                .collect();
            Stop {
                id: visit.id.clone(),
                name: name.clone(),
                via: via.clone(),
                home: visit.home,
                at: top_left,
                size,
                panes,
                windows: visit.windows,
                here: visit.here,
                gone: visit.gone,
            }
        })
        .collect();
    Sheet {
        stops,
        dots: (drawing.dots.iter())
            .map(|(at, name)| Dot {
                at: fit(*at),
                name: name.clone(),
            })
            .collect(),
        paths: (drawing.paths.iter())
            .map(|path| path.iter().map(|at| fit(*at)).collect())
            .collect(),
        name: ((NAME * zoom).round() as i32).max(SMALLEST_NAME),
        strip: strip.map(fit),
    }
}

impl Sheet {
    /// The room at this point of the sheet.
    pub fn at(&self, on: Vec2) -> Option<usize> {
        let on = on.round().as_ivec2();
        self.stops.iter().position(|stop| {
            let (from, size) = stop.area(self.name);
            on.cmpge(from).all() && on.cmplt(from + size).all()
        })
    }

    /// Where a tag of this size goes beside a room: its top left.
    pub fn tag_at(&self, index: usize, size: Vec2) -> Vec2 {
        let Some(stop) = self.stops.get(index) else {
            return Vec2::ZERO;
        };
        let (from, area) = stop.area(self.name);
        let (from, area) = (from.as_vec2(), area.as_vec2());
        let right = from.x + area.x + 14.0;
        let x = if right + size.x <= SHEET.x - 12.0 {
            right
        } else {
            (from.x - 14.0 - size.x).max(12.0)
        };
        let y = from.y + area.y / 2.0 - size.y / 2.0;
        vec2(x, y.clamp(12.0, (SHEET.y - size.y - 12.0).max(12.0)))
    }
}

/// How much of unfolding is lifting the booklet and opening it across the middle. The
/// rest is the accordion.
const LIFT: f32 = 1.0 / 3.0;
/// How far from flat folded paper is, so that the panels do not lie in one another.
const FOLDED: f32 = PI - 0.03;
/// How far each panel is still turned once open, so that it looks like paper.
const TILT: f32 = 0.05;
/// How wide the booklet is in your hand, as it looks.
const IN_HAND: f32 = 0.07;

/// Which side of a piece of the map you see.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// The inside of a panel, with the map on it.
    Panel(usize),
    /// The outside of the first panel.
    Cover(Fold),
    /// The outside of another panel, or of the top half while it turns.
    Back,
}

/// Which part of the cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fold {
    Top,
    Bottom,
    Whole,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub quad: Quad,
    pub side: Side,
}

/// Where the map is: its middle, and which way each of its units goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    at: Vec3,
    right: Vec3,
    up: Vec3,
    /// Out of the sheet, towards you when it is open.
    out: Vec3,
    /// From 0, folded, to 1, open.
    pub open: f32,
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Turned about the vertical.
fn turned(v: Vec3, by: f32) -> Vec3 {
    let (sin, cos) = by.sin_cos();
    vec3(v.x * cos + v.z * sin, v.y, -v.x * sin + v.z * cos)
}

/// The middle of the booklet, where the sheet's middle is the origin and y is up.
const BOOKLET_MIDDLE: Vec3 = vec3(-PANEL.x / 2.0, -PANEL.y / 4.0, 0.0);

impl Pose {
    /// Lying in the bag, filling this.
    pub fn lying(on: &Quad) -> Pose {
        let out = on.down.cross(on.across).normalize_or(Vec3::Y);
        let scale = on.across.length() / BOOKLET.x;
        let right = on.across.normalize_or(Vec3::X) * scale;
        let up = -on.down.normalize_or(Vec3::Z) * scale;
        Pose {
            at: on.centre - right * BOOKLET_MIDDLE.x - up * BOOKLET_MIDDLE.y,
            right,
            up,
            out: out * scale,
            open: 0.0,
        }
    }

    fn point(&self, own: Vec3) -> Vec3 {
        self.at + self.way(own)
    }

    fn way(&self, own: Vec3) -> Vec3 {
        self.right * own.x + self.up * own.y + self.out * own.z
    }

    /// Something flat on it, from its left edge `left`, along `across` and down `down`.
    fn piece(&self, left: Vec3, across: Vec3, down: Vec3, side: Side) -> Piece {
        Piece {
            quad: Quad {
                centre: self.point(left + across / 2.0 + down / 2.0),
                across: self.way(across),
                down: self.way(down),
            },
            side,
        }
    }

    /// The four panels, as they are now, once the booklet is open across the middle:
    /// the left edge of each, and which way it goes.
    fn panels(&self) -> [(Vec3, Vec3); PANELS] {
        let unfolding = ((self.open - LIFT) / (1.0 - LIFT)).clamp(0.0, 1.0);
        let folded = |from: f32| 1.0 - smooth((unfolding - from) / 0.5);
        let angle = |end: f32, share: f32| mix(end, FOLDED, share);
        let second = (vec3(-PANEL.x, 0.0, 0.0), vec3(PANEL.x, 0.0, 0.0));
        // The first folds over the second, in front; the third behind it, and the
        // fourth back over the third.
        let first = turned(second.1, angle(TILT, folded(0.0)));
        let third = turned(second.1, angle(TILT, folded(0.25)));
        let fourth = turned(third, -angle(2.0 * TILT, folded(0.5)));
        let at_third = second.0 + second.1;
        [
            (second.0 - first, first),
            second,
            (at_third, third),
            (at_third + third, fourth),
        ]
    }

    /// What there is of it to see from `eye`, and which side of each.
    pub fn pieces(&self, eye: Vec3) -> Vec<Piece> {
        let down = vec3(0.0, -PANEL.y, 0.0);
        let shows = |piece: &Piece| {
            let normal = piece.quad.down.cross(piece.quad.across);
            normal.dot(eye - piece.quad.centre) > 0.0
        };
        // Seen from behind, a side reads the other way round.
        let or_back = |piece: Piece, back: Side| {
            if shows(&piece) {
                piece
            } else {
                Piece {
                    quad: Quad {
                        across: -piece.quad.across,
                        ..piece.quad
                    },
                    side: back,
                }
            }
        };
        if self.open < LIFT {
            let bottom = self.piece(
                vec3(-PANEL.x, 0.0, 0.0),
                vec3(PANEL.x, 0.0, 0.0),
                down / 2.0,
                Side::Cover(Fold::Bottom),
            );
            // The top half turns up from behind the bottom one.
            let angle = FOLDED * (1.0 - smooth(self.open / LIFT));
            let up = vec3(0.0, angle.cos(), -angle.sin()) * BOOKLET.y;
            let top = self.piece(
                vec3(-PANEL.x, 0.0, 0.0) + up,
                vec3(PANEL.x, 0.0, 0.0),
                -up,
                Side::Cover(Fold::Top),
            );
            let top = if shows(&top) {
                top
            } else {
                Piece {
                    side: Side::Back,
                    ..top
                }
            };
            return vec![top, or_back(bottom, Side::Back)];
        }
        let top = vec3(0.0, PANEL.y / 2.0, 0.0);
        let mut pieces: Vec<Piece> = (self.panels().iter().enumerate())
            .map(|(i, (left, across))| {
                let piece = self.piece(*left + top, *across, down, Side::Panel(i));
                let back = if i == 0 {
                    Side::Cover(Fold::Whole)
                } else {
                    Side::Back
                };
                or_back(piece, back)
            })
            .collect();
        // Those behind first, for what is see-through at the edges.
        pieces.sort_by(|a, b| {
            let far = |p: &Piece| p.quad.centre.distance_squared(eye);
            far(b).total_cmp(&far(a))
        });
        pieces
    }

    /// The inside of each panel.
    fn panel_quads(&self) -> [Quad; PANELS] {
        let top = vec3(0.0, PANEL.y / 2.0, 0.0);
        let down = vec3(0.0, -PANEL.y, 0.0);
        self.panels()
            .map(|(left, across)| self.piece(left + top, across, down, Side::Back).quad)
    }

    /// The point of the sheet you look at along `way`, once it is open.
    pub fn pointed(&self, eye: Vec3, way: Vec3) -> Option<Vec2> {
        if self.open < 1.0 {
            return None;
        }
        let quads = self.panel_quads();
        let hits = quads.iter().enumerate().filter_map(|(i, quad)| {
            // A little wider, so that nothing slips through a crease.
            let wider = Quad {
                across: quad.across * 1.02,
                ..*quad
            };
            let (uv, far) = onto(eye, way, &wider)?;
            let x = ((uv.x - 0.5) * 1.02 + 0.5).clamp(0.0, 1.0);
            Some((vec2((i as f32 + x) * PANEL.x, uv.y * PANEL.y), far))
        });
        hits.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(on, _)| on)
    }

    /// Something flat in front of the open sheet: from `from` on it, this large, and
    /// `raised` units nearer to you.
    pub fn over(&self, from: Vec2, size: Vec2, raised: f32) -> Quad {
        let middle = from + size / 2.0;
        let panel = ((middle.x / PANEL.x).floor() as usize).min(PANELS - 1);
        let quad = self.panel_quads()[panel];
        let uv = vec2(middle.x / PANEL.x - panel as f32, middle.y / PANEL.y);
        let normal = quad.down.cross(quad.across).normalize_or_zero();
        Quad {
            centre: quad.centre
                + quad.across * (uv.x - 0.5)
                + quad.down * (uv.y - 0.5)
                + normal * raised * self.out.length(),
            across: quad.across * (size.x / PANEL.x),
            down: quad.down * (size.y / PANEL.y),
        }
    }

    /// How large a unit of the sheet is.
    pub fn unit(&self) -> f32 {
        self.right.length()
    }
}

impl Arms {
    /// Where the map is while you hold it: folded low on your left if `open` is 0, open in
    /// front of you if it is 1. `view` is the picture's size.
    pub fn hold_map(&self, camera: &Camera, open: f32, view: Vec2) -> Pose {
        let sway = self.sway();
        let lifted = smooth(open / LIFT);
        // As far as it looks, in front of you.
        const AWAY: f32 = 0.5;
        let wide = 2.0 * AWAY * HALF_WIDTH;
        let high = wide * view.y / view.x;
        let open_scale = (wide * 0.94 / SHEET.x).min(high * 0.86 / SHEET.y);
        let scale = mix(IN_HAND / BOOKLET.x, open_scale, lifted);
        let lowered = 0.34 * sway.lowered;
        let hand = vec3(
            -0.19 + 0.012 * sway.side,
            -0.17 - 0.008 * sway.step - lowered,
            0.4,
        );
        let front = vec3(0.0, -lowered, AWAY);
        let to = hand.lerp(front, lifted);
        // Turned towards the middle of the picture, and leaning back a little.
        let (sin, cos) = mix(0.35, 0.0, lifted).sin_cos();
        let right = vec3(cos, 0.0, sin);
        let towards = vec3(sin, 0.0, -cos);
        let (lean_sin, lean_cos) = mix(0.25, 0.0, lifted).sin_cos();
        let up = Vec3::Y * lean_cos - towards * lean_sin;
        let out = towards * lean_cos + Vec3::Y * lean_sin;
        let anchor = BOOKLET_MIDDLE.lerp(Vec3::ZERO, lifted);
        let [x, y, z] = basis(camera);
        let seen = |v: Vec3| (x * v.x + y * v.y + z * v.z) * NEARER;
        let middle = to - (right * anchor.x + up * anchor.y) * scale;
        Pose {
            at: camera.at + seen(middle),
            right: seen(right * scale),
            up: seen(up * scale),
            out: seen(out * scale),
            open,
        }
    }
}

/// The rooms to show: home, those with windows, and the one you are in.
pub fn rooms<'a>(
    home: Option<&'a Path>,
    here: &'a RoomId,
    with_windows: impl IntoIterator<Item = &'a RoomId>,
) -> Vec<RoomId> {
    let mut all: Vec<RoomId> = home
        .map(|home| RoomId::Dir(home.to_owned()))
        .into_iter()
        .collect();
    for id in with_windows.into_iter().chain([here]) {
        // No window hangs on the roof, and it has no walls to draw.
        if *id != RoomId::Roof && !all.contains(id) {
            all.push(id.clone());
        }
    }
    all
}

/// The name of a room on its tag.
pub fn path_of(id: &RoomId, home: Option<&Path>) -> String {
    match id {
        RoomId::Workspace(which) => format!("Workspace {}", which.number()),
        RoomId::Roof => "The roof".into(),
        RoomId::Servers => "Server room".into(),
        RoomId::Dir(path) => match home.and_then(|home| path.strip_prefix(home).ok()) {
            Some(rest) if rest.as_os_str().is_empty() => "~".into(),
            Some(rest) => format!("~/{}", rest.display()),
            None => path.display().to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::EYE;
    use std::path::PathBuf;

    fn dir(path: impl Into<PathBuf>) -> RoomId {
        RoomId::Dir(path.into())
    }

    fn visit(id: RoomId, windows: usize) -> Visit {
        let slots: Vec<usize> = (0..windows).collect();
        let plan = match &id {
            RoomId::Workspace(which) => Plan::of_workspace(*which, &slots),
            RoomId::Dir(path) => Plan::of_dir(path == Path::new("/home/me"), &slots, &[]),
            RoomId::Roof => unreachable!("it is on no map"),
            RoomId::Servers => Plan::of(&crate::hall::tests::hall([9, 5]), &[], &[]),
        };
        let home = id == dir("/home/me");
        Visit {
            id,
            plan,
            windows,
            home,
            here: false,
            gone: false,
        }
    }

    fn names(sheet: &Sheet) -> Vec<(String, String)> {
        let stops = sheet.stops.iter();
        stops.map(|s| (s.via.clone(), s.name.clone())).collect()
    }

    fn inside(sheet: &Sheet) {
        for stop in &sheet.stops {
            let (from, size) = stop.area(sheet.name);
            let to = from + size;
            assert!(from.cmpge(IVec2::ZERO).all(), "{stop:?}");
            assert!(to.as_vec2().cmple(SHEET).all(), "{stop:?} is off the sheet");
            for (at, pane) in &stop.panes {
                let (near, far) = (*at, *at + *pane);
                let (low, high) = (stop.at - 6, stop.at + stop.size + 6);
                assert!(near.cmpge(low).all() && far.cmple(high).all(), "{stop:?}");
            }
        }
    }

    #[test]
    fn directories_on_the_way_are_only_names() {
        let home = PathBuf::from("/home/me");
        let sheet = lay_out(&[
            visit(dir(&home), 1),
            visit(dir(home.join("git/defenestrate/crates")), 3),
            visit(dir(home.join("git/defenestrate/src/stage")), 2),
            visit(dir(home.join("Documents/taxes")), 0),
        ]);
        inside(&sheet);
        let mut all = names(&sheet);
        all.sort();
        let want = [
            ("/home/", "me"),
            ("", "crates"),
            ("Documents/", "taxes"),
            ("src/", "stage"),
        ];
        let mut want: Vec<_> = want.map(|(a, b)| (a.to_owned(), b.to_owned())).into();
        want.sort();
        assert_eq!(all, want);
        // Paths part at git/defenestrate, which has no windows.
        let dots: Vec<_> = sheet.dots.iter().map(|dot| dot.name.as_str()).collect();
        assert_eq!(dots, ["git/defenestrate"]);
        let home = &sheet.stops[0];
        assert_eq!(home.id, dir("/home/me"));
        for stop in &sheet.stops[1..] {
            assert!(
                stop.at.y > home.at.y + home.size.y,
                "{stop:?} is below home"
            );
        }
        assert_eq!(sheet.paths.len(), 4);
    }

    #[test]
    fn rooms_outside_home_part_at_the_root() {
        let sheet = lay_out(&[
            visit(dir("/home/me"), 1),
            visit(dir("/tmp"), 1),
            visit(dir("/etc/nixos"), 2),
        ]);
        inside(&sheet);
        assert_eq!(
            sheet.dots.iter().map(|d| &d.name).collect::<Vec<_>>(),
            ["/"]
        );
        let mut all = names(&sheet);
        all.sort();
        assert_eq!(
            all,
            [("", "tmp"), ("etc/", "nixos"), ("home/", "me")].map(|(a, b)| (a.into(), b.into()))
        );
    }

    #[test]
    fn workspaces_come_last_in_a_row_of_their_own() {
        let two = Workspace::numbered(2).unwrap();
        let five = Workspace::numbered(5).unwrap();
        let sheet = lay_out(&[
            visit(RoomId::Workspace(five), 1),
            visit(dir("/home/me"), 0),
            visit(RoomId::Workspace(two), 3),
        ]);
        inside(&sheet);
        let ids: Vec<_> = sheet.stops.iter().map(|s| s.id.clone()).collect();
        assert_eq!(
            ids,
            [
                dir("/home/me"),
                RoomId::Workspace(two),
                RoomId::Workspace(five)
            ]
        );
        let strip = sheet.strip.unwrap();
        assert!(sheet.stops[1].at.y > strip.y && sheet.stops[1].at.y == sheet.stops[2].at.y);
        assert!(sheet.stops[1].at.x < sheet.stops[2].at.x);
        assert_eq!(sheet.stops[1].panes.len(), 3);
    }

    #[test]
    fn many_rooms_still_fit_and_can_be_told_apart() {
        let mut visits = vec![visit(dir("/home/me"), 2)];
        for i in 0..40 {
            visits.push(visit(dir(format!("/home/me/a{}/b{i}", i % 5)), 1 + i % 4));
        }
        for which in Workspace::all() {
            visits.push(visit(RoomId::Workspace(which), 2));
        }
        let sheet = lay_out(&visits);
        inside(&sheet);
        assert_eq!(sheet.stops.len(), visits.len());
        assert!(sheet.name >= SMALLEST_NAME);
        // No two overlap, so each is there to point at.
        for (i, stop) in sheet.stops.iter().enumerate() {
            let middle = (stop.at + stop.size / 2).as_vec2();
            assert_eq!(sheet.at(middle), Some(i), "{stop:?}");
        }
    }

    #[test]
    fn a_plan_has_its_windows_where_they_hang() {
        let plan = Plan::of_dir(false, &[0, 2], &[]);
        assert_eq!(plan.size, ivec2(90, 90));
        let [(front, _), (left, _)] = plan.panes[..] else {
            panic!("{plan:?}");
        };
        // The first is on the front wall, the third on the left.
        assert!(front.y < 0 && front.x > 0);
        assert!(left.x < 0 && left.y > 0);
        let home = Plan::of_dir(true, &[], &[]);
        assert!(home.size.y > plan.size.y);
    }

    #[test]
    fn a_tag_stays_on_the_sheet_beside_its_room() {
        let sheet = lay_out(&[visit(dir("/home/me"), 1), visit(dir("/home/me/x"), 1)]);
        for index in 0..2 {
            let size = vec2(330.0, 380.0);
            let at = sheet.tag_at(index, size);
            assert!(at.cmpge(Vec2::ZERO).all() && (at + size).cmple(SHEET).all());
            let (from, area) = sheet.stops[index].area(sheet.name);
            let (from, to) = (from.as_vec2(), (from + area).as_vec2());
            assert!(
                at.x >= to.x || at.x + size.x <= from.x,
                "it covers its room"
            );
        }
    }

    fn camera() -> Camera {
        Camera {
            at: vec3(0.5, EYE, 1.0),
            yaw: 0.6,
            pitch: -0.2,
        }
    }

    fn on_screen(camera: &Camera, view: Vec2, at: Vec3) -> Vec2 {
        let ndc = camera.view_projection(view).project_point3(at);
        vec2(ndc.x, ndc.y)
    }

    #[test]
    fn folded_in_your_hand_it_is_low_on_the_left_and_shows_its_cover() {
        let view = vec2(1280.0, 800.0);
        let camera = camera();
        let pose = Arms::default().hold_map(&camera, 0.0, view);
        let pieces = pose.pieces(camera.at);
        let cover = pieces.iter().find(|p| p.side == Side::Cover(Fold::Bottom));
        let middle = on_screen(&camera, view, cover.expect("the cover").quad.centre);
        assert!(middle.x < -0.3 && middle.y < -0.3, "{middle}");
    }

    #[test]
    fn unfolding_ends_square_in_front_of_you_and_points_back() {
        let view = vec2(1280.0, 800.0);
        let camera = camera();
        let arms = Arms::default();
        let mut last = None;
        for step in 0..=60 {
            let open = step as f32 / 60.0;
            let pose = arms.hold_map(&camera, open, view);
            let pieces = pose.pieces(camera.at);
            assert!(!pieces.is_empty());
            for piece in &pieces {
                let near = piece.quad.centre.distance(camera.at);
                assert!(near < crate::camera::BODY, "pokes out at {open}: {near}");
            }
            if open >= 1.0 {
                let panels = pieces.iter().filter(|p| matches!(p.side, Side::Panel(_)));
                assert_eq!(panels.count(), PANELS, "all of it faces you");
            }
            last = Some(pose);
        }
        let pose = last.unwrap();
        // The whole sheet is in the picture.
        for corner in [vec2(1.0, 1.0), vec2(SHEET.x - 1.0, SHEET.y - 1.0)] {
            let quad = pose.over(corner, Vec2::ZERO, 0.0);
            let at = on_screen(&camera, view, quad.centre);
            assert!(at.abs().cmplt(Vec2::ONE).all(), "{corner} is at {at}");
            let way = (quad.centre - camera.at).normalize();
            let back = pose.pointed(camera.at, way).expect("on the sheet");
            assert!(back.distance(corner) < 1.5, "{corner} came back as {back}");
        }
        let middle = on_screen(
            &camera,
            view,
            pose.over(SHEET / 2.0, Vec2::ZERO, 0.0).centre,
        );
        assert!(middle.length() < 0.1, "{middle}");
        // Halfway it points at nothing.
        let half = arms.hold_map(&camera, 0.5, view);
        assert_eq!(half.pointed(camera.at, camera.forward()), None);
    }

    #[test]
    fn the_rooms_are_home_those_with_windows_and_where_you_are() {
        let home = PathBuf::from("/home/me");
        let here = dir("/tmp");
        let with = [dir("/home/me/a"), dir("/home/me")];
        let all = rooms(Some(&home), &here, &with);
        assert_eq!(all, [dir("/home/me"), dir("/home/me/a"), dir("/tmp")]);
        assert_eq!(path_of(&dir("/home/me/a/b"), Some(&home)), "~/a/b");
        assert_eq!(path_of(&dir("/home/me"), Some(&home)), "~");
        assert_eq!(path_of(&dir("/tmp"), Some(&home)), "/tmp");
    }
}
