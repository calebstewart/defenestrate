//! The camera and the camcorder: where they stand on the dresser, how you hold
//! them, and the shape of what comes out of them.

use crate::{
    aim::meets,
    camera::{Camera, HALF_WIDTH},
    carry::Arms,
    hands::{NEARER, basis},
    home::{Home, Kind},
    room::Quad,
};
use glam::{Quat, Vec2, Vec3, vec2, vec3};

/// One of the two, which you take along if you like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lens {
    Camera,
    Camcorder,
}

/// The shape of a photo with its white border, and of a tape.
pub const PHOTO: Vec2 = vec2(3.0, 2.36);
pub const TAPE: Vec2 = vec2(3.0, 1.7);

/// How high the top of the dresser is.
pub const DRESSER: f32 = 0.88;

impl Lens {
    pub const ALL: [Lens; 2] = [Lens::Camera, Lens::Camcorder];

    pub fn name(self) -> &'static str {
        match self {
            Lens::Camera => "camera",
            Lens::Camcorder => "camcorder",
        }
    }

    /// How wide, high and long it is, to all of its ends. It looks along its
    /// length.
    pub fn size(self) -> Vec3 {
        match self {
            Lens::Camera => vec3(0.17, 0.165, 0.14),
            Lens::Camcorder => vec3(0.11, 0.165, 0.29),
        }
    }
}

/// The room one of them takes up on the dresser, there or not.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stand {
    pub low: Vec3,
    pub high: Vec3,
}

impl Stand {
    /// How far along a ray it is, if the ray meets it.
    pub fn hit(&self, from: Vec3, way: Vec3) -> Option<f32> {
        meets(self.low, self.high, from, way)
    }

    pub fn middle(&self) -> Vec3 {
        (self.low + self.high) / 2.0
    }

    /// Its side towards the room.
    pub fn front(&self) -> Quad {
        let size = self.high - self.low;
        Quad {
            centre: self.middle().with_x(self.high.x),
            across: Vec3::NEG_Z * size.z,
            down: Vec3::NEG_Y * size.y,
        }
    }
}

impl Home {
    pub fn stand(&self, lens: Lens) -> Stand {
        let dresser = self.furniture.iter().find(|p| p.kind == Kind::Dresser);
        let from = dresser.map_or(Vec2::ZERO, |piece| piece.floor.from);
        let Vec3 {
            x: wide,
            y: high,
            z: long,
        } = lens.size();
        // Between the books and the picture. The camera looks into the room, and
        // the camcorder along the wall.
        let (along, size) = match lens {
            Lens::Camera => (1.05, vec3(long, high, wide)),
            Lens::Camcorder => (0.74, vec3(wide, high, long)),
        };
        let foot = vec3(from.x + 0.3, DRESSER, from.y + along);
        let half = vec3(size.x / 2.0, 0.0, size.z / 2.0);
        Stand {
            low: foot - half,
            high: foot + half + Vec3::Y * size.y,
        }
    }
}

/// Where one is and how it is turned. In its own terms x is to its right, y up
/// and z the way it looks, from the middle of the space it takes up.
#[derive(Debug, Clone, Copy)]
pub struct Pose {
    pub at: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub ahead: Vec3,
}

impl Pose {
    pub fn point(&self, own: Vec3) -> Vec3 {
        self.at + self.right * own.x + self.up * own.y + self.ahead * own.z
    }

    pub fn standing(home: &Home, lens: Lens) -> Pose {
        let ahead = match lens {
            Lens::Camera => Vec3::X,
            Lens::Camcorder => Vec3::Z,
        };
        Pose {
            at: home.stand(lens).middle(),
            right: ahead.cross(Vec3::Y),
            up: Vec3::Y,
            ahead,
        }
    }

    /// In the bag: the camera on its back and the camcorder on its side, filling
    /// this.
    pub fn lying(lens: Lens, on: &Quad) -> Pose {
        let out = on.down.cross(on.across).normalize_or(Vec3::Y);
        let size = lens.size();
        match lens {
            Lens::Camera => {
                let (right, up) = (on.across / size.x, -on.down / size.y);
                Pose {
                    at: on.centre,
                    right,
                    up,
                    ahead: out * right.length(),
                }
            }
            Lens::Camcorder => {
                let (ahead, up) = (on.across / size.z, -on.down / size.y);
                Pose {
                    at: on.centre,
                    right: out * ahead.length(),
                    up,
                    ahead,
                }
            }
        }
    }

    /// The shape of the space it needs there.
    pub fn shape(lens: Lens) -> Vec2 {
        let size = lens.size();
        match lens {
            Lens::Camera => vec2(size.x, size.y),
            Lens::Camcorder => vec2(size.z, size.y),
        }
    }
}

/// How far away something is when you hold it up to look at.
const UP: f32 = 0.27;

/// Something flat of this shape, held up in front of you, with room for a button beneath.
pub fn before_you(camera: &Camera, view: Vec2, shape: Vec2) -> Quad {
    let [right, up, ahead] = basis(camera);
    let half = vec2(HALF_WIDTH, HALF_WIDTH * view.y / view.x) * UP;
    let size = shape * (2.0 * half * vec2(0.8, 0.68) / shape).min_element();
    Quad {
        centre: camera.at + ahead * UP + up * half.y * 0.18,
        across: right * size.x,
        down: -up * size.y,
    }
}

impl Arms {
    /// Where it is while you hold it, or on its way to your eye: `raised` runs
    /// from 0 to 1.
    pub fn hold_lens(&self, camera: &Camera, raised: f32) -> Pose {
        let sway = self.sway();
        let t = raised * raised * (3.0 - 2.0 * raised);
        let low = vec3(
            0.165 + 0.012 * sway.side,
            -0.125 - 0.008 * sway.step - 0.003 * sway.swing,
            0.37 + 0.008 * sway.lead,
        );
        let at = low.lerp(vec3(0.0, -0.02, 0.28), t) - Vec3::Y * 0.36 * sway.lowered;
        let turn = Quat::from_rotation_y((-0.42 - 0.04 * sway.lead) * (1.0 - t))
            * Quat::from_rotation_x((-0.12 - 0.02 * sway.step) * (1.0 - t));
        let [right, up, ahead] = basis(camera);
        let seen = |v: Vec3| right * v.x + up * v.y + ahead * v.z;
        Pose {
            at: camera.at + seen(at) * NEARER,
            right: seen(turn * Vec3::X) * NEARER,
            up: seen(turn * Vec3::Y) * NEARER,
            ahead: seen(turn * Vec3::Z) * NEARER,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        aim::aim,
        camera::{BODY, EYE},
        room::Room,
        scan::Listing,
        workspace::Workspace,
    };

    fn room() -> Room {
        Room::new(&Listing {
            path: "/home/me".into(),
            entries: vec![],
            crowded_above: false,
            home: true,
        })
    }

    #[test]
    fn they_stand_on_the_dresser_beside_each_other() {
        let room = room();
        let home = room.home.as_ref().unwrap();
        let dresser = home.furniture.iter().find(|p| p.kind == Kind::Dresser);
        let floor = dresser.unwrap().floor;
        let [camera, camcorder] = Lens::ALL.map(|lens| home.stand(lens));
        for stand in [camera, camcorder] {
            assert!(stand.low.x > floor.from.x && stand.high.x < floor.to.x);
            // Past the books, and short of the picture.
            assert!(stand.low.z > floor.from.y + 0.52, "{stand:?}");
            assert!(stand.high.z < floor.from.y + 1.2, "{stand:?}");
            assert!(stand.high.y < DRESSER + 0.2);
        }
        assert!(camcorder.high.z + 0.05 < camera.low.z);
    }

    /// From wherever you can stand, neither is in the way of the rack, and the
    /// rack not of them.
    #[test]
    fn the_rack_and_they_can_all_be_aimed_at() {
        let room = room();
        let home = room.home.as_ref().unwrap();
        let mut stood = 0;
        for x in (-49..30).step_by(5) {
            for z in (20..85).step_by(5) {
                let at = vec2(x as f32, z as f32) / 10.0;
                if home.furnished(at) || !room.floor.holds(at, Vec2::splat(BODY)) {
                    continue;
                }
                stood += 1;
                let eye = vec3(at.x, EYE, at.y);
                for workspace in Workspace::all() {
                    let row = home.rack.row(workspace);
                    for corner in [vec2(0.0, 1.0), vec2(0.5, 0.5), Vec2::ONE] {
                        let way = row.point(corner) - eye;
                        for lens in Lens::ALL {
                            assert_eq!(home.stand(lens).hit(eye, way), None, "{lens:?} from {at}");
                        }
                    }
                }
                for lens in Lens::ALL {
                    let stand = home.stand(lens);
                    let way = stand.middle() - eye;
                    let near = stand.hit(eye, way).unwrap();
                    let camera = Camera {
                        at: eye,
                        yaw: way.x.atan2(-way.z),
                        pitch: (way.y / way.length()).asin(),
                    };
                    let rows = Workspace::all().map(|w| home.rack.row(w));
                    let row = aim(&camera, rows);
                    assert!(row.is_none_or(|hit| hit.distance > near * way.length()));
                }
            }
        }
        assert!(stood > 50);
    }

    #[test]
    fn held_or_raised_they_stay_clear_of_walls_and_out_of_your_way() {
        let view = vec2(1280.0, 800.0);
        for (yaw, pitch) in [(0.0, 0.0), (2.0, 1.4), (4.0, -1.4)] {
            let camera = Camera {
                at: vec3(1.0, EYE, -2.0),
                yaw,
                pitch,
            };
            let seen = |at| camera.view_projection(view).project_point3(at);
            let mut arms = Arms::default();
            for lens in Lens::ALL {
                for raised in [0.0, 0.5, 1.0] {
                    let pose = arms.hold_lens(&camera, raised);
                    for z in [-0.5, 0.5] {
                        let end = pose.point(lens.size() * vec3(0.5, 0.5, z));
                        assert!(end.distance(camera.at) < BODY);
                    }
                }
            }
            let low = seen(arms.hold_lens(&camera, 0.0).at);
            assert!(low.x > 0.3 && low.x < 0.9 && low.y < -0.3, "{low}");
            assert!(seen(arms.hold_lens(&camera, 1.0).at).x.abs() < 1e-3);
            arms.lower(true, 1.0);
            let top = arms.hold_lens(&camera, 0.0).point(Vec3::Y * 0.09);
            assert!(seen(top).y < -1.0, "still in view: {}", seen(top));
        }
    }

    #[test]
    fn held_up_it_fits_any_picture() {
        let camera = Camera {
            at: vec3(1.0, EYE, -2.0),
            yaw: 0.4,
            pitch: -0.3,
        };
        for view in [vec2(1280.0, 800.0), vec2(800.0, 1200.0)] {
            for shape in [PHOTO, TAPE] {
                let quad = before_you(&camera, view, shape);
                for (x, y) in [(-0.5, -0.5), (0.5, 0.5)] {
                    let at = quad.centre + quad.across * x + quad.down * y;
                    let seen = camera.view_projection(view).project_point3(at);
                    assert!(seen.x.abs() < 0.9 && seen.y.abs() < 0.95, "{seen}");
                }
                assert!(quad.centre.distance(camera.at) < BODY);
            }
        }
    }
}
