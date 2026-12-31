//! The monitors on the desk at home, one for each display but the main one.
//! What those show is in `displays.rs`.

use crate::{
    app::{Aimed, App, Id},
    displays::DisplayId,
    render::{Contents, Lawn, Leaf, Mark, home::monitors, leaf_edge, surface::Flat},
    sound::Noise,
    windows::Spot,
};
use defenestrate_world::{
    aim::{Hit, aim},
    home::BEZEL,
    room::Place,
};
use glam::Vec2;

/// How far a window is in front of the lawn, and outlines in front of the frame.
pub const ON_GLASS: f32 = 0.003;
const ON_FRAME: f32 = 0.013;

impl App {
    /// What the crosshair is on if it is on a monitor, and how far away.
    pub fn aimed_monitor(&self) -> Option<(f32, Aimed)> {
        self.room.home.as_ref()?;
        let screens: Vec<_> = self.displays.screens().collect();
        // The frame counts too.
        let cased = screens.iter().map(|(_, screen)| Place {
            size: screen.place.size + 2.0 * BEZEL,
            ..screen.place
        });
        let hit = aim(&self.camera, cased)?;
        let (display, _) = screens[hit.index];
        let on = self.on_display(display).filter(|_| !self.hands_full());
        let aimed = match on {
            Some(id) => {
                let face = self.window(id).map(|w| self.face(w));
                let middle = Hit {
                    index: 0,
                    uv: Vec2::splat(0.5),
                    distance: hit.distance,
                };
                Aimed::Window(id, aim(&self.camera, face).unwrap_or(middle))
            }
            None => Aimed::Display(display),
        };
        Some((hit.distance, aimed))
    }

    /// Put what you hold on a monitor. What was there comes to your hands.
    pub fn put_on_display(&mut self, id: Id, display: DisplayId) {
        let Some(place) = self.displays.place(display) else {
            return;
        };
        let before = self.on_display(display);
        if !self.put_down_card(id, Spot::Display(display)) {
            let window = self.window_mut(id).filter(|w| w.spot == Spot::Carried);
            let Some(window) = window else {
                return;
            };
            window.spot = Spot::Display(display);
            // Its app may never have shown a thing.
            window.seen = true;
            self.lose_window(id);
        }
        self.hear(Noise::Button, place.centre);
        if let Some(before) = before {
            self.pick_up(before);
        }
        self.stale = true;
    }

    /// What a click on a monitor would do, or E with a window in your hands.
    pub fn desk_hint(&self, aimed: &Option<Aimed>) -> Option<String> {
        match aimed {
            Some(Aimed::Display(id)) if self.ready_to_hang() => {
                let number = self.displays.number(*id);
                let what = match self.on_display(*id).and_then(|id| self.name_of(id)) {
                    Some(name) => format!("swap it with {name} on display {number}"),
                    None => format!("put it on display {number}"),
                };
                Some(format!("E to {what}, Q to throw it out"))
            }
            Some(Aimed::Window(id, _)) => {
                self.display_of(self.window(*id)?)?;
                Some("Click to sit down".into())
            }
            _ => None,
        }
    }

    pub fn desk_contents(&self, contents: &mut Contents, aimed: &Option<Aimed>) {
        if self.room.home.is_none() {
            return;
        }
        let screens: Vec<_> = self.displays.screens().collect();
        monitors(
            &mut contents.props,
            screens.iter().map(|(_, screen)| *screen),
        );
        for (display, screen) in screens {
            if let Some((size, outlook)) = self.displays.lawn(display) {
                contents.lawns.push(Lawn {
                    display,
                    size,
                    outlook,
                    quad: screen.place.quad(),
                });
            }
            let on = self.on_display(display);
            let pointed = match aimed {
                Some(Aimed::Display(id)) => {
                    *id == display && (!self.hands_full() || self.ready_to_hang())
                }
                Some(Aimed::Window(id, _)) => on == Some(*id),
                _ => false,
            };
            if pointed {
                contents
                    .rims
                    .push((screen.place.raised(ON_FRAME), Mark::Aimed));
            }
        }
        for member in self.hung() {
            // A card is drawn like any other.
            let Some(display) = self
                .display_of(member)
                .filter(|_| !self.has_card(member.id))
            else {
                continue;
            };
            let texture = member.picture.as_ref().and_then(Flat::id);
            let mut face = self.face(member);
            let mark = self.mark(member.id, aimed);
            if Some(member.id) == self.on_display(display) {
                contents.screens.push((face.quad(), texture));
                // The frame has an outline already if you only point at it.
                if mark == Mark::Focused {
                    contents.rims.push((face.raised(ON_FRAME), mark));
                }
                continue;
            }
            let quad = face.quad();
            contents.leaves.push(Leaf {
                quad,
                texture,
                framed: true,
            });
            face.size += 2.0 * leaf_edge(&quad);
            contents.rims.push((face, mark));
        }
    }
}
