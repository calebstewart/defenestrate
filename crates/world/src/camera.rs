//! Where you stand and where you look.

use crate::{
    roof::{self, beside_hatch},
    room::{CABINET, Place, Room},
};
use glam::{Mat4, Vec2, Vec3, vec2, vec3};

pub const EYE: f32 = 1.65;
/// Walking speed, metres per second.
pub const SPEED: f32 = 3.8;
/// How much faster running is.
pub const RUN: f32 = 2.5;
/// How close your middle gets to a wall.
pub(crate) const BODY: f32 = 0.35;
const MAX_PITCH: f32 = 1.45;
/// Half the picture's width at a distance of one metre: about 85 degrees.
pub(crate) const HALF_WIDTH: f32 = 1.0 / 1.1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub at: Vec3,
    /// Radians to the right of -z.
    pub yaw: f32,
    /// Radians above the horizon.
    pub pitch: f32,
}

impl Camera {
    /// Just inside a room's entrance, looking in.
    pub fn entering(room: &Room) -> Camera {
        if room.is_roof() {
            return beside_hatch();
        }
        // At home a step farther in, where you see the front as you always have.
        let back = if room.home.is_some() { 1.1 } else { 0.6 };
        Camera {
            at: vec3(0.0, EYE, room.floor.to.y - back),
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    /// The same view with your feet on the floor, and not in the middle of a hop.
    pub fn landed(&self) -> Camera {
        Camera {
            at: self.at.with_y(EYE),
            ..*self
        }
    }

    pub fn forward(&self) -> Vec3 {
        let flat = self.pitch.cos();
        vec3(
            self.yaw.sin() * flat,
            self.pitch.sin(),
            -self.yaw.cos() * flat,
        )
    }

    pub fn look(&mut self, right: f32, up: f32) {
        self.yaw = (self.yaw + right).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + up).clamp(-MAX_PITCH, MAX_PITCH);
    }

    /// Which way on the floor `ahead` and `right` point.
    pub(crate) fn heading(&self, ahead: f32, right: f32) -> Vec2 {
        let (sin, cos) = self.yaw.sin_cos();
        vec2(sin * ahead + cos * right, -cos * ahead + sin * right).normalize_or_zero()
    }

    /// The room changed around you: get out of its walls and furniture.
    pub fn settle(&mut self, room: &Room) {
        if !blocked(room, vec2(self.at.x, self.at.z)) {
            return;
        }
        let (from, to) = (room.floor.from + BODY + 0.01, room.floor.to - BODY - 0.01);
        self.at.x = self.at.x.clamp(from.x, to.x);
        self.at.z = self.at.z.clamp(from.y, to.y);
        if blocked(room, vec2(self.at.x, self.at.z)) {
            *self = Camera::entering(room);
        }
    }

    /// The direction through a point of the screen, (0, 0) being its top left
    /// and (1, 1) its bottom right.
    pub fn through(&self, screen: Vec2, view: Vec2) -> Vec3 {
        let ndc = vec3(screen.x * 2.0 - 1.0, 1.0 - screen.y * 2.0, 0.5);
        let far = self.view_projection(view).inverse().project_point3(ndc);
        (far - self.at).normalize()
    }

    /// Walk for `dt` seconds. `ahead` and `right` are -1, 0 or 1.
    pub fn walk(&mut self, room: &Room, ahead: f32, right: f32, dt: f32) {
        let way = self.heading(ahead, right) * SPEED * dt;
        // In short steps, or a slow frame would leave you well short of a wall
        // and out of reach of its doors.
        let steps = (way.length() / 0.03).ceil().max(1.0);
        for _ in 0..steps as u32 {
            // One axis at a time, so that you slide along what you walk into.
            for step in [vec2(way.x, 0.0), vec2(0.0, way.y)] {
                let to = vec2(self.at.x, self.at.z) + step / steps;
                if !blocked(room, to) {
                    self.at.x = to.x;
                    self.at.z = to.y;
                }
            }
        }
    }

    pub fn view_projection(&self, view: Vec2) -> Mat4 {
        self.projection(view, HALF_WIDTH * view.y / view.x)
    }

    /// The same as wide or narrow as you like: `high` is half the picture's height
    /// at a distance of one metre.
    pub(crate) fn projection(&self, view: Vec2, high: f32) -> Mat4 {
        let fov_y = 2.0 * high.atan();
        Mat4::perspective_rh_gl(fov_y, view.x / view.y, 0.08, 400.0)
            * Mat4::look_to_rh(self.at, self.forward(), Vec3::Y)
    }

    /// Square in front of a window, so close that one of its pixels covers one
    /// screen pixel. `window` and `view` are in pixels.
    pub fn facing(room: &Room, place: &Place, window: Vec2, view: Vec2) -> Camera {
        let pixel = place.size.x / window.x;
        let exact = pixel * view.x / 2.0 / HALF_WIDTH;
        // The opposite wall can be nearer than that.
        let size = room.floor.size();
        let reach = place.normal().abs().dot(vec3(size.x, 0.0, size.y)) - 0.1;
        let distance = exact.min(reach);
        // With an odd difference in size, the middle of the picture falls on a
        // pixel's edge in one and its centre in the other: half a pixel off.
        let odd = |a: f32, b: f32| (a - b).rem_euclid(2.0).round() % 2.0 * 0.5 * pixel;
        let at = place.centre
            + place.normal() * distance
            + place.right() * odd(view.x, window.x)
            + Vec3::Y * odd(view.y, window.y);
        Camera {
            at,
            yaw: (-place.angle).rem_euclid(std::f32::consts::TAU),
            pitch: 0.0,
        }
    }

    /// Between two views, turning the short way round. `t` runs from 0 to 1.
    pub fn between(a: &Camera, b: &Camera, t: f32) -> Camera {
        use std::f32::consts::{PI, TAU};
        let t = t.clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        let turn = (b.yaw - a.yaw + PI).rem_euclid(TAU) - PI;
        Camera {
            at: a.at.lerp(b.at, t),
            yaw: a.yaw + turn * t,
            pitch: a.pitch + (b.pitch - a.pitch) * t,
        }
    }
}

fn blocked(room: &Room, at: Vec2) -> bool {
    let cabinet = vec2(CABINET.x, CABINET.z) / 2.0 + BODY;
    let in_cabinet = |middle: Vec3| (at - vec2(middle.x, middle.z)).abs().cmplt(cabinet).all();
    let home = room.home.as_ref();
    let open = room.floor.holds(at, Vec2::splat(BODY)) || home.is_some_and(|h| h.open(at));
    let mut machines = room.machines();
    !open
        || room.cabinet.is_some_and(in_cabinet)
        || machines.any(|machine| machine.blocks(at))
        || home.is_some_and(|h| h.furnished(at))
        || (room.is_roof() && roof::blocks(at))
        || room.hall.is_some_and(|hall| !hall.stands_clear(at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        monitor::{Monitor, metres_per_pixel},
        scan::Listing,
    };

    fn room() -> Room {
        Room::new(&Listing {
            path: "/some/where".into(),
            entries: vec![],
            crowded_above: false,
            home: false,
        })
    }

    #[test]
    fn walks_the_way_it_looks() {
        let room = room();
        let mut camera = Camera::entering(&room);
        let start = camera.at;
        camera.walk(&room, 1.0, 0.0, 0.5);
        assert!((camera.at - start - vec3(0.0, 0.0, -SPEED * 0.5)).length() < 1e-4);

        camera.look(std::f32::consts::FRAC_PI_2, 0.0);
        let start = camera.at;
        camera.walk(&room, 1.0, 0.0, 0.5);
        assert!(camera.at.x > start.x + 1.0);
    }

    #[test]
    fn diagonal_is_no_faster() {
        let room = room();
        let mut camera = Camera::entering(&room);
        let start = camera.at;
        camera.walk(&room, 1.0, 1.0, 0.5);
        assert!(((camera.at - start).length() - SPEED * 0.5).abs() < 1e-4);
    }

    #[test]
    fn stays_inside_and_out_of_the_cabinet() {
        let room = room();
        for turn in 0..32 {
            let mut camera = Camera::entering(&room);
            camera.at.z = 0.0;
            camera.look(turn as f32 * 0.2, 0.0);
            for step in 0..600 {
                camera.walk(&room, 1.0, (step / 100 % 3) as f32 - 1.0, 1.0 / 60.0);
                assert!(!blocked(&room, vec2(camera.at.x, camera.at.z)));
            }
        }
    }

    #[test]
    fn slides_along_a_wall() {
        let room = room();
        let mut camera = Camera::entering(&room);
        camera.at = vec3(4.6, EYE, 3.0);
        camera.look(0.8, 0.0);
        camera.walk(&room, 1.0, 0.0, 0.2);
        assert!(camera.at.z < 2.7);
    }

    /// Where a point lands on the screen, in pixels from the top left.
    fn on_screen(camera: &Camera, view: Vec2, point: Vec3) -> Vec2 {
        let ndc = camera.view_projection(view).project_point3(point);
        vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0 * view
    }

    #[test]
    fn snapping_lines_pixels_up_exactly() {
        let room = room();
        for (monitor, view) in [
            (Monitor::new((1920, 1080), 1.0), vec2(1920.0, 1080.0)),
            (Monitor::new((1920, 1080), 1.0), vec2(1381.0, 801.0)),
            (Monitor::new((3840, 2160), 1.5), vec2(3840.0, 2160.0)),
            // Drawn less densely, to fit.
            (Monitor::new((3840, 2160), 1.5), vec2(1921.0, 1201.0)),
        ] {
            let usual = monitor.window();
            // Also one that chose a size of its own.
            for (pixels, spot) in [usual, vec2(333.0, 222.0)]
                .into_iter()
                .flat_map(|pixels| room.slots.iter().map(move |spot| (pixels, spot)))
            {
                let place = Place {
                    size: pixels * metres_per_pixel(spot.size, usual, pixels),
                    ..*spot
                };
                let density = monitor.density(view);
                let drawn = (pixels * density).round();
                let camera = Camera::snapped(&room, &place, pixels, density, view);
                let a = on_screen(&camera, view, place.point(Vec2::ZERO));
                let b = on_screen(&camera, view, place.point(Vec2::ONE));
                assert!((b - a - drawn).length() < 0.6, "{a} {b}, want {drawn}");
                assert!((a - a.round()).length() < 0.3, "corner off the grid: {a}");
                if pixels == usual {
                    assert!((b - a - drawn).length() < 0.05, "{a} {b}, want {drawn}");
                    assert!((a - a.round()).length() < 0.05, "corner off the grid: {a}");
                }
            }
        }
    }

    #[test]
    fn stands_back_from_a_window_too_large_for_the_view() {
        let room = room();
        let place = room.slots[0];
        let view = vec2(1000.0, 800.0);
        let camera = Camera::snapped(&room, &place, vec2(1360.0, 840.0), 1.0, view);
        let a = on_screen(&camera, view, place.point(Vec2::ZERO));
        let b = on_screen(&camera, view, place.point(Vec2::ONE));
        assert!(a.cmpgt(Vec2::ZERO).all() && b.cmplt(view).all(), "{a} {b}");
        assert!((b.x - a.x - 950.0).abs() < 1.0);
    }

    #[test]
    fn looks_through_the_screen() {
        let view = vec2(1280.0, 800.0);
        let mut camera = Camera::entering(&room());
        camera.look(0.7, -0.5);
        let middle = camera.through(vec2(0.5, 0.5), view);
        assert!((middle - camera.forward()).length() < 1e-3);
        let point = camera.at + camera.through(vec2(0.2, 0.9), view) * 3.0;
        let back = on_screen(&camera, view, point) / view;
        assert!((back - vec2(0.2, 0.9)).length() < 1e-3);
    }

    #[test]
    fn a_changed_room_does_not_leave_you_in_a_wall() {
        let mut camera = Camera::entering(&room());
        for at in [vec3(80.0, EYE, -80.0), vec3(4.4, EYE, -4.4)] {
            camera.at = at;
            camera.settle(&room());
            assert!(!blocked(&room(), vec2(camera.at.x, camera.at.z)));
        }
    }

    #[test]
    fn turns_the_short_way() {
        let from = Camera {
            at: Vec3::ZERO,
            yaw: 0.1,
            pitch: 0.0,
        };
        let to = Camera { yaw: 6.2, ..from };
        let mid = Camera::between(&from, &to, 0.5);
        assert!(mid.yaw.abs() < 0.2);
    }
}
