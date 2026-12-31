//! Lifts: the car behind the opening, and riding in it.
//!
//! The car opens at both ends. You face its far end, where the board hangs on a
//! panel. When you arrive that panel is the door out, so you never turn round.

use crate::{
    board::{self, Page},
    camera::{Camera, HALF_WIDTH},
    room::{LIFT_DEPTH, Place, Room},
    travel::{FADE, arrive, out_of},
};
use glam::{Vec2, Vec3};
use std::{f32::consts::PI, path::PathBuf};

/// Seconds to step in, to move, for the panel to slide aside, and to walk out.
const STEP_IN: f32 = 0.4;
const MOVE: f32 = 0.5;
const OPEN: f32 = 0.2;
const WALK_OUT: f32 = 0.3;

/// How far in the panel at the car's far end is.
const FAR: f32 = LIFT_DEPTH - 0.02;
/// And the one in the opening, just after a ride.
const NEAR: f32 = 0.03;

/// A point in a car: metres to the right of its middle, up, and in from the
/// opening.
pub fn inside(opening: &Place, right: f32, up: f32, depth: f32) -> Vec3 {
    let mut at = opening.centre + opening.right() * right - opening.normal() * depth;
    at.y = up;
    at
}

/// The panel at the far end, facing the opening. It has slid aside by `slide`,
/// from 0 to 1.
pub fn far_panel(opening: &Place, slide: f32) -> Place {
    let aside = slide * opening.size.x * 1.02;
    Place {
        centre: inside(opening, aside, opening.size.y / 2.0, FAR),
        ..*opening
    }
}

/// The panel in the opening, facing in.
pub fn near_panel(opening: &Place, slide: f32) -> Place {
    let aside = slide * opening.size.x * 1.02;
    Place {
        centre: inside(opening, -aside, opening.size.y / 2.0, NEAR),
        angle: opening.angle + PI,
        ..*opening
    }
}

/// How far from the board you stand, for all of it to fit on the screen.
fn distance(view: Vec2) -> f32 {
    const MARGIN: f32 = 1.04;
    let half = board::BOARD / 2.0 * MARGIN;
    (half.y / (HALF_WIDTH * view.y / view.x))
        .max(half.x / HALF_WIDTH)
        .max(1.03)
}

/// Square in front of the board.
fn at_panel(panel: &Place, view: Vec2) -> Camera {
    let board = board::on_panel(panel);
    Camera {
        at: board.centre + board.normal() * distance(view),
        yaw: (-board.angle).rem_euclid(2.0 * PI),
        pitch: 0.0,
    }
}

impl Room {
    /// In the lift, at the board.
    pub fn at_board(&self, view: Vec2) -> Option<Camera> {
        let lift = self.lift?;
        Some(at_panel(&far_panel(&lift.place, 0.0), view))
    }

    /// Where the board hangs.
    pub fn board(&self) -> Option<Place> {
        let lift = self.lift?;
        Some(board::on_panel(&far_panel(&lift.place, 0.0)))
    }

    /// The way up, if it is a lift.
    pub fn lift_up(&self) -> Option<Place> {
        let door = self.doors.iter().find(|door| door.lift)?;
        Some(door.place)
    }
}

/// What the panel in front of you shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Panel {
    Board(Page),
    /// The name of the directory above.
    Up(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Down,
    Up,
    /// To a portal, somewhere in the shaft.
    Portal,
}

/// What a car on a ride looks like.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Moving {
    /// How far the lights of the shaft have gone up the walls, in rounds.
    Between(f32),
    /// The far panel is this far aside, with a portal behind it.
    ToPortal(f32),
    /// The panel in the opening is this far aside, with the new room behind it.
    Arriving(f32),
}

/// From one room to another in a lift.
#[derive(Debug, Clone)]
pub struct Ride {
    pub kind: Kind,
    pub panel: Panel,
    from: Camera,
    view: Vec2,
    time: f32,
    /// The room ahead, until you are in it.
    to: Option<Room>,
}

impl Ride {
    /// `view` is the size of the screen.
    pub fn new(kind: Kind, panel: Panel, from: &Camera, view: Vec2, to: Room) -> Ride {
        Ride {
            kind,
            panel,
            from: *from,
            view,
            time: 0.0,
            to: Some(to),
        }
    }

    /// Going down you have already stepped in.
    fn step_in(&self) -> f32 {
        if self.kind == Kind::Up { STEP_IN } else { 0.0 }
    }

    /// When you change rooms.
    fn change(&self) -> f32 {
        let moved = self.step_in() + MOVE;
        match self.kind {
            Kind::Portal => moved + OPEN + WALK_OUT,
            Kind::Down | Kind::Up => moved,
        }
    }

    fn end(&self) -> f32 {
        let after = match self.kind {
            Kind::Portal => FADE,
            Kind::Down | Kind::Up => OPEN + WALK_OUT,
        };
        self.change() + after
    }

    /// Move along. Returns the new room at the moment you change to it.
    pub fn advance(&mut self, dt: f32) -> Option<Room> {
        self.time += dt;
        (self.time >= self.change()).then(|| self.to.take())?
    }

    pub fn done(&self) -> bool {
        self.to.is_none() && self.time >= self.end()
    }

    /// Whether the car is on its way, between two floors.
    pub fn runs(&self) -> bool {
        (self.step_in()..self.step_in() + MOVE).contains(&self.time)
    }

    pub fn arrived(&self) -> bool {
        self.to.is_none()
    }

    /// The opening of the car you are in, in the room you are now in. `None`
    /// if that room has just lost its lift.
    pub fn opening(&self, room: &Room) -> Option<Place> {
        let down_here = || room.lift.map(|lift| lift.place);
        match (self.kind, self.arrived()) {
            (Kind::Portal, true) => None,
            (Kind::Up, false) | (Kind::Down, true) => room.lift_up(),
            _ => down_here(),
        }
    }

    pub fn moving(&self) -> Moving {
        let moved = self.step_in() + MOVE;
        let aside = smooth((self.time - moved) / OPEN);
        if self.arrived() {
            Moving::Arriving(aside)
        } else if self.kind == Kind::Portal && self.time >= moved {
            Moving::ToPortal(aside)
        } else {
            let rounds = smooth((self.time - self.step_in()) / MOVE) * MOVE * 3.0;
            Moving::Between(if self.kind == Kind::Up {
                -rounds
            } else {
                rounds
            })
        }
    }

    /// Your view, in the room you are now in.
    pub fn camera(&self, room: &Room) -> Camera {
        let Some(opening) = self.opening(room) else {
            return match self.kind {
                Kind::Portal if self.arrived() => Camera::entering(room),
                _ if self.arrived() => arrive(room, &room.path),
                _ => self.from,
            };
        };
        let walked = (self.time - self.step_in() - MOVE - OPEN) / WALK_OUT;
        if self.arrived() {
            let here = at_panel(&near_panel(&opening, 0.0), self.view);
            let end = match self.kind {
                Kind::Up => out_of(&opening),
                // Straight ahead would be into the foyer's wall.
                _ => match &room.home {
                    Some(home) => home.in_foyer(),
                    None => Camera::entering(room),
                },
            };
            return Camera::between(&here, &end, walked);
        }
        let here = at_panel(&far_panel(&opening, 0.0), self.view);
        if self.kind == Kind::Portal && walked > 0.0 {
            let end = Camera {
                at: inside(&opening, 0.0, here.at.y, FAR - 0.3),
                ..here
            };
            return Camera::between(&here, &end, walked);
        }
        // You may choose before you have quite stepped in.
        Camera::between(&self.from, &here, self.time / STEP_IN)
    }

    /// How dark the picture is, from 0 to 1. Only a portal needs it.
    pub fn darkness(&self) -> f32 {
        if self.kind != Kind::Portal {
            return 0.0;
        }
        let from_change = self.time - self.change();
        let fade = if from_change < 0.0 { WALK_OUT } else { FADE };
        (1.0 - from_change.abs() / fade).clamp(0.0, 1.0)
    }

    /// Whether what you carry should be out of the way.
    pub fn hands_down(&self) -> bool {
        self.kind != Kind::Up && self.time < self.step_in() + MOVE
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        board::Board,
        room::Room,
        scan::{Entry, Kind as Entered, Listing},
    };
    use glam::vec2;

    fn room(path: &str, dirs: usize, crowded_above: bool) -> Room {
        let entry = |i| Entry {
            name: format!("d{i}").into(),
            kind: Entered::Dir,
        };
        Room::new(&Listing {
            path: path.into(),
            entries: (0..dirs).map(entry).collect(),
            crowded_above,
            home: false,
        })
    }

    const VIEWS: [Vec2; 4] = [
        vec2(1280.0, 800.0),
        vec2(1920.0, 1080.0),
        vec2(3440.0, 1440.0),
        vec2(900.0, 1200.0),
    ];

    #[test]
    fn the_whole_board_fits_the_screen() {
        for view in VIEWS {
            let room = room("/x", 9, false);
            let camera = room.at_board(view).unwrap();
            let board = room.board().unwrap();
            for corner in [Vec2::ZERO, Vec2::ONE] {
                let on = camera
                    .view_projection(view)
                    .project_point3(board.point(corner));
                assert!(on.x.abs() < 1.0 && on.y.abs() < 1.0, "{view}: {on}");
            }
        }
    }

    /// Ride from start to finish. Returns the camera's jumps between frames,
    /// apart from the change of rooms, and where it ends.
    fn ride(kind: Kind, here: Room, to: Room, view: Vec2) -> (f32, Camera, f32) {
        let start = match kind {
            Kind::Up => Camera::entering(&here),
            _ => here.at_board(view).unwrap(),
        };
        let panel = Panel::Board(Board::default().page(&[]));
        let mut ride = Ride::new(kind, panel, &start, view, to);
        let mut room = here;
        let (mut camera, mut jump, mut time) = (start, 0.0f32, 0.0);
        while !ride.done() {
            time += 1.0 / 60.0;
            assert!(time < 3.0, "it never ends");
            let changed = ride.advance(1.0 / 60.0);
            let next = match &changed {
                Some(new) => {
                    // Facing the same panel, as far from it as before.
                    let before =
                        ride_distance(&far_panel(&opening_before(kind, &room), 0.0), &camera);
                    let next = ride.camera(new);
                    if kind != Kind::Portal {
                        let near = near_panel(&ride.opening(new).unwrap(), 0.0);
                        assert!((ride_distance(&near, &next) - before).abs() < 1e-3);
                    }
                    assert!(next.forward().dot(camera.forward()) > 0.9999);
                    next
                }
                None => {
                    let next = ride.camera(&room);
                    jump = jump.max((next.at - camera.at).length());
                    next
                }
            };
            camera = next;
            room = changed.unwrap_or(room);
        }
        (jump, camera, time)
    }

    fn opening_before(kind: Kind, room: &Room) -> Place {
        match kind {
            Kind::Up => room.lift_up().unwrap(),
            _ => room.lift.unwrap().place,
        }
    }

    fn ride_distance(panel: &Place, camera: &Camera) -> f32 {
        (camera.at - panel.centre).dot(panel.normal())
    }

    #[test]
    fn a_ride_changes_rooms_unseen_and_takes_a_second() {
        for view in VIEWS {
            let many = || room("/x", 9, false);
            let child = || room("/x/d3", 2, true);
            let (jump, end, time) = ride(Kind::Down, many(), child(), view);
            assert!(jump < 0.6, "jumped {jump}");
            assert_eq!(end, Camera::entering(&child()));
            assert!((0.9..1.1).contains(&time), "took {time}");

            let (jump, end, _) = ride(Kind::Up, child(), many(), view);
            assert!(jump < 0.8, "jumped {jump}");
            let opening = many().lift.unwrap().place;
            assert!((end.at - opening.centre).length() < 1.5);
            assert!(end.forward().dot(opening.normal()) > 0.99);
            assert!(many().walked_into(&end, 1.0, 0.0).is_none());

            let elsewhere = || room("/y", 1, false);
            let (_, end, _) = ride(Kind::Portal, many(), elsewhere(), view);
            assert_eq!(end, Camera::entering(&elsewhere()));
        }
    }

    #[test]
    fn a_lift_that_vanishes_on_the_way_strands_nobody() {
        let view = VIEWS[0];
        for kind in [Kind::Down, Kind::Up] {
            let small = room("/x", 1, false);
            let panel = Panel::Up("/x".into());
            let mut ride = Ride::new(kind, panel, &Camera::entering(&small), view, small.clone());
            while !ride.done() {
                ride.advance(0.05);
                assert!(ride.camera(&small).at.is_finite());
            }
            assert_eq!(ride.camera(&small), Camera::entering(&small));
        }
    }

    #[test]
    fn a_portal_is_gone_through_in_the_dark() {
        let to = room("/y", 1, false);
        let panel = Panel::Up("/".into());
        let mut ride = Ride::new(Kind::Portal, panel, &Camera::entering(&to), VIEWS[0], to);
        assert_eq!(ride.darkness(), 0.0);
        while ride.advance(1.0 / 60.0).is_none() {}
        assert!(ride.darkness() > 0.85);
        while !ride.done() {
            ride.advance(1.0 / 60.0);
        }
        assert_eq!(ride.darkness(), 0.0);
    }
}
