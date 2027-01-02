//! Who gets the input: you, walking, or the focused window.

use crate::{
    antenna::Part,
    app::{Aimed, App, Id, Subject},
    backend::Event,
    beeper::KEY_R,
    boom::{KEY_M, mic_key},
    clerk::KEY_P,
    coffee::KEY_C,
    hands::{KEY_1, KEY_5},
    sound::Noise,
    ticks,
    walkman::{KEY_V, volume_key},
};
use defenestrate_world::{cabinet::flick, hands::Item};
use glam::{Vec2, vec2};
use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, KeyState, Keycode},
    desktop::WindowSurfaceType,
    input::{
        keyboard::{FilterResult, Keysym},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, SERIAL_COUNTER},
};
use std::collections::HashSet;

/// Radians turned per pixel of mouse movement.
pub const TURN: f64 = 0.0022;

const LEFT_BUTTON: u32 = 0x110;
const RIGHT_BUTTON: u32 = 0x111;
const KEY_TAB: u32 = 15;
const KEY_Q: u32 = 16;
const KEY_E: u32 = 18;
const KEY_T: u32 = 20;
const KEY_S: u32 = 31;
const KEY_F: u32 = 33;
const KEY_G: u32 = 34;
const KEY_ESC: u32 = 1;
const KEY_SPACE: u32 = 57;
const KEY_UP: u32 = 103;
const KEY_DOWN: u32 = 108;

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
    /// Mouse buttons an app has seen go down.
    sent: HashSet<u32>,
    /// Keys that went down on the porch, or only woke you. No app hears of them,
    /// even when they come up.
    kept: HashSet<u32>,
    release_key: ReleaseKey,
    /// The release key went down, and nothing else has been touched since.
    tapping: bool,
}

impl Held {
    pub fn new(release_key: ReleaseKey) -> Held {
        Held {
            keys: HashSet::new(),
            sent: HashSet::new(),
            kept: HashSet::new(),
            release_key,
            tapping: false,
        }
    }

    pub fn release_key(&self) -> ReleaseKey {
        self.release_key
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

    /// Whether the release key is down.
    fn releasing(&self) -> bool {
        self.keys.iter().any(|code| self.release_key.matches(*code))
    }

    /// Forget the keys that walk. If the release key is down it still is, or the next key
    /// would go to an app that has no business with it.
    pub fn let_go(&mut self) {
        self.keys.retain(|code| self.release_key.matches(*code));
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
            // These are nobody else's, wherever you are and whatever has the keyboard.
            Event::Key { code, pressed } if let Some(press) = volume_key(code) => {
                self.held.tapping = false;
                self.volume_key(code, press, pressed);
            }
            Event::Key { code, pressed } if mic_key(code) => {
                self.held.tapping = false;
                if pressed {
                    // As with the volume.
                    self.stirred();
                    self.press_mic();
                }
            }
            Event::Key { code, pressed } => self.key(code, pressed),
            Event::Motion { x, y } => self.motion(x, y),
            Event::Button { code, pressed } => self.button(code, pressed),
            Event::Scroll { x, y } => self.scroll(x, y),
            Event::Lost => {
                for key in self.keyboard.pressed_keys() {
                    // Keycodes are the kernel's plus 8, by X11 tradition.
                    self.key(key.raw() - 8, false);
                }
                self.forget_held();
                self.held.keys.clear();
                // Somebody else may sit down before you are back.
                self.forget_typed();
                self.forget_signature();
                self.forget_tag();
            }
        }
    }

    /// Whatever you hold down counts no more.
    pub fn forget_held(&mut self) {
        self.stop_turning();
        self.held.let_go();
        self.refused = None;
        self.held.tapping = false;
        self.holding = None;
        self.drop_on_ladder();
    }

    fn key(&mut self, code: u32, pressed: bool) {
        let tapped = self.held.key(code, pressed);
        if code == KEY_TAB && !pressed {
            self.cover_tag();
        }
        if !self.held.walking() {
            self.refused = None;
        }
        let state = if pressed {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        // Whatever is pressed as you fall asleep does nothing else.
        let closing = pressed && self.doze.closing();
        let woken = self.stirred() && pressed;
        let outside = self.outside();
        // Apps leave Super to the desktop. Right Ctrl+F they want for themselves.
        let releasing = pressed && self.held.releasing();
        let desktop = releasing && self.held.release_key == ReleaseKey::Super;
        let ours = desktop && self.focused().is_some();
        let (fills, mutes) = (ours && code == KEY_F, ours && code == KEY_M);
        // That one is ours wherever you are, or an app could pretend to be a slip.
        let signing = self.slip_up();
        let calls = desktop && code == KEY_P;
        let kept = if pressed && (outside || woken || closing || signing || fills || mutes || calls)
        {
            self.held.kept.insert(code);
            true
        } else {
            self.held.kept.remove(&code)
        };
        // What an app heard go down it may hear come up, or Smithay thinks that you hold it
        // for good. Nobody has the keyboard meanwhile.
        let away = pressed && (outside || signing);
        let forward = self.focused().is_some() && !away && !kept;
        let browsing = self.focus.on() == Some(&Subject::Cabinet);
        // All of these are for typing in.
        let searching = matches!(
            self.focus.on(),
            Some(
                Subject::Board
                    | Subject::Rolodex
                    | Subject::Placard
                    | Subject::Server
                    | Subject::Console
            )
        );
        let (keyboard, time) = (self.keyboard.clone(), self.millis());
        let serial = SERIAL_COUNTER.next_serial();
        // Everything passes through here, so that the modifiers are right
        // whoever the key is for.
        let typed = keyboard.input::<Option<Keysym>, _>(
            self,
            Keycode::new(code + 8),
            state,
            serial,
            time,
            |_, modifiers, key| {
                if forward {
                    FilterResult::Forward
                } else {
                    // Shortcuts type nothing.
                    let plain = !(modifiers.ctrl || modifiers.alt || modifiers.logo);
                    FilterResult::Intercept(plain.then(|| key.modified_sym()))
                }
            },
        );
        if woken || closing {
            self.held.keys.remove(&code);
            self.held.tapping = false;
            if closing && (code == KEY_ESC || self.held.release_key.matches(code)) {
                self.stay_up();
            }
            return;
        }
        if signing {
            if tapped {
                self.put_slip_away();
            } else if pressed {
                self.slip_key(code, typed.flatten());
            }
            return;
        }
        // A key for anything else: what follows a slip waits for you to ask.
        if pressed && !calls {
            self.busy_with_else();
        }
        if calls && !outside && !self.asleep() && !self.ending() {
            self.call_pam();
            return;
        }
        if fills && !outside {
            self.toggle_filling();
            return;
        }
        if mutes && !outside {
            self.press_mic();
            return;
        }
        let resting = self.focus.on() == Some(&Subject::Bed);
        let climbing = self.focus.on() == Some(&Subject::Sill);
        if outside {
            // It may have changed, with a key on the keyboard for that.
            self.porch.lock.layout = self.layout();
            if tapped {
                self.porch_release();
            } else if pressed {
                self.porch_key(code, typed.flatten());
            }
        } else if self.asleep() {
            if tapped || (pressed && code == KEY_ESC) {
                self.stir();
            }
        } else if self.ending() {
            // Back is back, in either sense.
            let back = self.stepping_back() && matches!(code, KEY_S | KEY_DOWN);
            if tapped || (pressed && (code == KEY_ESC || back)) {
                self.think_again();
            }
        } else if self.trash.busy() {
            // Not now.
        } else if self.climbing()
            && (tapped || (pressed && matches!(code, KEY_ESC | KEY_S | KEY_DOWN)))
        {
            self.stop_climbing();
        } else if tapped {
            if self.at_console() {
                self.leave_console();
            } else if self.focus.on().is_some() {
                self.release();
            } else if self.holding_up() {
                self.lower();
            } else {
                self.free_mouse = true;
            }
        } else if pressed
            && code == KEY_F
            && let Some(id) = self.just_left()
        {
            self.fill(id, Vec2::splat(0.5));
        } else if pressed && code == KEY_M && self.focus.on().is_none() && self.trip.is_none() {
            // Also while you still glide back, and whatever you hold.
            self.press_mic();
        } else if pressed && code == KEY_P && self.focus.on().is_none() {
            // The same, also on your way through a door.
            self.call_pam();
        } else if searching {
            let typed = typed.flatten().and_then(Keysym::key_char);
            self.search_key(code, typed, pressed);
        } else if pressed && resting {
            if code == KEY_ESC {
                self.release();
            }
        } else if pressed && climbing {
            // Back is back, in either sense.
            if matches!(code, KEY_ESC | KEY_S | KEY_DOWN) {
                self.release();
            }
        } else if pressed && browsing {
            match code {
                KEY_ESC if self.reading() => self.close_folder(),
                KEY_ESC => self.release(),
                KEY_UP => self.flick(1),
                KEY_DOWN => self.flick(-1),
                _ => {}
            }
        } else if self.focus.on() == Some(&Subject::Bag) {
            match code {
                KEY_ESC if pressed && self.reading() => self.shut_folder(),
                KEY_G if pressed && self.reading() => self.return_open(),
                _ if pressed && !self.reading() => self.bag_key(code),
                _ => {}
            }
        } else if self.focus.on() == Some(&Subject::Beeper) {
            if pressed {
                self.beeper_key(code);
            }
        } else if self.focus.on() == Some(&Subject::Map) {
            if pressed {
                self.map_key(code);
            }
        } else if self.at_clipboard() {
            if pressed {
                self.clipboard_key(code);
            }
        } else if self.focus.on() == Some(&Subject::Folder) {
            match code {
                KEY_ESC if pressed => self.shut_folder(),
                KEY_G if pressed => self.return_open(),
                _ => {}
            }
        } else if self.at_print() {
            match code {
                KEY_ESC if pressed => self.lower(),
                KEY_G if pressed => self.use_print(),
                _ => {}
            }
        } else if self.focus.on() == Some(&Subject::Walkman) {
            self.walkman_key(code, pressed);
        } else if self.focus.on() == Some(&Subject::Floor) {
            if pressed {
                self.floor_key(code);
            }
        } else if self.focus.on() == Some(&Subject::Ladder) {
            if pressed {
                self.ladder_key(code);
            }
        } else if self.holds_antenna() {
            self.antenna_key(code, typed.flatten(), pressed);
        } else if self.focus.on() == Some(&Subject::Chair) {
            if pressed && (code == KEY_ESC || self.held.walking()) {
                self.release();
            }
        } else if pressed && code == KEY_SPACE && self.walking() {
            if !self.hop.in_air() {
                self.sounds.play(Noise::Hop);
            }
            self.hop.start();
        } else if pressed && self.walking() && self.trash.in_hand() {
            // Whatever else you do first takes the can back. Q does nothing, so
            // that nobody throws it out by mistake.
            match code {
                KEY_ESC | KEY_E | KEY_G => self.put_can_back(),
                KEY_T => {
                    self.put_can_back();
                    self.ask_for_terminal();
                }
                KEY_TAB => {
                    self.put_can_back();
                    self.open_bag();
                }
                KEY_R => {
                    self.put_can_back();
                    self.lift_beeper();
                }
                KEY_V => {
                    self.put_can_back();
                    self.lift_walkman();
                }
                KEY_C => {
                    self.put_can_back();
                    self.throw_out_coffee();
                }
                _ => {}
            }
        } else if pressed && self.holding_up() && matches!(code, KEY_ESC | KEY_E | KEY_Q) {
            // The rest does what it always does, and that lowers it.
            if code == KEY_ESC {
                self.lower();
            }
        } else if pressed && self.walking() {
            let held = self.in_hand();
            let at = self.aimed();
            let aimed = match at {
                Some(Aimed::Window(id, _)) => Some(id),
                _ => None,
            };
            match (code, held, aimed) {
                (KEY_T, _, _) => {
                    self.ask_for_terminal();
                }
                (KEY_TAB, _, _) => self.open_bag(),
                (KEY_F, None, Some(id)) => {
                    let uv = match at {
                        Some(Aimed::Window(_, hit)) => hit.uv,
                        _ => Vec2::splat(0.5),
                    };
                    self.fill(id, uv);
                }
                (KEY_G, _, _) => self.use_item(),
                // With fire in your hand you throw nothing by mistake.
                (KEY_ESC, _, _) => self.snuff(),
                (KEY_Q, _, _) if self.matches.burns() => {}
                (KEY_R, _, _) => self.lift_beeper(),
                (KEY_V, _, _) => self.lift_walkman(),
                (KEY_C, _, _) => self.throw_out_coffee(),
                (KEY_1..=KEY_5, _, _) => self.draw_gun(code),
                (KEY_E, Some(_), _) => self.put_down(),
                (KEY_E, None, None) if matches!(at, Some(Aimed::Trash)) => self.lift_can(),
                (KEY_E, None, Some(id)) => self.pick_up(id),
                (KEY_E, None, None) => {
                    if let Some(id) = self.latest() {
                        self.take(Item::Window(id));
                    }
                }
                (KEY_Q, None, _) if let Some(id) = self.keepsake_in_hand() => {
                    self.throw_out_keepsake(id);
                }
                (KEY_Q, Some(id), _) | (KEY_Q, None, Some(id)) => self.throw_out(id),
                _ => {}
            }
        }
    }

    fn motion(&mut self, x: f64, y: f64) {
        if self.nudged() || self.doze.closing() || self.outside() || self.slip_up() {
            // There is nothing to point at.
        } else if let Some(window) = self.focused() {
            let pixels = self.seen_pixels(window);
            let moved = self.cursor + vec2(x as f32, y as f32) / pixels;
            let (from, to) = self.mouse_limits();
            self.cursor = moved.clamp(from, to - 0.0001);
            self.point();
        } else if let Some(
            Subject::Cabinet
            | Subject::Board
            | Subject::Bed
            | Subject::Bag
            | Subject::Rolodex
            | Subject::Map
            | Subject::Clipboard
            | Subject::Folder
            | Subject::Print
            | Subject::Placard
            | Subject::Server
            | Subject::Console
            | Subject::Beeper
            | Subject::Walkman
            | Subject::Floor
            | Subject::Ladder,
        ) = self.focus.on()
        {
            let view = vec2(self.view.0 as f32, self.view.1 as f32);
            let moved = self.cursor + vec2(x as f32, y as f32) / view;
            self.cursor = moved.clamp(Vec2::ZERO, Vec2::ONE);
            if self.focus.on() == Some(&Subject::Board) {
                self.point_at_board();
            } else if self.focus.on() == Some(&Subject::Rolodex) {
                self.point_at_rolodex();
            } else if self.at_map() {
                self.point_at_map();
            } else if self.at_placard() {
                self.point_at_placard();
            } else if self.at_server() {
                self.point_at_server();
            } else if self.at_console() {
                // The caption may say something else now.
                self.stale = true;
            }
            self.point_in_bag();
            self.point_at_floor();
            self.drag_on_ladder();
        } else if self.antenna_turns() {
            self.camera.look((x * TURN) as f32, (-y * TURN) as f32);
            self.turn_antenna();
        } else if self.walking() || self.sits() {
            self.camera.look((x * TURN) as f32, (-y * TURN) as f32);
        }
    }

    /// Leaf through the open drawer, towards its back.
    fn flick(&mut self, by: i32) {
        if self.reading() {
            return;
        }
        let drawer = flick(self.drawer, by, self.room.files.len());
        if std::mem::replace(&mut self.drawer, drawer) != drawer {
            self.sounds.play(Noise::FolderFlick);
        }
    }

    /// Tell the focused window where the mouse is.
    pub fn point(&mut self) {
        let away = self.outside() || self.slip_up();
        let Some(window) = self.focused().filter(|_| !away) else {
            return;
        };
        let geometry = window.window.geometry().to_f64();
        let location = (
            geometry.loc.x + self.cursor.x as f64 * geometry.size.w,
            geometry.loc.y + self.cursor.y as f64 * geometry.size.h,
        )
            .into();
        let under = self
            .surface_under_mouse(location)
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

    /// The surface of the focused window or its menus that the mouse is on.
    fn surface_under_mouse(
        &self,
        location: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<i32, Logical>)> {
        let window = &self.focused()?.window;
        let menu = window.surface_under(location, WindowSurfaceType::POPUP);
        menu.or_else(|| {
            // Behind a dialog, or beside the window in its shadow, is not on it.
            let inside = window.geometry().to_f64().contains(location);
            let covered = !inside || self.relative_under_mouse().is_some();
            let kind = WindowSurfaceType::TOPLEVEL | WindowSurfaceType::SUBSURFACE;
            (!covered)
                .then(|| window.surface_under(location, kind))
                .flatten()
        })
    }

    fn button(&mut self, code: u32, pressed: bool) {
        self.held.tapping = false;
        let woken = self.nudged() || self.doze.closing();
        if pressed && (woken || self.outside() || self.slip_up()) {
            return;
        }
        if pressed {
            self.busy_with_else();
        }
        // Between a window and its dialogs, a click moves the keyboard too.
        if pressed
            && self.menu_ended()
            && self.pointer.current_focus().is_none()
            && let Some((id, uv)) = self.relative_under_mouse()
        {
            self.select(id, uv, !self.focus.snapped());
        }
        // An app that saw a button go down must see it come up, and no other.
        let theirs = if pressed {
            self.focused().is_some() && self.held.sent.insert(code)
        } else {
            self.held.sent.remove(&code)
        };
        if theirs {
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
        } else if pressed
            && matches!(code, LEFT_BUTTON | RIGHT_BUTTON)
            && self.focus.on() == Some(&Subject::Rolodex)
        {
            // A right click opened it, so that picks a card too.
            self.click_rolodex();
        } else if pressed && matches!(code, LEFT_BUTTON | RIGHT_BUTTON) && self.at_map() {
            // The same for a room.
            self.click_map();
        } else if pressed && code == LEFT_BUTTON && self.at_placard() {
            self.click_placard();
        } else if pressed && code == LEFT_BUTTON && self.at_server() {
            self.click_server();
        } else if pressed && code == LEFT_BUTTON && self.at_console() {
            self.click_console();
        } else if pressed && code == RIGHT_BUTTON {
            match self.focus.on() {
                Some(Subject::Cabinet) => self.pocket(),
                Some(Subject::Folder) => self.return_open(),
                Some(Subject::Print) => self.use_print(),
                // Back to where it was.
                Some(Subject::Clipboard) => self.lower_clipboard(),
                Some(Subject::Bag) if self.reading() => self.return_open(),
                Some(Subject::Bag) => self.return_from_bag(),
                Some(Subject::Ladder) => self.raise_on_ladder(),
                _ => self.use_item(),
            }
        } else if !pressed && code == LEFT_BUTTON {
            self.let_go_on_ladder();
        } else if !pressed || code != LEFT_BUTTON {
            // Out here only those two do anything.
        } else if self.at_clipboard() {
            self.click_clipboard();
        } else if self.at_print() {
            self.click_print();
        } else if self.holding_up() {
            self.press_shutter();
        } else if self.reading() {
            self.click_folder();
        } else if self.focus.on() == Some(&Subject::Cabinet) {
            let folders = self.room.folders(self.drawer);
            match self.picked(&folders) {
                Some(file) => self.open_folder(file),
                None => self.release(),
            }
        } else if self.focus.on() == Some(&Subject::Board) {
            self.click_board();
        } else if self.focus.on() == Some(&Subject::Bed) {
            self.choose_in_bed();
        } else if self.focus.on() == Some(&Subject::Sill) {
            self.jump();
        } else if self.focus.on() == Some(&Subject::Bag) {
            self.click_in_bag();
        } else if self.focus.on() == Some(&Subject::Beeper) {
            self.click_beeper();
        } else if self.focus.on() == Some(&Subject::Walkman) {
            self.click_walkman();
        } else if self.focus.on() == Some(&Subject::Floor) {
            self.click_on_floor();
        } else if self.focus.on() == Some(&Subject::Ladder) {
            self.press_on_ladder();
        } else if self.holds_antenna() {
            self.use_antenna();
        } else if self.walking() {
            match self.aimed() {
                Some(Aimed::Window(id, _)) if self.window(id).is_none() => {
                    self.notice("Nothing to type in yet");
                }
                Some(Aimed::Window(id, hit)) => {
                    self.select(id, hit.uv, self.keyboard.modifier_state().shift);
                }
                Some(Aimed::Mic) => self.press_mic(),
                Some(Aimed::Exit(exit)) => self.leave_by(&exit, false),
                Some(Aimed::Gate) => self.through_gate(),
                Some(Aimed::Bed) => self.go_to_bed(),
                Some(Aimed::Rack(workspace)) => self.use_rack(workspace),
                Some(Aimed::Lens(lens)) => self.use_dresser(lens),
                Some(Aimed::Matches) => self.use_matchbox(),
                Some(Aimed::Candle) => self.use_candle(),
                Some(Aimed::Cabinet) => self.open_cabinet(),
                Some(Aimed::Outside) if self.trash.in_hand() => self.empty_out(),
                Some(Aimed::Outside) if let Some(id) = self.keepsake_in_hand() => {
                    self.throw_out_keepsake(id);
                }
                Some(Aimed::Outside) => match self.in_hand() {
                    Some(id) => self.throw_out(id),
                    None => self.climb_out(),
                },
                Some(Aimed::Button) => self.press_button(),
                Some(Aimed::Key) => self.take_key(),
                Some(Aimed::Cord) => self.pull_cord(),
                Some(Aimed::Clock) => self.climb_ladder(),
                Some(Aimed::Hatch) => self.use_hatch(),
                Some(Aimed::Chair) => self.sit_down(),
                Some(Aimed::Antenna(Part::Handles)) => self.take_antenna(),
                Some(Aimed::Antenna(Part::Lever)) => self.pull_lever(),
                Some(Aimed::Placard) => self.step_to_placard(),
                Some(Aimed::Blade(id)) => self.use_blade(&id),
                Some(Aimed::Console(rack)) => self.pull_drawer(rack),
                Some(at @ (Aimed::Trash | Aimed::Copier)) => {
                    if let Some(id) = self.keepsake_in_hand() {
                        self.refuse_keepsake(id, &at);
                    } else if let Some(id) = self.file_in_hand() {
                        self.use_file(id, &at);
                    } else if matches!(at, Aimed::Trash) && self.hands.held() == Item::Matches {
                        self.use_matches_on_can();
                    } else if matches!(at, Aimed::Trash) {
                        self.tip_out();
                    }
                }
                Some(Aimed::Display(_)) | None if self.in_hand().is_some() => self.put_down(),
                Some(Aimed::Display(id)) => {
                    let number = self.displays.number(id);
                    self.notice(format!("Display {number} is empty. Bring it a window"));
                }
                None => self.strike(),
            }
        }
    }

    fn scroll(&mut self, x: f64, y: f64) {
        if self.nudged() || self.doze.closing() || self.outside() || self.slip_up() {
            return;
        }
        self.busy_with_else();
        if self.focus.on() == Some(&Subject::Cabinet) {
            self.flick((-y * 3.0).round() as i32);
            return;
        }
        if self.focus.on() == Some(&Subject::Board) {
            self.board.scroll((y * 3.0).round() as isize);
            return;
        }
        if self.focus.on() == Some(&Subject::Rolodex) {
            return self.flip(y);
        }
        if self.at_map() {
            return self.map_wheel(y);
        }
        if self.at_clipboard() {
            return self.clipboard_wheel(y);
        }
        if self.at_placard() {
            return self.placard_wheel(y);
        }
        if self.at_server() {
            return self.server_wheel(y);
        }
        if self.at_console() {
            return self.console_wheel(y);
        }
        if self.focus.on() == Some(&Subject::Beeper) {
            return self.beeper_wheel(y);
        }
        if self.focus.on() == Some(&Subject::Walkman) {
            return self.walkman_wheel(y);
        }
        if self.focus.on() == Some(&Subject::Floor) {
            return self.floor_wheel(y);
        }
        if self.focus.on() == Some(&Subject::Ladder) {
            return self.wheel_on_ladder(y);
        }
        if self.focused().is_none() {
            return self.turn_wheel(y);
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
    pub fn select(&mut self, id: Id, uv: Vec2, standing: bool) {
        self.dismiss_menus();
        self.leave();
        if let Some(window) = self.window_mut(id) {
            window.used = ticks::now();
        }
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
            self.focus.stand(Subject::Window(id));
        } else {
            self.focus.snap(Subject::Window(id), &self.camera, view);
        }
        self.cursor = uv.min(Vec2::splat(0.9999));
        if self.outside() || self.slip_up() {
            // It gets them when you come back in, or have signed.
            return;
        }
        let keyboard = self.keyboard.clone();
        keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
        self.point();
        self.grant_wish(id);
    }

    /// Tell the focused window that it no longer is.
    fn leave(&mut self) {
        if let Some(window) = self.focused() {
            window.window.set_activated(false);
            if window.toplevel().alive() {
                window.toplevel().send_pending_configure();
            }
        }
    }

    /// Whether clicks are free to go anywhere: no menu has claimed them.
    fn menu_ended(&mut self) -> bool {
        self.menu.take_if(|menu| menu.has_ended());
        self.menu.is_none()
    }

    /// Go back to walking, from a window or the cabinet.
    pub fn release(&mut self) {
        self.dismiss_menus();
        self.leave();
        self.letting_go();
        if self.on_ladder() {
            self.release_on_ladder();
        } else {
            self.leave_chair();
            self.leave_antenna();
            self.focus.release(&self.camera);
        }
        self.watch_filling();
        self.close_folder();
        self.drop_beeper();
        self.silence();
        self.stale = true;
    }

    /// Take the keyboard and the mouse away from whichever app has them.
    pub fn silence(&mut self) {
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
