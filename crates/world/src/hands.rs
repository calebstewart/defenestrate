//! What you hold: which thing, how you switch to another, and how the key and
//! a raised thing sit in front of you.

use crate::{
    camera::{BODY, Camera},
    carry::Arms,
    gun::Gun,
    lens::Lens,
    porch::Key,
    room::Quad,
    workspace::Workspace,
};
use glam::{Vec2, Vec3, vec2, vec3};

/// The most the tablet's screen would take up, were it to hang on a wall. Like
/// any window, the one on it is scaled to fit.
pub const SCREEN: Vec2 = vec2(3.3, 2.1);

/// Something to hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Gun(Gun),
    /// It locks.
    Key,
    /// It has a terminal in it.
    Tablet,
    /// It opens applications.
    Rolodex,
    /// The camera or the camcorder.
    Lens(Lens),
    /// A window you carry, by its number.
    Window(u32),
    /// A file out of a cabinet, or a copy of one, by a number of its own.
    File(u32),
    /// A photo or a tape, by a number of its own.
    Keepsake(u32),
}

impl Item {
    /// Whether it is yours only for a while, and you go back to what you held
    /// before.
    fn passing(self) -> bool {
        matches!(self, Item::Window(_) | Item::File(_) | Item::Keepsake(_))
    }

    /// The number key that takes it: 1 to 5 are always the workspaces, whether
    /// you have their guns or not. The
    /// camera and the camcorder have none, nor has what comes and goes.
    pub fn digit(self) -> Option<u32> {
        match self {
            Item::Gun(Gun::Workspace(workspace)) => Some(workspace.number()).filter(|n| *n <= 5),
            Item::Gun(Gun::Home) => Some(6),
            Item::Key => Some(7),
            Item::Tablet => Some(8),
            Item::Rolodex => Some(9),
            Item::Lens(_) | Item::Window(_) | Item::File(_) | Item::Keepsake(_) => None,
        }
    }
}

/// What you have with you, in the order the wheel goes through it: what you
/// always have, the guns you took off the rack, what you took off the dresser,
/// and then these windows, files and keepsakes.
pub fn items(guns: &[Workspace], lenses: &[Lens], more: &[Item]) -> Vec<Item> {
    let guns = guns.iter().map(|w| Item::Gun(Gun::Workspace(*w)));
    let first = [Item::Gun(Gun::Home)].into_iter().chain(guns);
    let others = [Item::Key, Item::Tablet, Item::Rolodex];
    let lenses = lenses.iter().map(|lens| Item::Lens(*lens));
    let all = first.chain(others).chain(lenses);
    all.chain(more.iter().copied()).collect()
}

/// The one `by` places further on, and round again.
pub fn along(items: &[Item], from: Item, by: isize) -> Item {
    let at = items.iter().position(|item| *item == from).unwrap_or(0);
    items[(at as isize + by).rem_euclid(items.len() as isize) as usize]
}

#[derive(Debug, Clone)]
pub struct Hands {
    held: Item,
    /// What you still see in them, on its way down, while they change.
    shown: Item,
    /// What they held before the window or the file.
    before: Item,
    /// How far the wheel has turned towards the next notch.
    turned: f64,
}

impl Default for Hands {
    fn default() -> Hands {
        Hands {
            held: Item::Gun(Gun::Home),
            shown: Item::Gun(Gun::Home),
            before: Item::Gun(Gun::Home),
            turned: 0.0,
        }
    }
}

impl Hands {
    /// What a click uses. That changes at once.
    pub fn held(&self) -> Item {
        self.held
    }

    /// What there is to see, which has to come up first.
    pub fn shown(&self) -> Item {
        self.shown
    }

    pub fn changing(&self) -> bool {
        self.held != self.shown
    }

    /// Switch to something else.
    pub fn take(&mut self, item: Item) {
        if item.passing() && !self.held.passing() {
            self.before = self.held;
        }
        self.held = item;
    }

    /// Go back to what you held before the window or the file, but keep that.
    pub fn stow(&mut self) {
        if self.held.passing() {
            self.held = self.before;
        }
    }

    /// The window is in your hands already: off the wall, say.
    pub fn grab_window(&mut self, id: u32) {
        self.take(Item::Window(id));
        self.shown = Item::Window(id);
    }

    /// You do not carry this window or file any more. True if it was in your
    /// hands, which then hold what they did before.
    pub fn lose(&mut self, item: Item) -> bool {
        let held = self.held == item;
        if held {
            self.held = self.before;
        }
        if self.shown == item {
            self.shown = self.held;
        }
        held
    }

    /// You have this no more, and it was yours to keep: you hold your first
    /// gun instead, if you held it.
    pub fn give_up(&mut self, item: Item) {
        for held in [&mut self.held, &mut self.shown, &mut self.before] {
            if *held == item {
                *held = Item::Gun(Gun::Home);
            }
        }
    }

    /// A window goes by another number from now on.
    pub fn renumber(&mut self, from: u32, to: u32) {
        for item in [&mut self.held, &mut self.shown] {
            if *item == Item::Window(from) {
                *item = Item::Window(to);
            }
        }
    }

    /// They are out of view, so they can change what they hold.
    pub fn swap(&mut self) {
        self.shown = self.held;
    }

    /// Turn the wheel by this many notches, down being positive. Says which
    /// way to go once that adds up to one: touchpads send crumbs.
    pub fn turn(&mut self, by: f64) -> isize {
        if self.turned * by < 0.0 {
            self.turned = 0.0;
        }
        self.turned += by;
        // Not exactly one, or rounding would swallow a notch.
        if self.turned.abs() < 0.999 {
            return 0;
        }
        self.turned = 0.0;
        by.signum() as isize
    }
}

/// The key and the Rolodex are this much smaller and nearer than they look, like
/// the gun.
pub(crate) const NEARER: f32 = 0.55;
/// How far away something raised is.
const RAISED: f32 = 0.27;

/// Your right, up, and ahead.
pub(crate) fn basis(camera: &Camera) -> [Vec3; 3] {
    let (sin, cos) = camera.yaw.sin_cos();
    let right = vec3(cos, 0.0, sin);
    let ahead = camera.forward();
    [right, right.cross(ahead), ahead]
}

impl Arms {
    /// Where the key is while you hold it, and at what scale.
    pub fn hold_key(&self, camera: &Camera) -> (Key, f32) {
        let sway = self.sway();
        let [right, up, ahead] = basis(camera);
        let seen = |v: Vec3| right * v.x + up * v.y + ahead * v.z;
        let at = vec3(
            0.16 + 0.012 * sway.side,
            -0.12 - 0.008 * sway.step - 0.003 * sway.swing - 0.36 * sway.lowered,
            0.3 + 0.008 * sway.lead,
        );
        let tip = vec3(-0.35 - 0.05 * sway.side, 0.62, 0.55 + 0.05 * sway.lead).normalize();
        let edge = vec3(-0.85, -0.5, 0.0).reject_from(tip).normalize();
        let key = Key {
            bow: camera.at + seen(at) * NEARER,
            tip: seen(tip),
            up: seen(edge),
        };
        (key, 0.17 * NEARER)
    }
}

/// Something flat that `eye` looks at squarely, as `camera` would see it held
/// up in front of it: no different, wherever that looks, but too near to poke
/// through a wall. The thing at `middle` is where you hold it.
pub fn raised(quad: &Quad, middle: Vec3, eye: &Camera, camera: &Camera) -> Quad {
    let [from, to] = [basis(eye), basis(camera)];
    let share = RAISED / (middle - eye.at).dot(eye.forward());
    let turned = |v: Vec3| {
        (0..3)
            .map(|i| to[i] * v.dot(from[i]) * share)
            .fold(Vec3::ZERO, |a, b| a + b)
    };
    Quad {
        centre: camera.at + turned(quad.centre - eye.at),
        across: turned(quad.across),
        down: turned(quad.down),
    }
}

/// On its way from your hand to in front of you, or back. `t` runs from 0 to 1.
pub fn between(hand: &Quad, up: &Quad, t: f32) -> Quad {
    if t >= 1.0 {
        // To the pixel.
        return *up;
    }
    let t = t * t * (3.0 - 2.0 * t);
    Quad {
        centre: hand.centre.lerp(up.centre, t),
        across: hand.across.lerp(up.across, t),
        down: hand.down.lerp(up.down, t),
    }
}

const _: () = assert!(RAISED < BODY);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::Place;

    const GUN: Item = Item::Gun(Gun::Home);

    #[test]
    fn goes_round_all_the_windows_you_carry() {
        let go = |windows: &[u32], from, by| {
            let windows: Vec<_> = windows.iter().map(|id| Item::Window(*id)).collect();
            along(&items(&[], &[], &windows), from, by)
        };
        assert_eq!(go(&[], GUN, 1), Item::Key);
        assert_eq!(go(&[], Item::Rolodex, 1), GUN);
        assert_eq!(go(&[], GUN, -1), Item::Rolodex);
        assert_eq!(go(&[7, 3], Item::Rolodex, 1), Item::Window(7));
        assert_eq!(go(&[7, 3], Item::Window(7), 1), Item::Window(3));
        assert_eq!(go(&[7, 3], Item::Window(3), 1), GUN);
        assert_eq!(go(&[7, 3], GUN, -1), Item::Window(3));
    }

    #[test]
    fn nothing_brings_back_a_gun_you_gave_up() {
        let gun = Item::Gun(Gun::Workspace(Workspace::numbered(1).unwrap()));
        let mut hands = Hands::default();
        hands.take(gun);
        hands.grab_window(3);
        hands.give_up(gun);
        assert_eq!(hands.held(), Item::Window(3));
        hands.lose(Item::Window(3));
        assert_eq!((hands.held(), hands.shown()), (GUN, GUN));
    }

    #[test]
    fn guns_off_the_rack_come_after_the_first() {
        let guns: Vec<_> = [2, 4].into_iter().filter_map(Workspace::numbered).collect();
        let all = items(&guns, &Lens::ALL, &[Item::Window(7)]);
        let digits: Vec<_> = all.iter().map(|item| item.digit()).collect();
        let wanted = [Some(6), Some(2), Some(4), Some(7), Some(8), Some(9)];
        assert_eq!(digits[..6], wanted);
        assert_eq!(digits[6..], [None; 3]);
        assert_eq!(along(&all, GUN, 1), Item::Gun(Gun::Workspace(guns[0])));
        // One that you put back leaves the wheel where it starts.
        assert_eq!(along(&items(&[], &[], &[]), all[1], 1), Item::Key);
    }

    #[test]
    fn acts_at_once_but_shows_it_once_it_is_up() {
        let mut hands = Hands::default();
        hands.take(Item::Key);
        assert_eq!((hands.held(), hands.shown()), (Item::Key, GUN));
        // Spun past: it never comes up.
        hands.take(Item::Tablet);
        hands.swap();
        assert_eq!(hands.shown(), Item::Tablet);
        assert!(!hands.changing());
    }

    #[test]
    fn hands_go_back_to_what_they_held_before_the_window() {
        let mut hands = Hands::default();
        hands.take(Item::Tablet);
        hands.grab_window(1);
        assert_eq!(hands.shown(), Item::Window(1));
        // From one window to the next, that is still the tablet.
        hands.take(Item::Window(2));
        hands.swap();
        hands.renumber(2, 5);
        assert!(!hands.lose(Item::Window(1)));
        assert_eq!(hands.held(), Item::Window(5));
        assert!(hands.lose(Item::Window(5)));
        assert_eq!((hands.held(), hands.shown()), (Item::Tablet, Item::Tablet));

        // Tucked away, it goes without a trace.
        hands.grab_window(1);
        hands.take(Item::Key);
        hands.swap();
        assert!(!hands.lose(Item::Window(1)));
        assert_eq!(hands.held(), Item::Key);

        // Files are no different, also mixed with windows.
        hands.take(Item::File(1));
        hands.take(Item::Window(1));
        assert!(!hands.lose(Item::File(1)));
        assert!(hands.lose(Item::Window(1)));
        assert_eq!(hands.held(), Item::Key);
    }

    #[test]
    fn crumbs_add_up_to_a_notch() {
        let mut hands = Hands::default();
        assert_eq!(hands.turn(1.0), 1);
        assert_eq!(hands.turn(-1.0), -1);
        let steps: Vec<_> = (0..20).map(|_| hands.turn(0.1)).collect();
        assert_eq!(steps.iter().sum::<isize>(), 2);
        assert_eq!(hands.turn(0.6), 0);
        assert_eq!(hands.turn(-0.6), 0, "turning back starts over");
    }

    fn looking(yaw: f32, pitch: f32) -> Camera {
        Camera {
            at: vec3(1.0, 1.65, -2.0),
            yaw,
            pitch,
        }
    }

    #[test]
    fn you_hold_the_key_low_on_the_right_and_out_of_the_walls() {
        let view = vec2(1280.0, 800.0);
        for camera in [looking(0.0, 0.0), looking(2.0, 1.4), looking(4.0, -1.4)] {
            let mut arms = Arms::default();
            let (key, scale) = arms.hold_key(&camera);
            let seen = |at| camera.view_projection(view).project_point3(at);
            let bow = seen(key.bow);
            assert!(bow.x > 0.3 && bow.x < 1.0 && bow.y < -0.3, "{bow}");
            let tip = key.bow + key.tip * 0.84 * scale;
            for at in [key.bow, tip] {
                assert!(at.distance(camera.at) < BODY);
            }
            arms.lower(true, 1.0);
            let (key, scale) = arms.hold_key(&camera);
            let tip = seen(key.bow + key.tip * 0.84 * scale);
            assert!(tip.y < -1.0, "still in view: {tip}");
        }
    }

    #[test]
    fn raised_it_looks_the_same_wherever_you_look() {
        let view = vec2(1281.0, 801.0);
        let place = Place {
            centre: Vec3::ZERO,
            angle: 0.0,
            size: SCREEN,
        };
        let eye = Camera {
            at: vec3(0.002, -0.001, 2.6),
            yaw: 0.0,
            pitch: 0.0,
        };
        let on_screen = |camera: &Camera, at| {
            let ndc = camera.view_projection(view).project_point3(at);
            vec2(ndc.x, ndc.y) * view / 2.0
        };
        for camera in [looking(0.3, 0.0), looking(3.0, 1.45), looking(5.0, -1.45)] {
            let quad = place.quad();
            let up = raised(&quad, place.centre, &eye, &camera);
            for (x, y) in [(-0.5, -0.5), (0.5, 0.5), (0.5, -0.5)] {
                let corner = |q: &Quad| q.centre + q.across * x + q.down * y;
                let (a, b) = (corner(&quad), corner(&up));
                let off = on_screen(&eye, a) - on_screen(&camera, b);
                assert!(off.length() < 0.05, "{off}");
                assert!(b.distance(camera.at) < BODY);
            }
        }
    }
}
