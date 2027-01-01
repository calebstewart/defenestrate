//! Keyboards, mice and touchpads, straight from libinput. The keys that must work
//! whatever else does not are taken out here, before anything else sees them.

use super::round::Happening;
use crate::backend::Event;
use smithay::{
    backend::{
        input::{
            Axis, AxisSource, ButtonState, InputEvent, KeyState, KeyboardKeyEvent,
            PointerAxisEvent, PointerButtonEvent, PointerMotionEvent, Switch, SwitchState,
            SwitchToggleEvent,
        },
        libinput::LibinputInputBackend,
    },
    reexports::input::{Device, DeviceCapability},
};
use std::collections::HashSet;

const CTRL: [u32; 2] = [29, 97];
const ALT: [u32; 2] = [56, 100];
const KEY_BACKSPACE: u32 = 14;
const KEY_F1: u32 = 59;
const KEY_F10: u32 = 68;
const KEY_F11: u32 = 87;
const KEY_F12: u32 = 88;

/// Pixels a finger moves for as much as one notch of a wheel, as nested.
const NOTCH: f64 = 15.0;

/// What a key or anything else that was touched asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Event(Event),
    /// Leave at once, whatever state things are in.
    Quit,
    /// Show another virtual terminal.
    Switch(i32),
}

/// Which keys are down.
#[derive(Debug, Default)]
pub struct Keys {
    down: HashSet<u32>,
    /// Those that the world has seen go down.
    passed: HashSet<u32>,
}

impl Keys {
    /// While you are `locked` out nothing quits, or whoever finds the computer has
    /// the shell you came from.
    pub fn key(&mut self, code: u32, pressed: bool, locked: bool) -> Option<Act> {
        if !pressed {
            self.down.remove(&code);
            let passed = self.passed.remove(&code);
            return passed.then_some(Act::Event(Event::Key { code, pressed }));
        }
        self.down.insert(code);
        let held = |codes: [u32; 2]| codes.iter().any(|code| self.down.contains(code));
        if held(CTRL) && held(ALT) {
            match code {
                KEY_BACKSPACE => return (!locked).then_some(Act::Quit),
                KEY_F1..=KEY_F10 => return Some(Act::Switch((code - KEY_F1) as i32 + 1)),
                KEY_F11 => return Some(Act::Switch(11)),
                KEY_F12 => return Some(Act::Switch(12)),
                _ => {}
            }
        }
        self.passed.insert(code);
        Some(Act::Event(Event::Key { code, pressed }))
    }

    /// Input stops coming: nobody will tell when they come up.
    pub fn let_go(&mut self) {
        self.down.clear();
        self.passed.clear();
    }
}

/// What an input device says, in our own words.
pub fn translate(event: &InputEvent<LibinputInputBackend>) -> Option<Happening> {
    Some(Happening::Touched(match event {
        InputEvent::Keyboard { event } => {
            return Some(Happening::Key {
                // By X11 tradition, the kernel's plus 8.
                code: event.key_code().raw() - 8,
                pressed: event.state() == KeyState::Pressed,
            });
        }
        InputEvent::SwitchToggle { event } => {
            let lid = SwitchToggleEvent::switch(event) == Some(Switch::Lid);
            return lid.then(|| Happening::Lid {
                shut: SwitchToggleEvent::state(event) == SwitchState::On,
            });
        }
        InputEvent::PointerMotion { event } => Event::Motion {
            x: event.delta_x(),
            y: event.delta_y(),
        },
        InputEvent::PointerButton { event } => Event::Button {
            code: event.button_code(),
            pressed: event.state() == ButtonState::Pressed,
        },
        InputEvent::PointerAxis { event } => {
            let notches = |axis| match event.source() {
                AxisSource::Wheel => event.amount_v120(axis).map(|amount| amount / 120.0),
                _ => event.amount(axis).map(|amount| amount / NOTCH),
            };
            let (x, y) = (notches(Axis::Horizontal), notches(Axis::Vertical));
            let (x, y) = (x.unwrap_or(0.0), y.unwrap_or(0.0));
            if (x, y) == (0.0, 0.0) {
                // Only says that the fingers are gone.
                return None;
            }
            Event::Scroll { x, y }
        }
        _ => return None,
    }))
}

/// Set a new device up. True if it is a touchpad that would rest while you type.
pub fn welcome(device: &mut Device) -> bool {
    let has = |capability| device.has_capability(capability);
    tracing::info!(
        keyboard = has(DeviceCapability::Keyboard),
        pointer = has(DeviceCapability::Pointer),
        taps = device.config_tap_finger_count(),
        rests = device.config_dwt_is_available(),
        "input device {:?}",
        device.name(),
    );
    if device.config_tap_finger_count() > 0
        && let Err(error) = device.config_tap_set_enabled(true)
    {
        tracing::warn!("no tapping on {:?}: {error:?}", device.name());
    }
    device.config_dwt_is_available()
}

/// Whether a touchpad rests while you type. It must not while you walk, or you
/// could not look around with W held down.
pub fn rest_while_typing(device: &mut Device, on: bool) {
    if let Err(error) = device.config_dwt_set_enabled(on) {
        tracing::warn!("{:?} rests as it likes: {error:?}", device.name());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passed(code: u32, pressed: bool) -> Option<Act> {
        Some(Act::Event(Event::Key { code, pressed }))
    }

    #[test]
    fn some_keys_work_whatever_happens() {
        for (ctrl, alt) in [(29, 56), (97, 56), (29, 100)] {
            for (code, act) in [
                (KEY_BACKSPACE, Act::Quit),
                (KEY_F1, Act::Switch(1)),
                (KEY_F10, Act::Switch(10)),
                (KEY_F11, Act::Switch(11)),
                (KEY_F12, Act::Switch(12)),
            ] {
                let mut keys = Keys::default();
                assert_eq!(keys.key(alt, true, false), passed(alt, true));
                assert_eq!(keys.key(ctrl, true, false), passed(ctrl, true));
                assert_eq!(keys.key(code, true, false), Some(act));
                // Nobody saw it go down.
                assert_eq!(keys.key(code, false, false), None);
                assert_eq!(keys.key(ctrl, false, false), passed(ctrl, false));
            }
        }
    }

    #[test]
    fn they_are_ordinary_keys_by_themselves() {
        let mut keys = Keys::default();
        keys.key(29, true, false);
        assert_eq!(
            keys.key(KEY_BACKSPACE, true, false),
            passed(KEY_BACKSPACE, true)
        );
        assert_eq!(
            keys.key(KEY_BACKSPACE, false, false),
            passed(KEY_BACKSPACE, false)
        );
        keys.key(29, false, false);
        keys.key(56, true, false);
        assert_eq!(keys.key(KEY_F1, true, false), passed(KEY_F1, true));
    }

    #[test]
    fn keys_do_not_stay_down_on_another_terminal() {
        let mut keys = Keys::default();
        keys.key(29, true, false);
        keys.key(56, true, false);
        assert_eq!(keys.key(KEY_F1 + 1, true, false), Some(Act::Switch(2)));
        keys.let_go();
        assert_eq!(keys.key(29, false, false), None);
        assert_eq!(
            keys.key(KEY_BACKSPACE, true, false),
            passed(KEY_BACKSPACE, true)
        );
    }

    #[test]
    fn nothing_quits_while_you_are_locked_out() {
        let mut keys = Keys::default();
        keys.key(29, true, true);
        keys.key(56, true, true);
        assert_eq!(keys.key(KEY_BACKSPACE, true, true), None);
        assert_eq!(keys.key(KEY_BACKSPACE, false, true), None);
        // This is the way out if the lock is broken.
        assert_eq!(keys.key(KEY_F1 + 2, true, true), Some(Act::Switch(3)));
        assert_eq!(keys.key(KEY_BACKSPACE, true, false), Some(Act::Quit));
    }
}
