//! The clipboard in your bag: how its board, its page and the flags at its side lie, and
//! where it is while you hold it. What is on the pages is none of this.
//!
//! It is laid out in units of its own, from its top left corner: to the right, down, and
//! out of the page towards you.

use crate::{
    aim::onto,
    camera::{Camera, HALF_WIDTH},
    carry::Arms,
    hands::{basis, between},
    room::Quad,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::ops::Range;

/// The whole of it, with the clip, which sticks out at the top.
pub const SIZE: Vec2 = vec2(600.0, 820.0);
/// Where the board begins below that.
pub const TOP: f32 = 28.0;
/// The page on it.
pub const PAGE: Vec2 = vec2(520.0, 696.0);
pub const PAGE_AT: Vec2 = vec2(40.0, 76.0);
/// A flag for each page, or for so many of them.
pub const FLAG: Vec2 = vec2(350.0, 52.0);
pub const FLAGS: usize = 8;
/// How much wider that of the page you look at is.
pub const WIDER: f32 = 42.0;
/// Where the first is, and how far they are apart. Their left ends are behind the board.
const FLAGS_AT: Vec2 = vec2(540.0, 110.0);
const APART: f32 = 62.0;

/// Seconds for a page to go over the clip, or to come back.
pub const TURN: f32 = 0.22;

/// What is under the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Page,
    /// The flag in this row.
    Flag(usize),
    /// Anything else of it.
    Board,
}

/// The pages that get a flag, if you look at this one of so many.
pub fn flagged(looking: usize, count: usize) -> Range<usize> {
    let most = count.saturating_sub(FLAGS);
    let from = (looking + 1).saturating_sub(FLAGS - 2).min(most);
    from..(from + FLAGS).min(count)
}

/// Where it is, and which way each of its units goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    at: Vec3,
    right: Vec3,
    down: Vec3,
    out: Vec3,
}

impl Pose {
    /// Filling this.
    pub fn on(quad: &Quad) -> Pose {
        let right = quad.across / SIZE.x;
        let normal = quad.down.cross(quad.across).normalize_or(Vec3::Y);
        Pose {
            at: quad.centre - (quad.across + quad.down) / 2.0,
            right,
            down: quad.down / SIZE.y,
            out: normal * right.length(),
        }
    }

    pub fn point(&self, at: Vec2, out: f32) -> Vec3 {
        self.at + self.right * at.x + self.down * at.y + self.out * out
    }

    /// Something flat on it, this far out.
    pub fn area(&self, from: Vec2, size: Vec2, out: f32) -> Quad {
        Quad {
            centre: self.point(from + size / 2.0, out),
            across: self.right * size.x,
            down: self.down * size.y,
        }
    }

    pub fn page(&self) -> Quad {
        self.area(PAGE_AT, PAGE, 0.0)
    }

    /// The page on its way over the clip, where it is rolled up at the end of it. `t` runs
    /// from 0 to 1. Says whether you see its back.
    pub fn turning(&self, t: f32) -> (Quad, bool) {
        let t = t.clamp(0.0, 1.0);
        let (sin, cos) = (t * 2.5).sin_cos();
        let length = PAGE.y * (1.0 - t);
        let down = self.down * (cos * length) + self.out * (sin * length);
        let top = self.point(PAGE_AT + vec2(PAGE.x / 2.0, 0.0), 2.0);
        let quad = Quad {
            centre: top + down / 2.0,
            across: self.right * PAGE.x,
            down,
        };
        (quad, cos < 0.0)
    }

    /// The flag in this row, which lies behind the board.
    pub fn flag(&self, row: usize, wide: bool) -> Quad {
        let wider = if wide { WIDER } else { 0.0 };
        let from = FLAGS_AT + Vec2::Y * APART * row as f32;
        self.area(from, FLAG + Vec2::X * wider, -18.0)
    }

    /// What you look at along `way`, with so many flags of which one is wider.
    pub fn pointed(&self, eye: Vec3, way: Vec3, flags: usize, wide: Option<usize>) -> Option<Spot> {
        let hit = |quad: &Quad| onto(eye, way, quad).is_some();
        if hit(&self.page()) {
            return Some(Spot::Page);
        }
        if hit(&self.area(Vec2::ZERO, SIZE, 0.0)) {
            return Some(Spot::Board);
        }
        (0..flags)
            .find(|row| hit(&self.flag(*row, wide == Some(*row))))
            .map(Spot::Flag)
    }
}

/// Held up in front of you, with room for the flags. Near enough never to poke through a
/// wall.
fn before_you(camera: &Camera, view: Vec2) -> Quad {
    const AWAY: f32 = 0.2;
    let [right, up, ahead] = basis(camera);
    let half = vec2(HALF_WIDTH, HALF_WIDTH * view.y / view.x) * AWAY;
    let wide = FLAGS_AT.x + FLAG.x + WIDER;
    let unit = (2.0 * half.y * 0.88 / SIZE.y).min(2.0 * half.x * 0.94 / wide);
    // All of it is in the middle, and a little higher, above the caption.
    let middle = vec3((SIZE.x - wide) / 2.0 * unit, half.y * 0.05, AWAY);
    Quad {
        centre: camera.at + right * middle.x + up * middle.y + ahead * middle.z,
        across: right * SIZE.x * unit,
        down: -up * SIZE.y * unit,
    }
}

impl Arms {
    /// Where the clipboard is while you hold it: low on your right if `up` is 0, in front
    /// of you if it is 1. `view` is the picture's size.
    pub fn hold_clipboard(&self, camera: &Camera, up: f32, view: Vec2) -> Pose {
        let hand = self.hold(camera, SIZE);
        Pose::on(&between(&hand, &before_you(camera, view), up))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::BODY;

    fn camera() -> Camera {
        Camera {
            at: vec3(1.0, 1.65, -2.0),
            yaw: 0.8,
            pitch: -0.4,
        }
    }

    #[test]
    fn held_up_all_of_it_is_in_the_picture_and_can_be_pointed_at() {
        let camera = camera();
        for view in [
            vec2(1280.0, 800.0),
            vec2(1920.0, 1080.0),
            vec2(1024.0, 768.0),
        ] {
            let pose = Arms::default().hold_clipboard(&camera, 1.0, view);
            let seen = |at: Vec3| {
                assert!(at.distance(camera.at) < BODY, "pokes through a wall");
                let ndc = camera.view_projection(view).project_point3(at);
                assert!(ndc.x.abs() < 1.0 && ndc.y.abs() < 1.0, "{ndc} of {view}");
            };
            seen(pose.point(Vec2::ZERO, 0.0));
            seen(pose.point(SIZE, 0.0));
            let last = pose.flag(FLAGS, true);
            seen(last.centre + last.across / 2.0);
            let at = |to: Vec3| pose.pointed(camera.at, to - camera.at, FLAGS, Some(2));
            assert_eq!(at(pose.page().centre), Some(Spot::Page));
            assert_eq!(at(pose.point(vec2(10.0, 400.0), 0.0)), Some(Spot::Board));
            for row in 0..FLAGS {
                // Its end, as the rest may be behind the board.
                let flag = pose.flag(row, row == 2);
                let end = flag.centre + flag.across * 0.45;
                assert_eq!(at(end), Some(Spot::Flag(row)));
            }
            let beside = pose.point(vec2(-60.0, 400.0), 0.0);
            assert_eq!(at(beside), None);
            assert_eq!(at(pose.flag(FLAGS, false).centre), None);
        }
    }

    #[test]
    fn a_page_goes_over_the_clip_without_touching_your_nose() {
        let camera = camera();
        let pose = Arms::default().hold_clipboard(&camera, 1.0, vec2(1280.0, 800.0));
        let (flat, back) = pose.turning(0.0);
        assert!(!back && flat.centre.distance(pose.page().centre) < 1e-3);
        for step in 0..=20 {
            let (quad, _) = pose.turning(step as f32 / 20.0);
            let end = quad.centre + quad.down / 2.0;
            let ahead = (end - camera.at).dot(camera.forward());
            assert!(ahead > 0.085, "{ahead} away at {step}");
        }
        let (gone, back) = pose.turning(1.0);
        assert!(back && gone.down.length() < 1e-6);
    }

    #[test]
    fn the_page_you_look_at_always_has_a_flag() {
        for count in 0..40 {
            for looking in 0..count {
                let shown = flagged(looking, count);
                assert!(shown.contains(&looking), "{looking} of {count}: {shown:?}");
                assert_eq!(shown.len(), count.min(FLAGS));
            }
        }
        assert_eq!(flagged(0, 0), 0..0);
        assert_eq!(flagged(3, 30), 0..8);
        assert_eq!(flagged(29, 30), 22..30);
    }
}
