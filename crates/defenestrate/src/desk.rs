//! The computer on the desk at home: one more place for a window.
//!
//! You see it as on an old screen, until the window has the keyboard. Then all
//! that is gone, and it is as flat and sharp as any other.

use crate::{
    app::{Aimed, App, Id},
    render::{Contents, Leaf, Mark, Screen, home::no_window, leaf_edge, surface::Flat},
    sound::Noise,
    windows::{AppWindow, Spot},
};
use defenestrate_world::{
    aim::{Hit, aim},
    home::{Computer, Home},
    room::Place,
};
use glam::Vec2;

/// Seconds for the screen to become sharp, or old again: as long as you take to
/// sit down.
const FADE: f32 = 0.35;

#[derive(Default)]
pub struct Desk {
    /// How far the screen has become sharp, from 0 to 1.
    sharp: f32,
}

impl App {
    pub fn computer(&self) -> Option<Computer> {
        self.room.home.as_ref().map(Home::computer)
    }

    /// The window on the computer, or the card that waits there for one.
    pub fn on_desk(&self) -> Option<Id> {
        let window = self.windows.iter().find(|w| w.spot == Spot::Desk);
        window.map(|w| w.id).or_else(|| self.card_on_desk())
    }

    pub fn is_on_desk(&self, window: &AppWindow) -> bool {
        self.root(window).spot == Spot::Desk
    }

    /// Whether you type in the window there, or in one of its dialogs.
    fn at_desk(&self) -> bool {
        self.focused().is_some_and(|w| self.is_on_desk(w))
    }

    /// What the crosshair is on if it is on the computer, and how far away.
    pub fn aimed_computer(&self) -> Option<(f32, Aimed)> {
        let computer = self.computer()?;
        let distance = computer.hit(self.camera.at, self.camera.forward())?;
        let id = self.on_desk().filter(|_| !self.hands_full());
        let aimed = match id {
            Some(id) => {
                let face = self.window(id).map(|w| self.face(w));
                let middle = Hit {
                    index: 0,
                    uv: Vec2::splat(0.5),
                    distance,
                };
                Aimed::Window(id, aim(&self.camera, face).unwrap_or(middle))
            }
            None => Aimed::Computer,
        };
        Some((distance, aimed))
    }

    /// Put what you hold on the computer. What was there comes to your hands.
    pub fn put_on_computer(&mut self, id: Id) {
        let Some(computer) = self.computer() else {
            return;
        };
        let before = self.on_desk();
        if !self.put_down_card(id, Spot::Desk) {
            let window = self.window_mut(id).filter(|w| w.spot == Spot::Carried);
            let Some(window) = window else {
                return;
            };
            window.spot = Spot::Desk;
            // Its app may never have shown a thing.
            window.seen = true;
            self.lose_window(id);
        }
        self.hear(Noise::Button, computer.glass.centre);
        if let Some(before) = before {
            self.pick_up(before);
        }
        self.stale = true;
    }

    /// What a click on the computer would do, or E with a window in your hands.
    pub fn desk_hint(&self, aimed: &Option<Aimed>) -> Option<String> {
        match aimed {
            Some(Aimed::Computer) if self.ready_to_hang() => {
                let what = match self.on_desk().and_then(|id| self.name_of(id)) {
                    Some(name) => format!("swap it with {name}"),
                    None => "put it on the computer".into(),
                };
                Some(format!("E to {what}, Q to throw it out"))
            }
            Some(Aimed::Window(id, _)) if self.window(*id).is_some_and(|w| self.is_on_desk(w)) => {
                Some("Click to sit down".into())
            }
            _ => None,
        }
    }

    /// Move it on by `dt` seconds.
    pub fn work_desk(&mut self, dt: f32) {
        let by = if self.at_desk() { dt } else { -dt } / FADE;
        self.desk.sharp = (self.desk.sharp + by).clamp(0.0, 1.0);
    }

    /// Whether the screen is changing.
    pub fn desk_fades(&self) -> bool {
        self.desk.sharp != if self.at_desk() { 1.0 } else { 0.0 }
    }

    pub fn desk_contents(&self, contents: &mut Contents, aimed: &Option<Aimed>) {
        let Some(computer) = self.computer() else {
            return;
        };
        let glass = Place {
            size: computer.glass.size,
            ..computer.spot
        };
        let on = self.on_desk();
        // A card is drawn like any other.
        let window = on.filter(|id| !self.has_card(*id));
        let window = window.and_then(|id| self.window(id));
        let sharp = self.desk.sharp;
        contents.screen = Some(Screen {
            glass,
            window: window.map_or(Vec2::ZERO, |w| self.face(w).size),
            texture: window.and_then(|w| w.picture.as_ref()).and_then(Flat::id),
            old: 1.0 - sharp * sharp * (3.0 - 2.0 * sharp),
        });
        if on.is_none() {
            no_window(&mut contents.props, &glass.raised(0.002));
        }
        let pointed = match aimed {
            Some(Aimed::Computer) => !self.hands_full() || self.ready_to_hang(),
            Some(Aimed::Window(id, _)) => on == Some(*id),
            _ => false,
        };
        if pointed {
            contents.rims.push((glass, Mark::Aimed));
        }
        for member in self.hung().filter(|w| self.is_on_desk(w)) {
            let mark = self.mark(member.id, aimed);
            let mut face = self.face(member);
            if Some(member.id) != on {
                let quad = face.quad();
                contents.leaves.push(Leaf {
                    quad,
                    texture: member.picture.as_ref().and_then(Flat::id),
                    framed: true,
                });
                face.size += 2.0 * leaf_edge(&quad);
            } else if mark == Mark::Aimed {
                // The glass has that already.
                continue;
            }
            contents.rims.push((face, mark));
        }
    }
}
