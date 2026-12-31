//! Who gets the input: you, walking, or the focused window.

use crate::{
    app::{App, Id},
    backend::Event,
};
use glam::{Vec2, vec2};
use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, KeyState, Keycode},
    desktop::WindowSurfaceType,
    input::{
        keyboard::FilterResult,
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    utils::SERIAL_COUNTER,
};
use std::collections::HashSet;

/// Radians turned per pixel of mouse movement.
const TURN: f64 = 0.0022;

const LEFT_BUTTON: u32 = 0x110;
const KEY_T: u32 = 20;

/// The key that, tapped alone, gives the keyboard back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum ReleaseKey {
    RightCtrl,
    Super,
}

impl ReleaseKey {
    pub fn name(self) -> &'static str {
        match self {
            ReleaseKey::RightCtrl => "Right Ctrl",
            ReleaseKey::Super => "Super",
        }
    }

    fn matches(self, code: u32) -> bool {
        match self {
            ReleaseKey::RightCtrl => code == 97,
            ReleaseKey::Super => code == 125 || code == 126,
        }
    }
}

/// What is held down, as far as walking is concerned.
#[derive(Debug)]
pub struct Held {
    keys: HashSet<u32>,
    release_key: ReleaseKey,
    /// The release key went down, and nothing else has been touched since.
    tapping: bool,
}

impl Held {
    pub fn new(release_key: ReleaseKey) -> Held {
        Held {
            keys: HashSet::new(),
            release_key,
            tapping: false,
        }
    }

    /// Note a key. True if it completes a tap of the release key.
    fn key(&mut self, code: u32, pressed: bool) -> bool {
        let tapped = !pressed && self.tapping && self.release_key.matches(code);
        self.tapping = pressed && self.release_key.matches(code);
        if pressed {
            self.keys.insert(code);
        } else {
            self.keys.remove(&code);
        }
        tapped
    }

    /// Ahead and right, each -1, 0 or 1. By position, so WASD works on any
    /// layout.
    pub fn direction(&self) -> (f32, f32) {
        let held = |codes: [u32; 2]| codes.iter().any(|c| self.keys.contains(c)) as i32;
        let (w, a, s, d) = (
            held([17, 103]),
            held([30, 105]),
            held([31, 108]),
            held([32, 106]),
        );
        ((w - s) as f32, (d - a) as f32)
    }

    pub fn walking(&self) -> bool {
        self.direction() != (0.0, 0.0)
    }
}

impl App {
    fn millis(&self) -> u32 {
        self.time().as_millis() as u32
    }

    pub fn input(&mut self, event: Event) {
        self.stale = true;
        match event {
            Event::Key { code, pressed } => self.key(code, pressed),
            Event::Motion { x, y } => self.motion(x, y),
            Event::Button { code, pressed } => self.button(code, pressed),
            Event::Scroll { x, y } => self.scroll(x, y),
            Event::Lost => {
                for key in self.keyboard.pressed_keys() {
                    // Keycodes are the kernel's plus 8, by X11 tradition.
                    self.key(key.raw() - 8, false);
                }
                self.held.keys.clear();
                self.held.tapping = false;
            }
        }
    }

    fn key(&mut self, code: u32, pressed: bool) {
        let tapped = self.held.key(code, pressed);
        let state = if pressed {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        let forward = self.focus.window().is_some();
        let (keyboard, time) = (self.keyboard.clone(), self.millis());
        let serial = SERIAL_COUNTER.next_serial();
        // Everything passes through here, so that the modifiers are right
        // whoever the key is for.
        keyboard.input::<(), _>(
            self,
            Keycode::new(code + 8),
            state,
            serial,
            time,
            |_, _, _| {
                if forward {
                    FilterResult::Forward
                } else {
                    FilterResult::Intercept(())
                }
            },
        );
        if tapped {
            if forward {
                self.release();
            } else {
                self.free_mouse = true;
            }
        } else if pressed && !forward && code == KEY_T {
            self.open_terminal();
        }
    }

    fn motion(&mut self, x: f64, y: f64) {
        if let Some(window) = self.focused() {
            let size = window.window.geometry().size;
            let pixels = vec2(size.w.max(1) as f32, size.h.max(1) as f32) * self.scale as f32;
            let moved = self.cursor + vec2(x as f32, y as f32) / pixels;
            self.cursor = moved.clamp(Vec2::ZERO, Vec2::splat(0.9999));
            self.point();
        } else if self.focus.walking() {
            self.camera.look((x * TURN) as f32, (-y * TURN) as f32);
        }
    }

    /// Tell the focused window where the mouse is.
    fn point(&mut self) {
        let Some(window) = self.focused() else {
            return;
        };
        let geometry = window.window.geometry().to_f64();
        let location = (
            geometry.loc.x + self.cursor.x as f64 * geometry.size.w,
            geometry.loc.y + self.cursor.y as f64 * geometry.size.h,
        )
            .into();
        let under = window
            .window
            .surface_under(location, WindowSurfaceType::ALL)
            .map(|(surface, at)| (surface, at.to_f64()));
        let event = MotionEvent {
            location,
            serial: SERIAL_COUNTER.next_serial(),
            time: self.millis(),
        };
        let pointer = self.pointer.clone();
        pointer.motion(self, under, &event);
        pointer.frame(self);
    }

    fn button(&mut self, code: u32, pressed: bool) {
        self.held.tapping = false;
        if self.focus.window().is_some() {
            let event = ButtonEvent {
                serial: SERIAL_COUNTER.next_serial(),
                time: self.millis(),
                button: code,
                state: if pressed {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                },
            };
            let pointer = self.pointer.clone();
            pointer.button(self, &event);
            pointer.frame(self);
        } else if self.focus.walking()
            && pressed
            && code == LEFT_BUTTON
            && let Some((id, hit)) = self.aimed()
        {
            self.select(id, hit.uv, self.keyboard.modifier_state().shift);
        }
    }

    fn scroll(&mut self, x: f64, y: f64) {
        if self.focus.window().is_none() {
            return;
        }
        let mut frame = AxisFrame::new(self.millis()).source(AxisSource::Wheel);
        for (axis, by) in [(Axis::Horizontal, x), (Axis::Vertical, y)] {
            if by != 0.0 {
                frame = frame
                    .value(axis, by * 15.0)
                    .v120(axis, (by * 120.0).round() as i32);
            }
        }
        let pointer = self.pointer.clone();
        pointer.axis(self, frame);
        pointer.frame(self);
    }

    /// Give a window the keyboard, from where you stand or snapped to it.
    fn select(&mut self, id: Id, uv: Vec2, standing: bool) {
        let Some(window) = self.window(id) else {
            return;
        };
        let surface = window.window.toplevel().map(|t| t.wl_surface().clone());
        window.window.set_activated(true);
        if let Some(toplevel) = window.window.toplevel() {
            toplevel.send_pending_configure();
        }
        let view = self.facing(window);
        if standing {
            self.focus.stand(id);
        } else {
            self.focus.snap(id, &self.camera, view);
        }
        self.cursor = uv.min(Vec2::splat(0.9999));
        let keyboard = self.keyboard.clone();
        keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
        self.point();
    }

    /// Take the keyboard back from the focused window, if there is one.
    pub fn release(&mut self) {
        if let Some(window) = self.focused() {
            window.window.set_activated(false);
            if let Some(toplevel) = window.window.toplevel()
                && toplevel.alive()
            {
                toplevel.send_pending_configure();
            }
        }
        self.focus.release(&self.camera);
        let keyboard = self.keyboard.clone();
        keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
        let event = MotionEvent {
            location: (0.0, 0.0).into(),
            serial: SERIAL_COUNTER.next_serial(),
            time: self.millis(),
        };
        let pointer = self.pointer.clone();
        pointer.motion(self, None, &event);
        pointer.frame(self);
        self.stale = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_lone_tap_releases() {
        let mut held = Held::new(ReleaseKey::RightCtrl);
        assert!(!held.key(97, true));
        assert!(held.key(97, false));

        // Right Ctrl+C is for the app.
        held.key(97, true);
        held.key(46, true);
        held.key(46, false);
        assert!(!held.key(97, false));
    }

    #[test]
    fn opposite_keys_cancel() {
        let mut held = Held::new(ReleaseKey::Super);
        held.key(17, true);
        held.key(106, true);
        assert_eq!(held.direction(), (1.0, 1.0));
        held.key(31, true);
        held.key(106, false);
        assert!(!held.walking());
    }
}
