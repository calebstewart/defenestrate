//! The server room: rows of racks on either side of an aisle, with a place for each unit, and
//! the floor plan by the door.
//!
//! The gun rack at home is another thing altogether. Here a rack is 19 inches wide and 42 units
//! high.

use crate::{
    aim::{along, meets},
    camera::{BODY, Camera, EYE},
    room::{Area, DOOR, HEIGHT, Place, Room},
    units::{Kind, Side, Unit, UnitId},
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::{
    collections::{HashMap, HashSet},
    f32::consts::{FRAC_PI_2, PI},
};

/// How wide and deep a rack is, and how high.
pub const RACK: Vec2 = vec2(0.6, 1.0);
pub const TALL: f32 = 2.06;
/// One of the 42 units.
pub const UNIT: f32 = 0.04445;
pub const UNITS: u8 = 42;
/// How wide a front is: 19 inches.
pub const FRONT: f32 = 0.4826;
/// Where the lowest unit starts.
const FOOT: f32 = 0.1;

/// How many stand in a row, of the system's and of yours.
const ROW: [usize; 2] = [8, 5];
/// Between two rows back to back, and two face to face.
const GAP: f32 = 0.4;
const AISLE: f32 = 1.6;
/// Half the width of the aisle down the middle.
const MAIN: f32 = 0.9;
/// Past the ends of the rows.
const ASIDE: f32 = 0.9;
/// Where the fronts of the first row are, and the wall with the door.
const FIRST: f32 = 0.9;
const BACK: f32 = 5.0;
/// From a pair of rows to the next.
const PAIR: f32 = 2.0 * RACK.y + GAP + AISLE;

/// What holds the placard, in the lobby.
const PILLAR: Area = Area {
    from: vec2(-1.5, 2.25),
    to: vec2(-0.8, 2.55),
};
/// Two feet by one.
pub const PLACARD: Vec2 = vec2(0.61, 0.305);

/// How far a server that has failed sticks out, and one that is marked.
pub const FAILED: f32 = 0.05;
pub const MARKED: f32 = 0.12;

/// How many racks there are of each side, which says how large the room is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hall {
    racks: [usize; 2],
}

/// Which rack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rack {
    pub side: Side,
    pub number: usize,
}

impl Rack {
    pub fn row(self) -> usize {
        self.number / ROW[self.side as usize]
    }

    /// Counting from the aisle down the middle.
    fn along(self) -> usize {
        self.number % ROW[self.side as usize]
    }

    /// As on the placard, such as `A3`.
    pub fn name(self) -> String {
        format!("{}{}", letter(self.row()), self.along() + 1)
    }

    /// Everything in it that is not a server, and where: always the same.
    pub fn fittings(self) -> Vec<(Fitting, Span)> {
        let Rack { side, number } = self;
        let mut all = match (number * 5 + side as usize * 2) % 6 {
            0 => vec![
                (Fitting::Patch, Span::new(0, 2)),
                (Fitting::Guide, Span::new(2, 1)),
                (Fitting::Blank, Span::new(3, 1)),
            ],
            3 => vec![
                (Fitting::Patch, Span::new(0, 1)),
                (Fitting::Guide, Span::new(1, 1)),
                (Fitting::Vents, Span::new(2, 2)),
            ],
            odd => {
                let plate = [Fitting::Blank, Fitting::Vents][odd % 2];
                vec![(plate, Span::new(0, 4))]
            }
        };
        all.extend([
            (Fitting::Vents, Span::new(12, 1)),
            (Fitting::Console, Span::new(CONSOLE, 1)),
        ]);
        let mut top = 30;
        if self.cabled_below() {
            // Below the console, or its cables would hang in front of the screen.
            all.extend([
                (Fitting::Patch, Span::new(24, 1)),
                (Fitting::Guide, Span::new(25, 1)),
            ]);
            top = 32;
        }
        let battery = number % 3 != 1;
        let end = if battery { UNITS - 4 } else { UNITS };
        while top < end {
            let high = (end - top).min(2);
            let plate = [Fitting::Vents, Fitting::Blank][usize::from(top / 2 % 2)];
            all.push((plate, Span::new(top, high)));
            top += high;
        }
        if battery {
            all.push((Fitting::Battery, Span::new(end, 4)));
        }
        all
    }

    fn cabled_below(self) -> bool {
        self.number % 6 == 2
    }

    /// Where its servers go, from your eyes down to your hips.
    fn spans(self) -> Vec<Span> {
        let mut all = vec![Span::new(4, 8), Span::new(13, 6)];
        if self.cabled_below() {
            all.extend([Span::new(20, 4), Span::new(26, 6)]);
        } else {
            all.push(Span::new(20, 10));
        }
        all
    }
}

/// Where the console is, which is a drawer in each rack.
pub const CONSOLE: u8 = 19;

pub fn letter(row: usize) -> String {
    // Nobody has more than 26 rows, but who knows.
    let last = char::from(b'A' + (row % 26) as u8);
    match row / 26 {
        0 => last.to_string(),
        more => format!("{}{last}", letter(more - 1)),
    }
}

/// From which of its units down, and how many.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Span {
    pub top: u8,
    pub high: u8,
}

impl Span {
    fn new(top: u8, high: u8) -> Span {
        Span { top, high }
    }

    pub fn end(self) -> u8 {
        self.top + self.high
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fitting {
    /// With cables that do nothing.
    Patch,
    /// What the cables go through.
    Guide,
    Blank,
    Vents,
    Console,
    Battery,
}

/// Something that you cannot walk or look through.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Solid {
    pub floor: Area,
    pub height: f32,
}

impl Hall {
    fn new(racks: [usize; 2]) -> Hall {
        Hall {
            // An empty rack looks better than none.
            racks: racks.map(|count| count.max(1)),
        }
    }

    pub fn rows(&self) -> usize {
        let rows = |side: Side| self.racks[side as usize].div_ceil(ROW[side as usize]);
        Side::ALL.map(rows).into_iter().fold(1, usize::max)
    }

    pub fn racks(&self) -> impl Iterator<Item = Rack> + use<> {
        let racks = self.racks;
        Side::ALL.into_iter().flat_map(move |side| {
            (0..racks[side as usize]).map(move |number| Rack { side, number })
        })
    }

    /// Those in this row, from the middle out.
    pub fn in_row(&self, side: Side, row: usize) -> Vec<Rack> {
        let all = self.racks();
        all.filter(|rack| rack.side == side && rack.row() == row)
            .collect()
    }

    pub fn floor(&self) -> Area {
        let last = self.rows() - 1;
        let front = fronts(last);
        // Face to face with the wall, or with its back to it.
        let end = front - if last % 2 == 1 { AISLE } else { RACK.y + 0.05 };
        Area {
            from: vec2(-MAIN - ROW[0] as f32 * RACK.x - ASIDE, end),
            to: vec2(MAIN + ROW[1] as f32 * RACK.x + ASIDE, BACK),
        }
    }

    /// What you see of a rack's 42 units.
    pub fn front(&self, rack: Rack) -> Place {
        let row = rack.row();
        let size = vec2(FRONT, UNIT * f32::from(UNITS));
        let out = MAIN + (rack.along() as f32 + 0.5) * RACK.x;
        let x = match rack.side {
            Side::System => -out,
            Side::Yours => out,
        };
        Place {
            centre: vec3(x, FOOT + size.y / 2.0, fronts(row)),
            angle: if faces_door(row) { 0.0 } else { PI },
            size,
        }
    }

    /// Part of that.
    pub fn place(&self, rack: Rack, span: Span) -> Place {
        let front = self.front(rack);
        let high = UNIT * f32::from(span.high);
        Place {
            centre: front.point(vec2(0.5, 0.0))
                - Vec3::Y * (UNIT * f32::from(span.top) + high / 2.0),
            size: vec2(front.size.x, high),
            ..front
        }
    }

    /// The end of a row by the middle aisle, where its letter is.
    pub fn end_of_row(&self, side: Side, row: usize) -> Option<Place> {
        let first = self.in_row(side, row).first().copied()?;
        let front = self.front(first);
        let (x, angle) = match side {
            Side::System => (-MAIN, FRAC_PI_2),
            Side::Yours => (MAIN, -FRAC_PI_2),
        };
        Some(Place {
            centre: vec3(x, 1.47, front.centre.z - front.normal().z * RACK.y / 2.0),
            angle,
            size: vec2(0.6, 0.86),
        })
    }

    /// A row of racks, or the part of one that there is.
    pub fn block(&self, side: Side, row: usize) -> Option<Solid> {
        let racks = self.in_row(side, row);
        let (first, last) = (self.front(*racks.first()?), self.front(*racks.last()?));
        let (front, away) = (first.centre.z, -first.normal().z);
        // Nobody gets in between the backs of two rows either.
        let (a, b) = (front, front + away * (RACK.y + GAP / 2.0));
        let (x, to) = (first.centre.x, last.centre.x);
        Some(Solid {
            floor: Area {
                from: vec2(x.min(to) - RACK.x / 2.0, a.min(b)),
                to: vec2(x.max(to) + RACK.x / 2.0, a.max(b)),
            },
            height: TALL,
        })
    }

    /// The air conditioner, where your side has room for it.
    pub fn cooler(&self) -> Option<Solid> {
        let row = (0..self.rows()).find(|row| self.in_row(Side::Yours, *row).is_empty())?;
        let (front, back) = (fronts(row), if faces_door(row) { -1.0 } else { 1.0 });
        let (a, b) = (front + back * 0.1, front + back * RACK.y);
        Some(Solid {
            floor: Area {
                from: vec2(MAIN + 0.3, a.min(b)),
                to: vec2(MAIN + 2.7, a.max(b)),
            },
            height: TALL,
        })
    }

    pub fn pillar(&self) -> Solid {
        Solid {
            floor: PILLAR,
            height: HEIGHT,
        }
    }

    pub fn solids(&self) -> Vec<Solid> {
        let rows = (0..self.rows()).flat_map(|row| Side::ALL.map(|side| self.block(side, row)));
        let all = rows.flatten();
        all.chain(self.cooler()).chain([self.pillar()]).collect()
    }

    /// The small floor plan that hangs on the pillar.
    pub fn placard(&self) -> Place {
        Place {
            centre: vec3(PILLAR.middle().x, 1.505, PILLAR.to.y + 0.018),
            angle: 0.0,
            size: PLACARD,
        }
    }

    /// The view square in front of it, far enough away for it to grow.
    pub fn at_placard(&self) -> Camera {
        let at = self.placard().centre.with_y(EYE);
        Camera {
            at: at + Vec3::Z * 0.95,
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    /// The door home, where you come in.
    pub(crate) fn door(&self) -> Place {
        Place {
            centre: vec3(0.0, DOOR.y / 2.0, BACK),
            angle: PI,
            size: DOOR,
        }
    }

    /// Whether you can stand here, as far as what stands on the floor is concerned.
    pub(crate) fn stands_clear(&self, at: Vec2) -> bool {
        let mut solids = self.solids().into_iter();
        !solids.any(|solid| solid.floor.holds(at, Vec2::splat(-BODY)))
    }

    /// How far along a ray the first thing is that stands on the floor.
    pub(crate) fn stops(&self, from: Vec3, way: Vec3) -> Option<f32> {
        let hits = self.solids().into_iter().filter_map(|solid| {
            let Area { from: a, to: b } = solid.floor;
            meets(vec3(a.x, 0.0, a.y), vec3(b.x, solid.height, b.y), from, way)
        });
        hits.min_by(f32::total_cmp)
    }

    /// The rack straight ahead, how far down its 42 units you look, and from how far.
    pub fn aimed(&self, camera: &Camera) -> Option<(Rack, u8, f32)> {
        self.aimed_along(camera.at, camera.forward())
    }

    /// The same along any ray.
    pub fn aimed_along(&self, from: Vec3, way: Vec3) -> Option<(Rack, u8, f32)> {
        let racks: Vec<Rack> = self.racks().collect();
        let hit = along(from, way, racks.iter().map(|rack| self.front(*rack)))?;
        let down = (hit.uv.y * f32::from(UNITS)) as u8;
        Some((racks[hit.index], down.min(UNITS - 1), hit.distance))
    }

    /// Corners of the way from the lobby to in front of this rack.
    pub fn way_to(&self, rack: Rack) -> [Vec2; 3] {
        let front = self.front(rack);
        let aisle = front.centre.z + front.normal().z * AISLE / 2.0;
        [
            vec2(0.0, 3.2),
            vec2(0.0, aisle),
            vec2(front.centre.x, aisle),
        ]
    }

    /// Where on the ceiling the cool tubes hang, and how long each is from side to side and
    /// from front to back.
    pub fn tubes(&self) -> Vec<(Vec2, Vec2)> {
        let floor = self.floor();
        let mut all = Vec::new();
        let aisles = (0..self.rows()).filter(|row| row % 2 == 1);
        for z in [FIRST + 1.9]
            .into_iter()
            .chain(aisles.map(|row| fronts(row) - AISLE / 2.0))
        {
            all.extend([-5.0, -3.2, 2.1].map(|x| (vec2(x, z), vec2(1.3, 0.2))));
        }
        let mut z = BACK - 1.1;
        while z > floor.from.y + 1.0 {
            all.push((vec2(0.0, z), vec2(0.2, 1.3)));
            z -= 2.4;
        }
        all
    }
}

/// Where the fronts of a row are.
fn fronts(row: usize) -> f32 {
    let back = if row % 2 == 1 {
        2.0 * RACK.y + GAP
    } else {
        0.0
    };
    FIRST - (row / 2) as f32 * PAIR - back
}

/// Every other row does, so that they stand back to back and face to face.
fn faces_door(row: usize) -> bool {
    row.is_multiple_of(2)
}

/// What is in a place for a server.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Holds {
    /// The strip that a kind starts with.
    Title(Kind),
    Unit(UnitId),
    /// Nothing yet: one of this kind may come.
    Open(Kind),
    /// Nothing any more, until it is back.
    Left(UnitId),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Slot {
    pub rack: Rack,
    pub span: Span,
    pub holds: Holds,
}

/// Which place has which unit. They keep theirs, whatever else comes and goes.
#[derive(Debug, Clone, Default)]
pub struct Allotment {
    slots: Vec<Slot>,
    racks: [usize; 2],
    /// By number in `slots`.
    of: HashMap<UnitId, usize>,
    /// The places somebody left, the oldest first.
    left: Vec<usize>,
}

impl Allotment {
    /// Sorted afresh, by kind and then by name.
    pub fn new<'a>(units: impl IntoIterator<Item = &'a Unit>) -> Allotment {
        let mut all = Allotment::default();
        all.settle(units.into_iter().collect());
        all
    }

    /// The same for those of a side that has no rack yet.
    fn settle(&mut self, mut units: Vec<&Unit>) {
        units.sort_by_cached_key(|unit| {
            let name = unit.label().to_lowercase();
            (unit.id.side, unit.kind, name, unit.id.name.clone())
        });
        let mut filler: Option<Filler> = None;
        for group in units.chunk_by(|a, b| (a.id.side, a.kind) == (b.id.side, b.kind)) {
            let (side, kind) = (group[0].id.side, group[0].kind);
            let filler = match &mut filler {
                Some(filler) if filler.side == side => filler,
                filler => filler.insert(Filler::new(side, 0)),
            };
            if !filler.fits_on(1 + kind.high()) {
                filler.next_rack();
            }
            self.put(filler.take(1), Holds::Title(kind));
            for unit in group {
                self.put(filler.take(unit.high()), Holds::Unit(unit.id.clone()));
            }
            for _ in 0..(group.len() / 20).max(2) {
                self.put(filler.take(kind.high()), Holds::Open(kind));
            }
        }
    }

    fn put(&mut self, (rack, span): (Rack, Span), holds: Holds) {
        let count = &mut self.racks[rack.side as usize];
        *count = (*count).max(rack.number + 1);
        if let Holds::Unit(id) = &holds {
            self.of.insert(id.clone(), self.slots.len());
        }
        self.slots.push(Slot { rack, span, holds });
    }

    /// Have exactly these units, and move none that stays. The first of a side are sorted, as
    /// those of the other may have come before.
    pub fn follow<'a>(&mut self, units: impl IntoIterator<Item = &'a Unit>) {
        let units: Vec<&Unit> = units.into_iter().collect();
        let there: HashSet<&UnitId> = units.iter().map(|unit| &unit.id).collect();
        let mut gone: Vec<(usize, UnitId)> = (self.of.iter())
            .filter(|(id, _)| !there.contains(id))
            .map(|(id, slot)| (*slot, id.clone()))
            .collect();
        gone.sort();
        for (slot, id) in gone {
            self.of.remove(&id);
            self.slots[slot].holds = Holds::Left(id);
            self.left.push(slot);
        }
        let (first, mut new): (Vec<&Unit>, Vec<&Unit>) =
            (units.into_iter()).partition(|unit| self.racks[unit.id.side as usize] == 0);
        self.settle(first);
        new.retain(|unit| !self.of.contains_key(&unit.id));
        new.sort_by(|a, b| (a.kind, &a.id).cmp(&(b.kind, &b.id)));
        for unit in new {
            let slot = self.room_for(unit);
            self.left.retain(|left| *left != slot);
            self.slots[slot].holds = Holds::Unit(unit.id.clone());
            self.of.insert(unit.id.clone(), slot);
        }
    }

    /// Its own place from before, or an open one, or the one that somebody left first. With
    /// none of those there is a new rack for its kind.
    fn room_for(&mut self, unit: &Unit) -> usize {
        let kind = unit.kind;
        let fits = |slot: &Slot| slot.rack.side == unit.id.side && slot.span.high >= unit.high();
        let own = (self.left.iter().copied())
            .find(|slot| matches!(&self.slots[*slot].holds, Holds::Left(id) if *id == unit.id))
            .filter(|slot| fits(&self.slots[*slot]));
        let open =
            || (self.slots.iter()).position(|slot| slot.holds == Holds::Open(kind) && fits(slot));
        let left = || {
            let mut left = self.left.iter().copied();
            left.find(|slot| {
                let slot = &self.slots[*slot];
                let same =
                    matches!(&slot.holds, Holds::Left(id) if Kind::of(&id.name) == Some(kind));
                same && fits(slot)
            })
        };
        if let Some(slot) = own.or_else(open).or_else(left) {
            return slot;
        }
        let side = unit.id.side;
        let number = self.racks[side as usize];
        let mut filler = Filler::new(side, number);
        self.put(filler.take(1), Holds::Title(kind));
        let first = self.slots.len();
        while filler.fits_on(kind.high()) {
            self.put(filler.take(kind.high()), Holds::Open(kind));
        }
        first
    }

    pub fn hall(&self) -> Hall {
        Hall::new(self.racks)
    }

    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }

    /// What is in a rack, from the top.
    pub fn in_rack(&self, rack: Rack) -> Vec<&Slot> {
        let mut all: Vec<_> = self.slots.iter().filter(|slot| slot.rack == rack).collect();
        all.sort_by_key(|slot| slot.span);
        all
    }

    pub fn slot_of(&self, id: &UnitId) -> Option<&Slot> {
        self.of.get(id).map(|slot| &self.slots[*slot])
    }

    /// What is this far down a rack.
    pub fn at(&self, rack: Rack, down: u8) -> Option<&Slot> {
        let mut slots = self.slots.iter();
        slots.find(|slot| slot.rack == rack && (slot.span.top..slot.span.end()).contains(&down))
    }
}

/// Fills one rack after another from the top.
struct Filler {
    side: Side,
    number: usize,
    spans: Vec<Span>,
}

impl Filler {
    fn new(side: Side, number: usize) -> Filler {
        let spans = Rack { side, number }.spans();
        Filler {
            side,
            number,
            spans,
        }
    }

    fn next_rack(&mut self) {
        *self = Filler::new(self.side, self.number + 1);
    }

    /// Whether this rack still has room for something that is so high.
    fn fits_on(&self, high: u8) -> bool {
        self.spans.iter().any(|span| span.high >= high)
    }

    fn take(&mut self, high: u8) -> (Rack, Span) {
        if !self.fits_on(high) {
            self.next_rack();
        }
        // In order: what is too short for this one stays empty.
        self.spans.retain({
            let mut found = false;
            move |span| {
                found |= span.high >= high;
                found
            }
        });
        let span = &mut self.spans[0];
        let taken = Span::new(span.top, high);
        *span = Span::new(span.top + high, span.high - high);
        let rack = Rack {
            side: self.side,
            number: self.number,
        };
        (rack, taken)
    }
}

/// The floor plan, in its own units: this wide and high, from the top left.
pub const SHEET: Vec2 = vec2(1200.0, 600.0);
const HEAD: f32 = 64.0;
const KEY: f32 = 48.0;

impl Hall {
    /// Where on the plan a rack is. The door is at its foot.
    pub fn on_sheet(&self, rack: Rack) -> Area {
        let across = self.floor();
        let scale = SHEET.x / across.size().x;
        let high = (SHEET.y - HEAD - KEY) / self.rows() as f32;
        let x = (self.front(rack).centre.x - across.from.x) * scale;
        let top = HEAD + (self.rows() - 1 - rack.row()) as f32 * high;
        let half = RACK.x * scale / 2.0 - 2.5;
        Area {
            from: vec2(x - half, top + 4.0),
            to: vec2(x + half, top + high - 10.0),
        }
    }

    /// The middle aisle on it, at the height of a row.
    pub fn letter_on_sheet(&self, row: usize) -> Vec2 {
        let high = (SHEET.y - HEAD - KEY) / self.rows() as f32;
        let across = self.floor();
        vec2(
            -across.from.x / across.size().x * SHEET.x,
            HEAD + (self.rows() as f32 - 0.5 - row as f32) * high,
        )
    }

    /// The rack at a point of it.
    pub fn rack_on_sheet(&self, at: Vec2) -> Option<Rack> {
        let mut racks = self.racks();
        racks.find(|rack| self.on_sheet(*rack).holds(at, Vec2::splat(-3.0)))
    }
}

/// How the plan is held up in front of you: as large as fits.
pub fn held_up(camera: &Camera, view: Vec2) -> Place {
    const AWAY: f32 = 0.5;
    let half = crate::camera::HALF_WIDTH * AWAY;
    let wide = (2.0 * half * 0.92).min(2.0 * half * view.y / view.x * 0.84 * SHEET.x / SHEET.y);
    Place {
        centre: camera.at + camera.forward().with_y(0.0).normalize_or(Vec3::NEG_Z) * AWAY,
        angle: -camera.yaw,
        size: vec2(wide, wide * SHEET.y / SHEET.x),
    }
}

/// The units whose name has this in it: those that start with it first.
pub fn search<'a>(units: impl IntoIterator<Item = &'a Unit>, typed: &str) -> Vec<&'a UnitId> {
    let typed = typed.to_lowercase();
    let mut found: Vec<(usize, &Unit)> = (units.into_iter())
        .filter_map(|unit| {
            let name = unit.id.name.to_lowercase();
            let at = name.find(&typed);
            let about = || unit.label().to_lowercase().find(&typed);
            Some((at.or_else(about)?, unit))
        })
        .collect();
    found.sort_by(|(a, one), (b, other)| {
        let key = |at: usize, unit: &Unit| (at.min(1), unit.kind, unit.id.name.to_lowercase());
        key(*a, one).cmp(&key(*b, other))
    });
    found.into_iter().map(|(_, unit)| &unit.id).collect()
}

impl Camera {
    /// In front of a rack, in the middle of its aisle.
    pub fn at_rack(room: &Room, rack: Rack) -> Option<Camera> {
        let front = room.hall.as_ref()?.front(rack);
        Some(Camera {
            at: (front.centre + front.normal() * AISLE / 2.0).with_y(EYE),
            yaw: (-front.angle).rem_euclid(2.0 * PI),
            pitch: -0.2,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::units::State;

    pub(crate) fn hall(racks: [usize; 2]) -> Room {
        Room::servers(Hall::new(racks), "/home/me".into())
    }

    fn units(side: Side, kind: Kind, count: usize) -> Vec<Unit> {
        let name = |i| format!("unit{i:04}.{}", kind.suffix());
        (0..count)
            .filter_map(|i| Unit::new(side, name(i), State::Off))
            .collect()
    }

    /// About as many as a computer has.
    fn many() -> Vec<Unit> {
        let system = [194, 7, 87, 5, 58, 15, 1, 1, 2, 14, 41];
        let yours = [53, 1, 10, 0, 22, 16, 0, 1, 13, 8, 41];
        let of = |side, counts: [usize; 11]| {
            let kinds = Kind::ALL.into_iter().zip(counts);
            kinds.flat_map(move |(kind, count)| units(side, kind, count))
        };
        of(Side::System, system)
            .chain(of(Side::Yours, yours))
            .collect()
    }

    fn check(allotment: &Allotment, units: &[Unit]) {
        let hall = allotment.hall();
        for unit in units {
            let slot = allotment.slot_of(&unit.id).expect("a place for each");
            assert_eq!(slot.holds, Holds::Unit(unit.id.clone()));
            assert_eq!(slot.rack.side, unit.id.side);
            assert!(slot.span.high >= unit.high());
        }
        for rack in hall.racks() {
            let mut taken = [false; UNITS as usize];
            let slots = allotment.in_rack(rack).into_iter().map(|slot| slot.span);
            let fittings = rack.fittings().into_iter().map(|(_, span)| span);
            for span in slots.chain(fittings) {
                for unit in span.top..span.end() {
                    let twice = std::mem::replace(&mut taken[usize::from(unit)], true);
                    assert!(!twice, "{unit} of {rack:?}");
                }
            }
        }
        let racks: HashSet<Rack> = hall.racks().collect();
        assert!(
            allotment
                .slots()
                .iter()
                .all(|slot| racks.contains(&slot.rack))
        );
    }

    /// Whoever answers first.
    #[test]
    fn a_side_is_sorted_whenever_its_first_units_come() {
        let unit = |side, i: usize| {
            let kind = Kind::ALL[i % Kind::ALL.len()].suffix();
            Unit::new(side, format!("u{i}.{kind}"), State::Off).unwrap()
        };
        let units = |side| (0..90).map(move |i| unit(side, i));
        let both: Vec<Unit> = Side::ALL.into_iter().flat_map(units).collect();
        let at_once = Allotment::new(&both);
        for first in Side::ALL {
            let mut all = Allotment::default();
            let some: Vec<Unit> = units(first).collect();
            all.follow(&some);
            all.follow(&both);
            for unit in &both {
                let place = |all: &Allotment| all.slot_of(&unit.id).cloned();
                assert_eq!(place(&all), place(&at_once));
            }
            assert_eq!(all.hall(), at_once.hall());
        }
    }

    #[test]
    fn any_number_of_units_fits() {
        for count in [0, 1, 7, 100, 1500] {
            for kind in [Kind::Service, Kind::Socket] {
                let units = units(Side::System, kind, count);
                check(&Allotment::new(&units), &units);
            }
        }
        let many = many();
        let allotment = Allotment::new(&many);
        check(&allotment, &many);
        assert_eq!(allotment.hall().rows(), 4);
    }

    #[test]
    fn they_stand_in_order() {
        let names = [
            "sshd.service",
            "a.socket",
            "Cups.service",
            "getty@tty1.service",
        ];
        let mut units: Vec<Unit> = names
            .into_iter()
            .filter_map(|name| Unit::new(Side::Yours, name, State::Off))
            .collect();
        units.extend(Unit::new(Side::Yours, "getty@.service", State::Template));
        let allotment = Allotment::new(&units);
        let held = allotment
            .slots()
            .iter()
            .filter_map(|slot| match &slot.holds {
                Holds::Unit(id) => Some(id.name.as_str()),
                _ => None,
            });
        assert_eq!(
            held.collect::<Vec<_>>(),
            [
                "Cups.service",
                "getty@.service",
                "getty@tty1.service",
                "sshd.service",
                "a.socket"
            ]
        );
    }

    /// Whatever comes and goes, nobody else moves.
    #[test]
    fn places_stay_put() {
        let all = many();
        let mut there: Vec<Unit> = all.iter().step_by(2).cloned().collect();
        let mut allotment = Allotment::new(&there);
        // Numbers that look like chance.
        let mut dice = 7_u32;
        for round in 0..200 {
            let before = allotment.clone();
            let stays: Vec<Unit> = there.clone();
            for _ in 0..8 {
                dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let one = &all[(dice >> 8) as usize % all.len()];
                match there.iter().position(|unit| unit.id == one.id) {
                    Some(at) => drop(there.remove(at)),
                    None => there.push(one.clone()),
                }
            }
            allotment.follow(&there);
            check(&allotment, &there);
            for unit in stays.iter().filter(|unit| there.contains(unit)) {
                let (a, b) = (before.slot_of(&unit.id), allotment.slot_of(&unit.id));
                assert_eq!(a, b, "in round {round}");
            }
        }
    }

    #[test]
    fn one_comes_back_to_its_own_place() {
        let mut units = units(Side::System, Kind::Service, 30);
        let mut allotment = Allotment::new(&units);
        let gone = units.remove(4);
        let was = allotment.slot_of(&gone.id).cloned().unwrap();
        allotment.follow(&units);
        assert_eq!(allotment.slot_of(&gone.id), None);
        // A new one leaves that alone, while there is another.
        units.extend(Unit::new(Side::System, "new.service", State::Off));
        allotment.follow(&units);
        units.push(gone.clone());
        allotment.follow(&units);
        assert_eq!(allotment.slot_of(&gone.id), Some(&was));
    }

    #[test]
    fn nothing_stands_in_anything_else() {
        for racks in [[1, 1], [8, 5], [9, 5], [31, 12], [40, 3], [90, 20]] {
            let room = hall(racks);
            let hall = room.hall.unwrap();
            let floor = room.floor;
            let solids = hall.solids();
            for (i, a) in solids.iter().enumerate() {
                let (from, to) = (a.floor.from, a.floor.to);
                assert!(from.x >= floor.from.x && to.x <= floor.to.x, "{a:?}");
                assert!(from.y >= floor.from.y - GAP && to.y <= floor.to.y, "{a:?}");
                for b in &solids[i + 1..] {
                    let apart =
                        to.cmple(b.floor.from + 1e-3).any() || b.floor.to.cmple(from + 1e-3).any();
                    assert!(apart, "{a:?} is in {b:?}");
                }
            }
        }
    }

    /// You can walk from the door to every rack, and to the clock.
    #[test]
    fn there_is_a_way_to_every_rack() {
        for racks in [[1, 1], [9, 5], [31, 12]] {
            let room = hall(racks);
            let hall = room.hall.unwrap();
            for rack in hall.racks() {
                let way = hall.way_to(rack);
                for (a, b) in way.iter().zip(&way[1..]) {
                    for i in 0..=40 {
                        let at = a.lerp(*b, i as f32 / 40.0);
                        assert!(hall.stands_clear(at), "{at} on the way to {rack:?}");
                        assert!(room.floor.holds(at, Vec2::splat(BODY)));
                    }
                }
                let camera = Camera::at_rack(&room, rack).unwrap();
                let (seen, _, distance) = hall.aimed(&camera).unwrap();
                assert_eq!(seen, rack);
                let at = camera.at + camera.forward() * (distance - 0.02);
                assert!(room.in_sight(camera.at, at));
            }
        }
    }

    #[test]
    fn rows_hide_what_is_behind_them() {
        let room = hall([31, 12]);
        let hall = room.hall.unwrap();
        let door = Camera::entering(&room);
        let rack = |number| Rack {
            side: Side::System,
            number,
        };
        assert!(room.in_sight(door.at, hall.front(rack(0)).raised(0.02).centre));
        assert!(!room.in_sight(door.at, hall.front(rack(9)).raised(0.02).centre));
        assert!(room.in_sight(door.at, hall.placard().raised(0.02).centre));
    }

    #[test]
    fn the_plan_shows_every_rack_once() {
        let hall = Hall::new([31, 12]);
        for rack in hall.racks() {
            let on = hall.on_sheet(rack);
            assert!(on.from.cmpge(Vec2::ZERO).all() && on.to.cmple(SHEET).all());
            assert_eq!(hall.rack_on_sheet(on.middle()), Some(rack));
        }
        assert_eq!(hall.rack_on_sheet(Vec2::ZERO), None);
    }

    #[test]
    fn finds_what_starts_with_it_first() {
        let names = [
            "xdg-cups.service",
            "cups.socket",
            "cups.service",
            "nginx.service",
        ];
        let units: Vec<Unit> = names
            .into_iter()
            .filter_map(|name| Unit::new(Side::System, name, State::Off))
            .collect();
        let found = search(&units, "CUPS");
        let found: Vec<_> = found.iter().map(|id| id.name.as_str()).collect();
        assert_eq!(found, ["cups.service", "cups.socket", "xdg-cups.service"]);
    }

    #[test]
    fn rows_have_letters() {
        assert_eq!([0, 1, 25, 26, 27].map(letter), ["A", "B", "Z", "AA", "AB"]);
    }
}
