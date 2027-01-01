//! An app with just enough in it to test with: a blue window, a green menu
//! wherever you click it, and a red dialog when you press D. H takes its picture
//! down, as apps do on closing. It writes what
//! happens to it to a log, a line each. Like some browsers it can be asked for
//! another window while it runs, a green one. And it can be told to draw as
//! often as it is let, which it notes in a file of its own, as it does every size
//! its window is asked to be. Or it can keep the screen on, like a video player. F asks
//! for the whole screen and G gives it back, and it can ask as it opens. V hides the mouse.
//! L asks for the screen too, but a little later.

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{fs, fs::File, io::Write, os::fd::AsFd, path::PathBuf};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_callback::{self, WlCallback},
        wl_compositor::WlCompositor,
        wl_keyboard::{self, WlKeyboard},
        wl_pointer::{self, WlPointer},
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
        wl_shm::{self, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::idle_inhibit::zv1::client::{
    zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1, zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
};
use wayland_protocols::xdg::shell::client::{
    xdg_popup::{self, XdgPopup},
    xdg_positioner::{Anchor, ConstraintAdjustment, Gravity, XdgPositioner},
    xdg_surface::{self, XdgSurface},
    xdg_toplevel::{self, XdgToplevel},
    xdg_wm_base::{self, XdgWmBase},
};

const BLUE: u32 = 0xff0000ff;
const GREEN: u32 = 0xff00ff00;
const RED: u32 = 0xffff0000;
const KEY_D: u32 = 32;
const KEY_F: u32 = 33;
const KEY_G: u32 = 34;
const KEY_H: u32 = 35;
const KEY_L: u32 = 38;
const KEY_V: u32 = 47;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Window,
    Dialog,
    Menu,
    Another,
}

struct Shown {
    part: Part,
    surface: WlSurface,
    xdg: XdgSurface,
    toplevel: Option<XdgToplevel>,
    popup: Option<XdgPopup>,
    size: (i32, i32),
}

struct State {
    compositor: WlCompositor,
    shell: XdgWmBase,
    shm: WlShm,
    seat: WlSeat,
    shown: Vec<Shown>,
    pointer_on: Option<WlSurface>,
    pointer_at: (f64, f64),
    keys_on: Option<WlSurface>,
    log: File,
    closing: Closing,
    /// Grows by a byte for each frame it may draw.
    frames: Option<File>,
    /// Gets a line for each size it is asked to be.
    sizes: Option<File>,
    /// Whether it was told last that its window is fullscreen.
    fullscreen: bool,
    /// The mouse, and when that came to it.
    pointer: WlPointer,
    entered: u32,
    /// It shows nothing any more.
    hidden: bool,
    done: bool,
}

/// What it does when asked to close.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Closing {
    #[default]
    Quits,
    /// Ask before that, the first time.
    Asks,
    /// Hang for good.
    Hangs,
    /// Hang for five seconds, and stay open.
    Naps,
    /// Close the window, and open another a little later.
    AsksLate,
}

/// Once the file `asked` appears it opens another window, and deletes that.
pub fn run(
    log: File,
    closing: Closing,
    asked: Option<PathBuf>,
    frames: Option<File>,
    sizes: Option<File>,
    plays: bool,
    fills: bool,
) {
    let connection = Connection::connect_to_env().unwrap();
    let (globals, mut queue) = registry_queue_init::<State>(&connection).unwrap();
    let handle = queue.handle();
    let seat: WlSeat = globals.bind(&handle, 1..=5, ()).unwrap();
    let pointer = seat.get_pointer(&handle, ());
    seat.get_keyboard(&handle, ());
    let mut state = State {
        compositor: globals.bind(&handle, 1..=4, ()).unwrap(),
        shell: globals.bind(&handle, 1..=3, ()).unwrap(),
        shm: globals.bind(&handle, 1..=1, ()).unwrap(),
        seat,
        shown: Vec::new(),
        pointer_on: None,
        pointer_at: (0.0, 0.0),
        keys_on: None,
        log,
        closing,
        frames,
        sizes,
        fullscreen: false,
        pointer,
        entered: 0,
        hidden: false,
        done: false,
    };
    state.open(&handle, Part::Window, (300, 200));
    if fills {
        state
            .window()
            .toplevel
            .as_ref()
            .unwrap()
            .set_fullscreen(None);
    }
    if plays {
        let manager: ZwpIdleInhibitManagerV1 = globals.bind(&handle, 1..=1, ()).unwrap();
        manager.create_inhibitor(&state.window().surface, &handle, ());
    }
    while !state.done {
        let Some(asked) = &asked else {
            queue.blocking_dispatch(&mut state).unwrap();
            continue;
        };
        queue.flush().unwrap();
        if let Some(guard) = queue.prepare_read() {
            let mut fds = [PollFd::new(&connection, PollFlags::IN)];
            let patience = Timespec {
                tv_sec: 0,
                tv_nsec: 50_000_000,
            };
            if poll(&mut fds, Some(&patience)).unwrap() > 0 {
                guard.read().unwrap();
            }
        }
        queue.dispatch_pending(&mut state).unwrap();
        if asked.exists() {
            fs::remove_file(asked).unwrap();
            state.open(&handle, Part::Another, (300, 200));
        }
    }
}

impl State {
    fn say(&mut self, what: String) {
        writeln!(self.log, "{what}").unwrap();
    }

    fn part(&self, surface: &Option<WlSurface>) -> Option<Part> {
        let surface = surface.as_ref()?;
        let shown = self.shown.iter().find(|s| s.surface == *surface);
        shown.map(|s| s.part)
    }

    fn window(&self) -> &Shown {
        &self.shown[0]
    }

    fn open(&mut self, handle: &QueueHandle<State>, part: Part, size: (i32, i32)) {
        let surface = self.compositor.create_surface(handle, ());
        let xdg = self.shell.get_xdg_surface(&surface, handle, ());
        let toplevel = xdg.get_toplevel(handle, ());
        toplevel.set_title(format!("{part:?}"));
        toplevel.set_app_id("little-app".into());
        if part == Part::Dialog {
            toplevel.set_parent(self.window().toplevel.as_ref());
        }
        surface.commit();
        self.shown.push(Shown {
            part,
            surface,
            xdg,
            toplevel: Some(toplevel),
            popup: None,
            size,
        });
    }

    fn open_menu(&mut self, handle: &QueueHandle<State>, serial: u32) {
        let size = (200, 150);
        let place = self.shell.create_positioner(handle, ());
        place.set_size(size.0, size.1);
        let (x, y) = self.pointer_at;
        place.set_anchor_rect(x as i32, y as i32, 1, 1);
        place.set_anchor(Anchor::BottomRight);
        place.set_gravity(Gravity::BottomRight);
        place.set_constraint_adjustment(ConstraintAdjustment::FlipX | ConstraintAdjustment::FlipY);
        let surface = self.compositor.create_surface(handle, ());
        let xdg = self.shell.get_xdg_surface(&surface, handle, ());
        let popup = xdg.get_popup(Some(&self.window().xdg), &place, handle, ());
        popup.grab(&self.seat, serial);
        surface.commit();
        self.shown.push(Shown {
            part: Part::Menu,
            surface,
            xdg,
            toplevel: None,
            popup: Some(popup),
            size,
        });
    }

    fn close(&mut self, part: Part) {
        while let Some(i) = self.shown.iter().rposition(|s| s.part == part) {
            let shown = self.shown.remove(i);
            if let Some(popup) = shown.popup {
                popup.destroy();
            }
            if let Some(toplevel) = shown.toplevel {
                toplevel.destroy();
            }
            shown.xdg.destroy();
            shown.surface.destroy();
        }
    }
}

impl Dispatch<XdgSurface, ()> for State {
    fn event(
        state: &mut State,
        xdg: &XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<State>,
    ) {
        let xdg_surface::Event::Configure { serial } = event else {
            return;
        };
        xdg.ack_configure(serial);
        if state.hidden {
            return;
        }
        let Some(shown) = state.shown.iter().find(|s| s.xdg == *xdg) else {
            return;
        };
        let colour = match shown.part {
            Part::Window => BLUE,
            Part::Dialog => RED,
            Part::Menu | Part::Another => GREEN,
        };
        let (w, h) = shown.size;
        let pixels = colour.to_le_bytes().repeat((w * h) as usize);
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&pixels).unwrap();
        let pool = state
            .shm
            .create_pool(file.as_fd(), pixels.len() as i32, handle, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, handle, ());
        pool.destroy();
        shown.surface.attach(Some(&buffer), 0, 0);
        shown.surface.damage_buffer(0, 0, w, h);
        if state.frames.is_some() && shown.part == Part::Window {
            shown.surface.frame(handle, ());
        }
        shown.surface.commit();
    }
}

impl Dispatch<WlCallback, ()> for State {
    fn event(
        state: &mut State,
        _: &WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<State>,
    ) {
        if let Some(frames) = &mut state.frames {
            frames.write_all(b".").unwrap();
        }
        let surface = &state.window().surface;
        surface.damage_buffer(0, 0, 1, 1);
        surface.frame(handle, ());
        surface.commit();
    }
}

impl Dispatch<XdgToplevel, ()> for State {
    fn event(
        state: &mut State,
        toplevel: &XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        connection: &Connection,
        handle: &QueueHandle<State>,
    ) {
        let mut all = state.shown.iter_mut();
        let Some(shown) = all.find(|s| s.toplevel.as_ref() == Some(toplevel)) else {
            return;
        };
        match event {
            xdg_toplevel::Event::Configure {
                width,
                height,
                states,
            } if width > 0 && height > 0 => {
                shown.size = (width, height);
                let part = shown.part;
                let (all, _) = states.as_chunks::<4>();
                let full = xdg_toplevel::State::Fullscreen as u32;
                let fullscreen = all.iter().any(|s| u32::from_ne_bytes(*s) == full);
                if part == Part::Window && fullscreen != state.fullscreen {
                    state.fullscreen = fullscreen;
                    state.say(match fullscreen {
                        true => format!("fullscreen at {width}x{height}"),
                        false => "no longer fullscreen".into(),
                    });
                }
                if let Some(sizes) = state.sizes.as_mut().filter(|_| part == Part::Window) {
                    writeln!(sizes, "{width}x{height}").unwrap();
                }
            }
            xdg_toplevel::Event::Close => {
                let part = shown.part;
                state.say(format!("asked to close {part:?}"));
                if state.closing == Closing::Naps {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    return;
                }
                if state.closing == Closing::AsksLate && part == Part::Window {
                    state.close(part);
                    connection.flush().unwrap();
                    std::thread::sleep(std::time::Duration::from_millis(1000));
                    return state.open(handle, Part::Another, (300, 200));
                }
                if state.closing == Closing::Hangs {
                    // Until whoever started us is gone.
                    let parent = std::os::unix::process::parent_id();
                    while std::os::unix::process::parent_id() == parent {
                        std::thread::sleep(std::time::Duration::from_millis(200));
                    }
                    std::process::exit(0);
                }
                if part == Part::Dialog {
                    state.close(Part::Dialog);
                } else if std::mem::take(&mut state.closing) == Closing::Asks {
                    state.open(handle, Part::Dialog, (300, 200));
                } else {
                    state.done = true;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<XdgPopup, ()> for State {
    fn event(
        state: &mut State,
        _: &XdgPopup,
        event: xdg_popup::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let xdg_popup::Event::PopupDone = event {
            state.say("menu dismissed".into());
            state.close(Part::Menu);
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        state: &mut State,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<State>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                serial,
                surface,
                surface_x,
                surface_y,
            } => {
                state.entered = serial;
                state.pointer_on = Some(surface);
                state.pointer_at = (surface_x, surface_y);
            }
            wl_pointer::Event::Leave { .. } => state.pointer_on = None,
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => state.pointer_at = (surface_x, surface_y),
            wl_pointer::Event::Button {
                serial,
                state: WEnum::Value(wl_pointer::ButtonState::Pressed),
                ..
            } => {
                let on = state.part(&state.pointer_on);
                state.say(format!("click on {on:?}"));
                match on {
                    Some(Part::Window) if state.shown.len() == 1 => {
                        state.open_menu(handle, serial);
                    }
                    Some(_) => state.close(Part::Menu),
                    None => {}
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        state: &mut State,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<State>,
    ) {
        match event {
            wl_keyboard::Event::Enter { surface, .. } => state.keys_on = Some(surface),
            wl_keyboard::Event::Leave { .. } => state.keys_on = None,
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } => {
                let on = state.part(&state.keys_on);
                state.say(format!("key {key} on {on:?}"));
                match (on, key) {
                    (Some(Part::Window), KEY_D) => state.open(handle, Part::Dialog, (300, 200)),
                    (Some(Part::Window), KEY_F) => {
                        state
                            .window()
                            .toplevel
                            .as_ref()
                            .unwrap()
                            .set_fullscreen(None);
                    }
                    (Some(Part::Window), KEY_L) => {
                        std::thread::sleep(std::time::Duration::from_millis(1500));
                        state
                            .window()
                            .toplevel
                            .as_ref()
                            .unwrap()
                            .set_fullscreen(None);
                    }
                    (Some(Part::Window), KEY_G) => {
                        state.window().toplevel.as_ref().unwrap().unset_fullscreen();
                    }
                    (Some(Part::Window), KEY_V) => {
                        state.pointer.set_cursor(state.entered, None, 0, 0);
                    }
                    (Some(Part::Window), KEY_H) => {
                        state.hidden = true;
                        state.window().surface.attach(None, 0, 0);
                        state.window().surface.commit();
                    }
                    (Some(Part::Dialog), KEY_D) => state.close(Part::Dialog),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<XdgWmBase, ()> for State {
    fn event(
        _: &mut State,
        shell: &XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            shell.pong(serial);
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut State,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}

delegate_noop!(State: ignore WlCompositor);
delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlShmPool);
delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore XdgPositioner);
delegate_noop!(State: ignore ZwpIdleInhibitManagerV1);
delegate_noop!(State: ignore ZwpIdleInhibitorV1);
