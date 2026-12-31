//! The tablet: one terminal that goes where you go.
//!
//! Its window hangs nowhere. While you type on it, it is thought of as standing
//! at the origin with an eye of its own in front, so that the mouse, menus and
//! dialogs work as they do on a wall. Only drawing it moves it to where you are.

use crate::{
    app::{App, Id, Subject},
    files::{parent_of, start_of},
    render::{Contents, HANG, Leaf, hands as draw, surface::Flat},
    windows::{AppWindow, Spot},
};
use defenestrate_world::{
    camera::Camera,
    hands::{Item, SCREEN as SIZE, between, raised},
    room::{PIXELS_PER_METRE, Place, Quad},
};
use glam::{Vec2, Vec3};
use std::time::{Duration, Instant};

pub const SCREEN: Place = Place {
    centre: Vec3::ZERO,
    angle: 0.0,
    size: SIZE,
};

/// Seconds to raise it in front of you, or to lower it.
const RAISE: f32 = 0.35;
/// How long a terminal has to open a window once its command has ended, or
/// if that hands the work to a program that was there already.
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Tablet {
    /// How far it is raised, from 0 to 1.
    up: f32,
    coming: Option<Coming>,
    /// A window we took for the terminal without being sure, and what we were
    /// waiting for.
    guess: Option<(Id, Coming)>,
}

/// The terminal on its way.
struct Coming {
    pid: u32,
    since: Instant,
    /// When its process started, by the kernel's clock.
    started: Option<u64>,
}

impl App {
    /// The window on it.
    pub fn on_tablet(&self) -> Option<&AppWindow> {
        self.windows.iter().find(|w| w.spot == Spot::Tablet)
    }

    /// Whether you hold it up and type on it.
    pub fn raised(&self) -> bool {
        self.focus.on() == Some(&Subject::Raised) || self.typing_on().is_some()
    }

    /// Its window, if that or one of its dialogs has the keyboard.
    fn typing_on(&self) -> Option<&AppWindow> {
        let root = self.root(self.focused()?);
        (root.spot == Spot::Tablet).then_some(root)
    }

    /// Where the focused window is seen from.
    pub fn eye(&self) -> Camera {
        self.typing_on()
            .map_or(self.camera, |window| self.facing(window))
    }

    pub fn raise_tablet(&mut self) {
        let on_it = |w: &&AppWindow| {
            let root = self.root(w);
            w.picture.is_some() && root.spot == Spot::Tablet && root.picture.is_some()
        };
        // A dialog comes after its window.
        let last = self.windows.iter().rfind(on_it).map(|w| w.id);
        if let Some(id) = last {
            self.select(id, Vec2::splat(0.5), true);
        } else {
            self.focus.stand(Subject::Raised);
            if self.on_tablet().is_none() && !self.is_coming() {
                let Some(pid) = self.open_terminal() else {
                    // That has said why.
                    self.release();
                    return;
                };
                self.tablet.coming = Some(Coming {
                    pid,
                    since: Instant::now(),
                    started: start_of(pid),
                });
            }
        }
        let key = self.held.release_key().name();
        self.notice(format!("{key} puts it down"));
    }

    fn is_coming(&self) -> bool {
        self.tablet.coming.as_ref().is_some_and(|coming| {
            let runs = self.children.iter().any(|(c, _)| c.id() == coming.pid);
            runs || coming.since.elapsed() < PATIENCE
        })
    }

    /// Whether a new window of this process is the terminal we wait for.
    pub fn is_for_tablet(&mut self, pid: Option<u32>) -> bool {
        let Some(coming) = &self.tablet.coming else {
            return false;
        };
        let mut at = pid;
        for _ in 0..32 {
            if at == Some(coming.pid) {
                self.tablet.coming = None;
                return true;
            }
            at = at.and_then(parent_of).filter(|parent| *parent > 1);
        }
        // Some terminals are one program with all the windows, which our
        // command only asks for another. That was there before the command.
        let older = pid.and_then(start_of).zip(coming.started);
        let shared = older.is_none_or(|(theirs, ours)| theirs < ours);
        let ours = shared && coming.since.elapsed() < PATIENCE;
        if let Some(coming) = self.tablet.coming.take_if(|_| ours) {
            self.tablet.guess = Some((self.next_id, coming));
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
        let by = if self.raised() { dt } else { -dt } / RAISE;
        self.tablet.up = (self.tablet.up + by).clamp(0.0, 1.0);
        let waiting = self.focus.on() == Some(&Subject::Raised);
        if waiting && self.on_tablet().is_none() && !self.is_coming() {
            self.tablet.coming = None;
            self.release();
            self.notice("The terminal did not open");
        }
    }

    pub fn raising(&self) -> bool {
        self.focus.on() == Some(&Subject::Raised)
            || self.raised() != (self.tablet.up > 0.0)
            || (self.tablet.up > 0.0 && self.tablet.up < 1.0)
    }

    /// Whether a window comes along unseen, and may rest.
    pub fn put_away(&self, window: &AppWindow) -> bool {
        let item = match self.root(window).spot {
            Spot::Carried => Item::Window,
            Spot::Tablet => Item::Tablet,
            Spot::Wall(_) | Spot::Over(_) => return false,
        };
        self.hands.shown() != item && self.bag.is_none()
    }

    /// Its screen, in the pixels of the app on it.
    pub fn screen_size(&self) -> Vec2 {
        let shown = self.on_tablet().filter(|w| w.picture.is_some());
        shown.map_or(SIZE * PIXELS_PER_METRE, AppWindow::pixels)
    }

    pub fn tablet_contents(&self, contents: &mut Contents) {
        let up = self.tablet.up;
        if self.hands.shown() != Item::Tablet || (self.arms.away() && up == 0.0) {
            return;
        }
        let window = self.on_tablet();
        let pixels = self.screen_size();
        let face = Place {
            size: pixels / PIXELS_PER_METRE,
            ..SCREEN
        }
        .raised(HANG);
        let eye = self.facing_place(face);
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
}
