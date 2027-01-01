//! What you hold up to type in: a window you carry, or the tablet, which is one
//! terminal that goes where you go.
//!
//! Such a window hangs nowhere. While you type in it, it is thought of as standing
//! at the origin with an eye of its own in front, so that the mouse, menus and
//! dialogs work as they do on a wall. Only drawing it moves it to where you are.

use crate::{
    app::{App, Id, Subject},
    luggage::Program,
    render::{Contents, HANG, Leaf, hands as draw, leaf_edge, surface::Flat},
    sound::Noise,
    ticks,
    windows::{AppWindow, Spot},
};
use defenestrate_world::{
    camera::Camera,
    hands::{Item, SCREEN as SIZE, between, held, raised},
    room::{Place, Quad},
};
use glam::{Vec2, Vec3};
use std::time::Duration;

pub const SCREEN: Place = Place {
    centre: Vec3::ZERO,
    angle: 0.0,
    size: SIZE,
};

/// Seconds to raise it in front of you, or to lower it.
const RAISE: f32 = 0.35;
/// How long a terminal has to open a window once its command has ended.
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Tablet {
    /// How far that or the window in your hands is raised, from 0 to 1.
    up: f32,
    /// Whether you heard it go up, and not down yet.
    heard: bool,
    coming: Option<Program>,
    /// A window we took for the terminal without being sure, and what we were
    /// waiting for.
    guess: Option<(Id, Program)>,
}

impl App {
    /// The window on it.
    pub fn on_tablet(&self) -> Option<&AppWindow> {
        self.windows.iter().find(|w| w.spot == Spot::Tablet)
    }

    /// Whether you hold it up, or a window, and type there.
    pub fn raised(&self) -> bool {
        self.focus.on() == Some(&Subject::Raised) || self.typing_on().is_some()
    }

    /// The window you hold up, if that or one of its dialogs has the keyboard.
    fn typing_on(&self) -> Option<&AppWindow> {
        let root = self.root(self.focused()?);
        matches!(root.spot, Spot::Tablet | Spot::Carried).then_some(root)
    }

    /// Where the focused window is seen from.
    pub fn eye(&self) -> Camera {
        self.typing_on()
            .map_or(self.camera, |window| self.facing(window))
    }

    /// The dialog of this window that opened last, or itself, if it has anything to show.
    fn foremost(&self, id: Id) -> Option<Id> {
        self.window(id)?.picture.as_ref()?;
        let of = |w: &&AppWindow| w.picture.is_some() && self.root(w).id == id;
        // One that was not a dialog to begin with may be older than its window.
        let family: Vec<Id> = self.windows.iter().filter(of).map(|w| w.id).collect();
        let dialog = family.iter().rfind(|member| **member != id);
        Some(dialog.copied().unwrap_or(id))
    }

    /// Hold up the window in your hands, to use it where you stand.
    pub fn raise_window(&mut self, id: Id) {
        let closes = self.window(id).is_some_and(|w| w.thrown.is_some());
        let Some(front) = self.foremost(id).filter(|_| !closes && !self.has_card(id)) else {
            self.notice("Nothing to type in yet");
            return;
        };
        self.select(front, Vec2::splat(0.5), true);
        self.say_lower();
    }

    fn say_lower(&mut self) {
        let key = self.held.release_key().name();
        self.notice(format!("{key} puts it down"));
    }

    pub fn raise_tablet(&mut self) {
        if let Some(id) = self.on_tablet().and_then(|w| self.foremost(w.id)) {
            self.select(id, Vec2::splat(0.5), true);
        } else {
            self.focus.stand(Subject::Raised);
            if self.on_tablet().is_none() && !self.is_coming() {
                let Some(pid) = self.open_terminal() else {
                    // That has said why.
                    self.release();
                    return;
                };
                self.tablet.coming = Some(Program::new(pid));
            }
        }
        self.say_lower();
    }

    fn is_coming(&self) -> bool {
        self.tablet.coming.as_ref().is_some_and(|coming| {
            let runs = self.children.iter().any(|(c, _)| c.id() == coming.pid);
            runs || ticks::since(coming.since) < PATIENCE
        })
    }

    /// Whether a new window of this process is the terminal we wait for.
    pub fn is_for_tablet(&mut self, pid: Option<u32>, id: Id) -> bool {
        let Some(coming) = &self.tablet.coming else {
            return false;
        };
        if coming.owns(pid) {
            self.tablet.coming = None;
            return true;
        }
        let ours = coming.may_have_asked(pid);
        if let Some(coming) = self.tablet.coming.take_if(|_| ours) {
            self.tablet.guess = Some((id, coming));
        }
        ours
    }

    pub fn is_guess(&self, id: Id) -> bool {
        self.tablet
            .guess
            .as_ref()
            .is_some_and(|(guess, _)| *guess == id)
    }

    /// This window belongs to a card. If we took it for the terminal, that is
    /// still to come.
    pub fn not_for_tablet(&mut self, id: Id) {
        if let Some((_, coming)) = self.tablet.guess.take_if(|(guess, _)| *guess == id) {
            self.tablet.coming = Some(coming);
        }
    }

    /// Move it on by `dt` seconds.
    pub fn work_tablet(&mut self, dt: f32) {
        // You can only type in a window you carry while you hold that.
        let lost = |w: &AppWindow| w.spot == Spot::Carried && self.in_hand() != Some(w.id);
        if self.typing_on().is_some_and(lost) {
            self.release();
        }
        let raised = self.raised();
        if std::mem::replace(&mut self.tablet.heard, raised) != raised {
            self.sounds.play(match self.hands.held() {
                Item::Window(_) => Noise::PickUp,
                _ => Noise::Button,
            });
        }
        let by = if raised { dt } else { -dt } / RAISE;
        self.tablet.up = (self.tablet.up + by).clamp(0.0, 1.0);
        let waiting = self.focus.on() == Some(&Subject::Raised);
        if waiting && self.on_tablet().is_none() && !self.is_coming() {
            self.tablet.coming = None;
            self.release();
            self.notice("The terminal did not open");
        }
    }

    /// Your hands hold something else now, which is not raised yet.
    pub fn swapped(&mut self) {
        if !self.raised() {
            self.tablet.up = 0.0;
        }
    }

    pub fn raising(&self) -> bool {
        self.focus.on() == Some(&Subject::Raised)
            || self.raised() != (self.tablet.up > 0.0)
            || (self.tablet.up > 0.0 && self.tablet.up < 1.0)
    }

    /// Whether a window comes along unseen, and may rest.
    pub fn put_away(&self, window: &AppWindow) -> bool {
        let root = self.root(window);
        let item = match root.spot {
            Spot::Carried => Item::Window(root.id),
            Spot::Tablet => Item::Tablet,
            Spot::Wall(_) | Spot::Display(_) | Spot::Over(_) => return false,
        };
        self.hands.shown() != item && self.bag.is_none()
    }

    /// Its screen, in the pixels of the app on it.
    pub fn screen_size(&self) -> Vec2 {
        let shown = self.on_tablet().filter(|w| w.picture.is_some());
        shown.map_or(self.monitor.window(), AppWindow::pixels)
    }

    pub fn tablet_contents(&self, contents: &mut Contents) {
        let up = self.tablet.up;
        if self.hands.shown() != Item::Tablet || (self.arms.away() && up == 0.0) {
            return;
        }
        let window = self.on_tablet();
        let pixels = self.screen_size();
        let face = Place {
            size: self.hung_size(SIZE, pixels),
            ..SCREEN
        }
        .raised(HANG);
        let eye = self.facing_place(face, pixels, self.scale);
        let here = |quad: Quad| raised(&quad, face.centre, &eye, &self.camera);
        let hand = self.arms.hold(&self.camera, pixels);
        let quad = between(&hand, &here(face.quad()), up);

        let texture = window.and_then(|w| w.picture.as_ref()).and_then(Flat::id);
        let m = &mut contents.props;
        draw::tablet(m, &quad, pixels, texture.is_none());
        if self.typing_on().is_some() {
            draw::typing(m, &quad, pixels);
        }
        contents.leaves.push(Leaf {
            quad,
            texture,
            framed: false,
        });
        let Some(window) = window.filter(|_| up >= 1.0) else {
            return;
        };
        let family = self.here().filter(|w| self.root(w).id == window.id);
        for member in family {
            if member.id != window.id && member.picture.is_some() {
                contents.leaves.push(Leaf {
                    quad: here(self.face(member).quad()),
                    texture: member.picture.as_ref().and_then(Flat::id),
                    framed: true,
                });
            }
            let menus = self.menu_leaves(member, eye.at).map(|leaf| Leaf {
                quad: here(leaf.quad),
                ..leaf
            });
            contents.leaves.extend(menus);
        }
    }

    /// The window in your hands, raised or not, with its dialogs in front of it.
    pub fn held_contents(&self, contents: &mut Contents) {
        let Item::Window(id) = self.hands.shown() else {
            return;
        };
        let window = self.window(id).filter(|w| w.spot == Spot::Carried);
        let Some(window) = window.filter(|_| !self.has_card(id)) else {
            return;
        };
        let pixels = window.pixels();
        let (face, eye) = (self.face(window), self.facing(window));
        let hand = self.arms.hold(&self.camera, pixels);
        let here = |quad: Quad| {
            let up = raised(&quad, face.centre, &eye, &self.camera);
            between(&held(&quad, &face.quad(), &hand), &up, self.tablet.up)
        };
        let typing = self.focused().map(|w| w.id);
        let family = self.here().filter(|w| self.root(w).id == id);
        for member in family.filter(|w| w.id == id || w.picture.is_some()) {
            let quad = here(self.face(member).quad());
            if typing == Some(member.id) {
                draw::typing_in(&mut contents.props, &quad, leaf_edge(&quad));
            }
            contents.leaves.push(Leaf {
                quad,
                texture: member.picture.as_ref().and_then(Flat::id),
                framed: true,
            });
            let menus = self.menu_leaves(member, eye.at).map(|leaf| Leaf {
                quad: here(leaf.quad),
                ..leaf
            });
            contents.leaves.extend(menus);
        }
    }
}
