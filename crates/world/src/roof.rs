//! The roof over the home room: the hatch that leads there, the climb, and what stands up
//! there. You cannot get past its railing.
//!
//! Its front faces +x, as the home room's window does. The origin is in its middle.

use crate::{
    aim::meets,
    camera::{BODY, Camera, EYE, SPEED},
    home::Home,
    jump::GROUND,
    room::{Area, HEIGHT, Place, Quad, Room},
    travel::FADE,
    workspace::RoomId,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, PI};

/// How far the roof is above the home room's floor.
pub const ABOVE: f32 = HEIGHT + 0.5;
/// The wall around it, and the top of the railing on that.
pub const WALL: f32 = 0.38;
pub const RAIL: f32 = 1.15;
/// The floor inside of the wall.
pub const FLOOR: Area = Area {
    from: vec2(-5.0, -6.0),
    to: vec2(5.0, 6.0),
};

/// How wide the hatch is, and where its middle is: in the home room, and on the roof.
pub const HATCH: f32 = 0.9;
pub const BELOW: Vec2 = vec2(1.6, 7.1);
pub const ABOVE_IT: Vec2 = vec2(-2.6, 0.0);
/// Its rim on the roof: how wide that is beside the hatch, and how high.
pub const RIM: f32 = 0.1;
pub const RIM_HIGH: f32 = 0.25;

pub const CHAIR: Vec2 = vec2(1.0, 2.7);
const CHAIR_HIGH: f32 = 1.13;
/// The middle of each of these.
pub const TANK: Vec2 = vec2(-3.4, -4.1);
pub const CHIMNEY: Vec2 = vec2(-4.0, 3.6);
pub const FAN: Vec2 = vec2(0.4, -4.65);
pub const VENTS: [Vec2; 2] = [vec2(3.4, -3.6), vec2(-1.0, 4.8)];
pub const ANTENNA: Vec2 = vec2(2.4, 0.0);

/// Seconds on the ladder: up, until it is dark, and then out of the hatch. Down takes the
/// same two parts.
const UP: [f32; 2] = [1.4, 0.5];
const DOWN: [f32; 2] = [0.5, 0.6];
/// Seconds until you stand below the hatch, at the least and at the most. By then the
/// ladder is down.
const WALK: [f32; 2] = [0.4, 0.9];
const RUNGS: f32 = 4.0;
/// Seconds for the lid to open and the ladder to come down, or the other way round.
pub const OPENS: f32 = 0.35;

fn around(middle: Vec2, half: Vec2) -> Area {
    Area {
        from: middle - half,
        to: middle + half,
    }
}

/// The hatch's rim, as seen from above.
pub fn rim() -> Area {
    around(ABOVE_IT, Vec2::splat(HATCH / 2.0 + RIM))
}

/// The chair, as seen from above, and how high it is.
pub fn chair() -> (Area, f32) {
    (around(CHAIR, vec2(0.6, 0.36)), CHAIR_HIGH)
}

/// What you cannot walk through.
fn props() -> [Area; 8] {
    [
        rim(),
        chair().0,
        around(TANK, Vec2::splat(1.15)),
        around(CHIMNEY, Vec2::splat(0.6)),
        around(FAN, vec2(0.6, 0.55)),
        around(VENTS[0], Vec2::splat(0.2)),
        around(VENTS[1], Vec2::splat(0.2)),
        // Less than its feet, so that you can walk around it with its handles.
        around(ANTENNA, Vec2::splat(0.3)),
    ]
}

/// Whether one of them is in the way of standing here.
pub(crate) fn blocks(at: Vec2) -> bool {
    props().iter().any(|p| p.holds(at, Vec2::splat(-BODY)))
}

/// The hatch in the ceiling. Its words are upright for somebody who comes in from the
/// foyer.
pub fn lid() -> Quad {
    Quad {
        centre: vec3(BELOW.x, HEIGHT, BELOW.y),
        across: Vec3::X * HATCH,
        // What is overhead is higher in the picture than what is farther away.
        down: Vec3::NEG_Z * HATCH,
    }
}

impl Room {
    /// The roof, which has nothing on walls: no windows, no clock and no lamp.
    pub fn roof() -> Room {
        Room {
            id: RoomId::Roof,
            floor: FLOOR,
            home: None,
            hall: None,
            lift: None,
            stops: Vec::new(),
            doors: Vec::new(),
            portals: Vec::new(),
            files: Vec::new(),
            cabinet: None,
            way_out: None,
            outside: over_railing(Vec3::Y, Vec3::X),
            slots: Vec::new(),
        }
    }

    pub fn is_roof(&self) -> bool {
        self.id == RoomId::Roof
    }

    /// How far down the lawn is.
    pub fn ground(&self) -> f32 {
        if self.is_roof() {
            GROUND - ABOVE
        } else {
            GROUND
        }
    }

    /// How far along a ray the hatch is, if there is one and the ray meets it.
    pub fn hatch(&self, from: Vec3, way: Vec3) -> Option<f32> {
        let half = HATCH / 2.0;
        if self.is_roof() {
            let Area { from: a, to: b } = rim();
            let (low, high) = (vec3(a.x, 0.0, a.y), vec3(b.x, RIM_HIGH, b.y));
            return meets(low, high, from, way);
        }
        self.home.as_ref()?;
        let (low, high) = (BELOW - half, BELOW + half);
        let low = vec3(low.x, HEIGHT - 0.02, low.y);
        meets(low, vec3(high.x, HEIGHT, high.y), from, way)
    }

    /// The same for the chair.
    pub fn chair(&self, from: Vec3, way: Vec3) -> Option<f32> {
        let (Area { from: a, to: b }, high) = chair();
        let (low, high) = (vec3(a.x, 0.0, a.y), vec3(b.x, high, b.y));
        self.is_roof()
            .then(|| meets(low, high, from, way))
            .flatten()
    }

    /// Whether you walk into the hatch's rim.
    pub fn walked_into_hatch(&self, camera: &Camera, ahead: f32, right: f32) -> bool {
        let at = vec2(camera.at.x, camera.at.z);
        let towards = (ABOVE_IT - at).normalize_or_zero();
        self.is_roof()
            && rim().holds(at, Vec2::splat(-BODY - 0.08))
            && camera.heading(ahead, right).dot(towards) > 0.4
    }

    /// How far off something flies over the railing if it goes this way, which is up there
    /// only.
    pub fn over(&self, from: Vec3, way: Vec3) -> Option<f32> {
        if !self.is_roof() {
            return None;
        }
        let (distance, _) = edge(from, way)?;
        (from.y + way.y * distance > RAIL).then_some(distance)
    }

    /// Where something leaves that flies from here, more or less this way: through the real
    /// window, or over the railing.
    pub fn way_down(&self, from: Vec3, way: Vec3) -> Place {
        if self.is_roof() {
            over_railing(from, way)
        } else {
            self.outside
        }
    }
}

/// Where a ray crosses the edge of the roof, and facing which way.
fn edge(from: Vec3, way: Vec3) -> Option<(f32, f32)> {
    let sides = [
        (FLOOR.to.x - from.x, way.x, -FRAC_PI_2),
        (FLOOR.from.x - from.x, way.x, FRAC_PI_2),
        (FLOOR.to.y - from.z, way.z, PI),
        (FLOOR.from.y - from.z, way.z, 0.0),
    ];
    sides
        .into_iter()
        .filter(|(off, speed, _)| speed.abs() > 1e-4 && off * speed >= 0.0)
        .map(|(off, speed, angle)| (off / speed, angle))
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// The air over the railing, where something goes that flies this way. It is as large as the
/// real window.
fn over_railing(from: Vec3, way: Vec3) -> Place {
    const SIZE: Vec2 = vec2(2.5, 1.9);
    let inside = vec3(
        from.x.clamp(FLOOR.from.x, FLOOR.to.x),
        from.y,
        from.z.clamp(FLOOR.from.y, FLOOR.to.y),
    );
    let flat = way.with_y(0.0).normalize_or(Vec3::X);
    let (distance, angle) = edge(inside, flat).unwrap_or((FLOOR.to.x, -FRAC_PI_2));
    Place {
        centre: (inside + flat * distance).with_y(RAIL + 0.05 + SIZE.y / 2.0),
        angle,
        size: SIZE,
    }
}

/// In the chair, looking at the hills.
pub fn sitting() -> Camera {
    Camera {
        at: vec3(CHAIR.x - 0.2, 1.08, CHAIR.y),
        yaw: FRAC_PI_2,
        pitch: 0.06,
    }
}

/// Just out of the hatch, with your back to it.
pub fn beside_hatch() -> Camera {
    Camera {
        at: vec3(rim().to.x + BODY + 0.1, EYE, ABOVE_IT.y),
        yaw: FRAC_PI_2,
        pitch: 0.0,
    }
}

impl Home {
    /// On the floor below the hatch.
    pub fn below_hatch(&self) -> Camera {
        Camera {
            at: vec3(BELOW.x, EYE, BELOW.y + 0.5),
            yaw: 0.0,
            pitch: 0.0,
        }
    }
}

/// The ladder from the hatch, with its feet on the floor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Steps {
    /// The middle of its foot, and of its top.
    pub foot: Vec3,
    pub top: Vec3,
    pub width: f32,
}

/// It slides down as the hatch opens, from 0 to 1.
pub fn steps(open: f32) -> Steps {
    let (top, foot) = (
        vec3(BELOW.x, HEIGHT + 0.1, BELOW.y - 0.28),
        vec3(BELOW.x, 0.0, BELOW.y + 0.02),
    );
    Steps {
        foot: top.lerp(foot, open),
        top,
        width: 0.5,
    }
}

/// With your head through the hatch, seen from below.
fn in_hatch() -> Camera {
    Camera {
        at: vec3(BELOW.x, HEIGHT + 0.1, BELOW.y + 0.12),
        yaw: 0.0,
        pitch: 0.9,
    }
}

/// With a hand on the ladder.
fn at_foot() -> Camera {
    Camera {
        at: vec3(BELOW.x, EYE, BELOW.y + 0.5),
        yaw: 0.0,
        pitch: 0.75,
    }
}

/// The same from above, on your way out or in.
fn out_of_hatch(pitch: f32) -> Camera {
    Camera {
        at: vec3(ABOVE_IT.x + 0.1, 0.75, ABOVE_IT.y),
        yaw: FRAC_PI_2,
        pitch,
    }
}

/// At the rim, looking down into it.
fn at_rim() -> Camera {
    Camera {
        yaw: -FRAC_PI_2,
        pitch: -1.0,
        ..beside_hatch()
    }
}

/// From the home room to the roof, or back.
#[derive(Debug, Clone)]
pub struct Climb {
    from: Camera,
    up: bool,
    /// Seconds to the foot of the ladder, or to the rim.
    walk: f32,
    time: f32,
    /// The room ahead, until you are in it.
    to: Option<Room>,
    /// You have thought again.
    returns: bool,
}

impl Climb {
    /// To the roof, if that is where you are going, or else down.
    pub fn new(from: &Camera, to: Room) -> Climb {
        let up = to.is_roof();
        let first = if up { at_foot() } else { at_rim() };
        let [least, most] = WALK;
        Climb {
            from: *from,
            up,
            walk: (first.at.distance(from.at) / (SPEED * 2.0)).clamp(least, most),
            time: 0.0,
            to: Some(to),
            returns: false,
        }
    }

    fn parts(&self) -> [f32; 2] {
        if self.up { UP } else { DOWN }
    }

    /// When you change rooms.
    fn change(&self) -> f32 {
        self.walk + self.parts()[0]
    }

    /// Move along. Returns the new room at the moment you are in it.
    pub fn advance(&mut self, dt: f32) -> Option<Room> {
        if self.returns {
            // It is quicker to let go.
            self.time = (self.time - 2.0 * dt).max(0.0);
            return None;
        }
        self.time += dt;
        (self.time >= self.change())
            .then(|| self.to.take())
            .flatten()
    }

    /// Go back to where you came from, unless it is getting dark already.
    pub fn turn_back(&mut self) {
        if self.to.is_some() && self.time < self.change() - FADE {
            self.returns = true;
            self.from = self.from.landed();
        }
    }

    pub fn camera(&self) -> Camera {
        if self.to.is_none() {
            let t = (self.time - self.change()) / self.parts()[1];
            return if self.up {
                Camera::between(&out_of_hatch(0.15), &beside_hatch(), t)
            } else {
                Camera::between(&in_hatch(), &landed(), t)
            };
        }
        if self.time < self.walk {
            let to = if self.up { at_foot() } else { at_rim() };
            return Camera::between(&self.from, &to, self.time / self.walk);
        }
        let t = ((self.time - self.walk) / self.parts()[0]).min(1.0);
        if !self.up {
            return Camera {
                // You do not turn round for it.
                yaw: -FRAC_PI_2,
                ..Camera::between(&at_rim(), &out_of_hatch(-1.0), t)
            };
        }
        // Each rung with a rest.
        let rung = (t * RUNGS).floor().min(RUNGS - 1.0);
        let part = t * RUNGS - rung;
        let risen = (rung + part * part * (3.0 - 2.0 * part)) / RUNGS;
        let (low, high) = (at_foot(), in_hatch());
        Camera {
            at: low.at.lerp(high.at, risen),
            yaw: 0.0,
            pitch: low.pitch + (high.pitch - low.pitch) * risen,
        }
    }

    /// Whether a foot came down on a rung in the last `dt` seconds.
    pub fn on_rung(&self, dt: f32) -> bool {
        if self.returns || !self.up || self.to.is_none() {
            return false;
        }
        let rungs = |time: f32| {
            let t = (time - self.walk) / self.parts()[0];
            (t * RUNGS + 0.5).floor().max(0.0)
        };
        rungs(self.time) > rungs(self.time - dt)
    }

    pub fn darkness(&self) -> f32 {
        (1.0 - (self.time - self.change()).abs() / FADE).clamp(0.0, 1.0)
    }

    pub fn done(&self) -> bool {
        if self.returns {
            self.time <= 0.0
        } else {
            self.to.is_none() && self.time >= self.change() + self.parts()[1]
        }
    }
}

/// Where you end up at home.
fn landed() -> Camera {
    Camera {
        pitch: 0.0,
        ..at_foot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        camera::RUN,
        carry::{Build, Flight, Make},
        home::Choice,
        hop,
        room::{beams, tests::listing},
        travel::arrive,
    };
    use std::f32::consts::TAU;

    fn home() -> Room {
        let mut listing = listing(9, 4);
        listing.home = true;
        Room::new(&listing)
    }

    fn apart(a: &Area, b: &Area) -> bool {
        a.to.cmple(b.from).any() || b.to.cmple(a.from).any()
    }

    #[test]
    fn the_hatch_is_clear_of_everything_on_the_ceiling() {
        let room = home();
        let home = room.home.as_ref().unwrap();
        // With its striped edge.
        let hatch = around(BELOW, Vec2::splat(HATCH / 2.0 + 0.07));
        for z in beams(&room.floor) {
            let beam = Area {
                from: vec2(-5.0, z - 0.09),
                to: vec2(5.0, z + 0.09),
            };
            assert!(apart(&hatch, &beam), "{beam:?}");
        }
        for choice in Choice::ALL {
            let sign = home.sign(choice);
            let half = (sign.across.abs() + sign.down.abs()) / 2.0 * 1.1;
            let middle = vec2(sign.centre.x, sign.centre.z);
            assert!(apart(&hatch, &around(middle, vec2(half.x, half.z))));
        }
        for lamp in room.lamps() {
            let lamp = around(vec2(lamp.x, lamp.z), Vec2::splat(1.1));
            assert!(apart(&hatch, &lamp));
        }
        assert!(hatch.from.cmpge(room.floor.from).all() && hatch.to.cmple(room.floor.to).all());
    }

    #[test]
    fn you_can_click_it_from_anywhere_in_the_room() {
        let room = home();
        let middle = lid().centre;
        for x in -4..=4 {
            for z in -4..=8 {
                let at = vec3(x as f32, EYE, z as f32);
                let way = (middle - at).normalize();
                assert!(room.hatch(at, way).is_some(), "from {at}");
                assert!(room.hatch(at, -way).is_none());
            }
        }
        let other = Room::new(&listing(2, 0));
        assert!(other.hatch(vec3(1.6, EYE, 2.0), Vec3::Y).is_none());
        assert!(other.hatch(vec3(1.6, EYE, 7.0), Vec3::Y).is_none());
    }

    #[test]
    fn you_come_out_where_you_can_stand() {
        let (room, roof) = (home(), Room::roof());
        for (room, from) in [(&roof, &room), (&room, &roof)] {
            let mut there = arrive(room, &from.id);
            let before = there;
            there.settle(room);
            assert_eq!(there, before, "in {:?}", room.id);
            // And do not go straight back.
            assert!(!room.walked_into_hatch(&there, 1.0, 0.0));
        }
        assert_eq!(arrive(&roof, &room.id), beside_hatch());
        assert_eq!(arrive(&room, &roof.id), landed());
    }

    #[test]
    fn nobody_gets_past_the_railing() {
        let roof = Room::roof();
        let inner = Area {
            from: FLOOR.from + BODY - 1e-3,
            to: FLOOR.to - BODY + 1e-3,
        };
        for (i, hurry) in [1.0, RUN].into_iter().enumerate() {
            for turn in 0..48 {
                let mut camera = beside_hatch();
                camera.yaw = turn as f32 / 48.0 * TAU;
                // Anywhere, and then along whatever you have met.
                for step in 0..240 {
                    camera.walk(&roof, 1.0, (step / 60 % 3) as f32 - 1.0, 0.05 * hurry);
                    let at = vec2(camera.at.x, camera.at.z);
                    assert!(inner.holds(at, Vec2::ZERO), "{at} at pace {i}");
                    assert!(!blocks(at), "in something at {at}");
                }
            }
        }
        // Nor does a hop take your feet over it, or the wall.
        const { assert!(hop::HEIGHT < WALL && hop::HEIGHT < RAIL) };
    }

    #[test]
    fn everything_can_be_reached() {
        let roof = Room::roof();
        for prop in props() {
            let near = (0..64).any(|i| {
                let out = Vec2::from_angle(i as f32 / 64.0 * TAU);
                let at = prop.middle() + out * (prop.size() / 2.0 + BODY + 0.1);
                roof.floor.holds(at, Vec2::splat(BODY)) && !blocks(at)
            });
            assert!(near, "{prop:?}");
        }
        for (i, a) in props().iter().enumerate() {
            for b in &props()[i + 1..] {
                assert!(apart(a, b), "{a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn walking_into_the_rim_takes_you_down() {
        let roof = Room::roof();
        for turn in 0..8 {
            let out = Vec2::from_angle(turn as f32 / 8.0 * TAU);
            let at = ABOVE_IT + out * 1.8;
            let mut camera = Camera {
                at: vec3(at.x, EYE, at.y),
                yaw: (-out.x).atan2(out.y),
                pitch: 0.0,
            };
            assert!(!roof.walked_into_hatch(&camera, 1.0, 0.0));
            let met = (0..30).any(|_| {
                camera.walk(&roof, 1.0, 0.0, 1.0 / 30.0);
                roof.walked_into_hatch(&camera, 1.0, 0.0)
            });
            assert!(met, "{turn}");
            assert!(!roof.walked_into_hatch(&camera, -1.0, 0.0));
            assert!(!roof.walked_into_hatch(&camera, 0.0, 0.0));
        }
    }

    /// Go all the way. Returns the rooms you came into, and your views.
    fn go(mut climb: Climb) -> (Vec<Room>, Vec<Camera>) {
        let (mut rooms, mut views) = (Vec::new(), vec![climb.camera()]);
        for _ in 0..1000 {
            let was = climb.camera();
            if let Some(room) = climb.advance(1.0 / 60.0) {
                assert!(climb.darkness() > 0.85);
                rooms.push(room);
            } else {
                assert!(climb.camera().at.distance(was.at) < 0.35, "a jolt");
            }
            views.push(climb.camera());
            if climb.done() {
                return (rooms, views);
            }
        }
        panic!("it never ends");
    }

    #[test]
    fn up_and_down_again() {
        let (room, roof) = (home(), Room::roof());
        let from = Camera::entering(&room);
        let (rooms, views) = go(Climb::new(&from, roof.clone()));
        assert_eq!(rooms, std::slice::from_ref(&roof));
        assert_eq!((views[0], *views.last().unwrap()), (from, beside_hatch()));
        // Your head goes through the hatch and not through the ceiling.
        for view in &views {
            let off = (vec2(view.at.x, view.at.z) - BELOW).abs();
            let high = view.at.y > HEIGHT - 0.15 && view.yaw == 0.0;
            assert!(!high || off.max_element() < HATCH / 2.0 - 0.05, "{view:?}");
        }
        let (rooms, views) = go(Climb::new(&beside_hatch(), room.clone()));
        assert_eq!(rooms, [room]);
        assert_eq!(*views.last().unwrap(), landed());
    }

    #[test]
    fn four_rungs() {
        for dt in [1.0 / 144.0, 1.0 / 60.0, 0.05] {
            let mut climb = Climb::new(&at_foot(), Room::roof());
            let mut heard = 0;
            while !climb.done() {
                climb.advance(dt);
                heard += climb.on_rung(dt) as i32;
            }
            assert_eq!(heard, 4, "with {dt}");
        }
    }

    #[test]
    fn you_can_think_again_until_it_gets_dark() {
        let from = Camera::entering(&home());
        let mut climb = Climb::new(&from, Room::roof());
        for _ in 0..90 {
            climb.advance(0.01);
        }
        climb.turn_back();
        while !climb.done() {
            assert_eq!(climb.advance(0.01), None);
        }
        assert_eq!(climb.camera(), from);

        let mut climb = Climb::new(&from, Room::roof());
        while climb.darkness() == 0.0 {
            climb.advance(0.01);
        }
        climb.turn_back();
        assert_eq!(go(climb).0.len(), 1);
    }

    #[test]
    fn what_you_throw_goes_over_the_railing_you_look_at() {
        let roof = Room::roof();
        for turn in 0..16 {
            let camera = Camera {
                yaw: turn as f32 / 16.0 * TAU,
                pitch: 0.1,
                ..beside_hatch()
            };
            let way = camera.forward();
            assert!(roof.over(camera.at, way).is_some());
            let down = Camera {
                pitch: -0.6,
                ..camera
            };
            assert!(roof.over(camera.at, down.forward()).is_none());
            let held = Quad {
                centre: camera.at + way * 0.2,
                across: way.cross(Vec3::Y).normalize() * 0.15,
                down: Vec3::NEG_Y * 0.1,
            };
            let build = Build {
                make: Make::Framed,
                edge: 0.0,
                depth: 0.0,
            };
            let mut flight = Flight::new(held, build, &roof);
            let mut last = held.centre;
            let mut crossed = false;
            while flight.advance(1.0 / 60.0) {
                let at = flight.solid().quad.centre;
                let (was, is) = [last, at]
                    .map(|p| FLOOR.holds(vec2(p.x, p.z), Vec2::ZERO))
                    .into();
                if was && !is {
                    assert!(at.y > RAIL, "through the railing, at {at}");
                    let out = (at - camera.at).with_y(0.0).normalize();
                    assert!(out.dot(way.with_y(0.0).normalize()) > 0.8);
                    crossed = true;
                }
                last = at;
            }
            assert!(crossed);
            assert!(last.y < roof.ground() + 3.0, "it ends at {last}");
        }
        assert!(home().over(vec3(0.0, EYE, 0.0), Vec3::X).is_none());
    }
}
