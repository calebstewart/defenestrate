//! The little app again, as one that needs X11: a blue window, a green menu
//! wherever you click it, and a red dialog when you press D. F asks for the
//! whole screen and G gives it back. C copies some text and V pastes. It writes what happens to it to a log, a line each.

use std::{env, fs::File, io::Write, time::Duration};
use x11rb::{
    COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT,
    connection::Connection,
    protocol::{
        Event,
        xproto::{
            AtomEnum, ClientMessageEvent, ConnectionExt as _, CreateGCAux, CreateWindowAux,
            EventMask, PropMode, Rectangle, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent,
            SelectionRequestEvent, WindowClass,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

const BLUE: u32 = 0x0000ff;
const GREEN: u32 = 0x00ff00;
const RED: u32 = 0xff0000;
/// That of the kernel plus 8.
const KEY_D: u8 = 40;
const KEY_F: u8 = 41;
const KEY_G: u8 = 42;
const KEY_C: u8 = 54;
const KEY_V: u8 = 55;
/// What it copies.
const COPIED: &str = "out of X11";

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        WM_DELETE_WINDOW,
        WM_PROTOCOLS,
        _NET_WM_PING,
        _NET_WM_NAME,
        _NET_WM_STATE,
        _NET_WM_STATE_FULLSCREEN,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DIALOG,
        UTF8_STRING,
        CLIPBOARD,
        TARGETS,
        PASTED,
        HINT: b"x-kde-passwordManagerHint",
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Window,
    Dialog,
    Menu,
}

struct Little {
    connection: RustConnection,
    root: u32,
    atoms: Atoms,
    class: String,
    /// It says that it answers pings.
    answers: bool,
    shown: Vec<(Part, u32)>,
}

fn colour() -> u32 {
    let asked = env::var("LITTLE_X11_COLOUR");
    asked.map_or(BLUE, |hex| u32::from_str_radix(&hex, 16).unwrap())
}

impl Little {
    fn open(&mut self, part: Part, at: (i16, i16), size: (u16, u16)) {
        let x = &self.connection;
        let window = x.generate_id().unwrap();
        let look = CreateWindowAux::new()
            .background_pixel(match part {
                Part::Window => colour(),
                Part::Dialog => RED,
                Part::Menu => GREEN,
            })
            .override_redirect(u32::from(part == Part::Menu))
            .event_mask(EventMask::BUTTON_PRESS | EventMask::KEY_PRESS | EventMask::EXPOSURE);
        x.create_window(
            COPY_DEPTH_FROM_PARENT,
            window,
            self.root,
            at.0,
            at.1,
            size.0,
            size.1,
            0,
            WindowClass::INPUT_OUTPUT,
            COPY_FROM_PARENT,
            &look,
        )
        .unwrap();
        let set = |name: u32, kind: AtomEnum, value: &[u8]| {
            x.change_property8(PropMode::REPLACE, window, name, kind, value)
                .unwrap();
        };
        let class = format!("little\0{}\0", self.class);
        set(
            AtomEnum::WM_CLASS.into(),
            AtomEnum::STRING,
            class.as_bytes(),
        );
        let (atoms, title) = (&self.atoms, format!("{part:?}"));
        x.change_property8(
            PropMode::REPLACE,
            window,
            atoms._NET_WM_NAME,
            atoms.UTF8_STRING,
            title.as_bytes(),
        )
        .unwrap();
        let mut protocols = vec![atoms.WM_DELETE_WINDOW];
        protocols.extend(self.answers.then_some(atoms._NET_WM_PING));
        let set = |name, kind: AtomEnum, value: &[u32]| {
            x.change_property32(PropMode::REPLACE, window, name, kind, value)
                .unwrap();
        };
        set(atoms.WM_PROTOCOLS, AtomEnum::ATOM, &protocols);
        if part == Part::Dialog {
            let parent = self.shown[0].1;
            set(
                AtomEnum::WM_TRANSIENT_FOR.into(),
                AtomEnum::WINDOW,
                &[parent],
            );
            set(
                atoms._NET_WM_WINDOW_TYPE,
                AtomEnum::ATOM,
                &[atoms._NET_WM_WINDOW_TYPE_DIALOG],
            );
        }
        x.map_window(window).unwrap();
        self.shown.push((part, window));
    }

    fn close(&mut self, part: Part) {
        for (_, window) in self.shown.extract_if(.., |(p, _)| *p == part) {
            self.connection.destroy_window(window).unwrap();
        }
    }

    /// Ask for the whole screen, or give it back.
    fn fill(&self, window: u32, on: bool) {
        let what = [on.into(), self.atoms._NET_WM_STATE_FULLSCREEN, 0, 1, 0];
        let event = ClientMessageEvent::new(32, window, self.atoms._NET_WM_STATE, what);
        let mask = EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT;
        let x = &self.connection;
        x.send_event(false, self.root, mask, event).unwrap();
    }

    /// What it copied, for whoever asks. With `LITTLE_X11_SECRET` it says that it is one.
    fn hand_out(&self, asked: &SelectionRequestEvent) {
        let (x, atoms) = (&self.connection, &self.atoms);
        let secret = env::var_os("LITTLE_X11_SECRET").is_some();
        let (window, mut property) = (asked.requestor, asked.property);
        if asked.target == atoms.TARGETS {
            let mut all = vec![atoms.TARGETS, atoms.UTF8_STRING];
            all.extend(secret.then_some(atoms.HINT));
            x.change_property32(PropMode::REPLACE, window, property, AtomEnum::ATOM, &all)
                .unwrap();
        } else if asked.target == atoms.UTF8_STRING || asked.target == atoms.HINT && secret {
            let what = if asked.target == atoms.HINT {
                "secret"
            } else {
                COPIED
            };
            let bytes = what.as_bytes();
            x.change_property8(PropMode::REPLACE, window, property, asked.target, bytes)
                .unwrap();
        } else {
            property = x11rb::NONE;
        }
        let answer = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: asked.time,
            requestor: window,
            selection: asked.selection,
            target: asked.target,
            property,
        };
        x.send_event(false, window, EventMask::NO_EVENT, answer)
            .unwrap();
    }

    /// What it asked for when it pasted.
    fn pasted(&self, answer: &SelectionNotifyEvent) -> String {
        if answer.property == x11rb::NONE {
            return "nothing".into();
        }
        let x = &self.connection;
        let asked = x.get_property(
            true,
            answer.requestor,
            answer.property,
            AtomEnum::ANY,
            0,
            1000,
        );
        String::from_utf8(asked.unwrap().reply().unwrap().value).unwrap()
    }

    /// Every other column red, from edge to edge.
    fn stripe(&self, window: u32) {
        let x = &self.connection;
        let size = x.get_geometry(window).unwrap().reply().unwrap();
        let gc = x.generate_id().unwrap();
        let red = CreateGCAux::new().foreground(RED);
        x.create_gc(gc, window, &red).unwrap();
        let columns: Vec<Rectangle> = (0..size.width as i16)
            .step_by(2)
            .map(|x| Rectangle {
                x,
                y: 0,
                width: 1,
                height: size.height,
            })
            .collect();
        x.poly_fill_rectangle(window, gc, &columns).unwrap();
        x.free_gc(gc).unwrap();
    }
}

pub fn run(mut log: File) {
    let (connection, screen) = x11rb::connect(None).unwrap();
    let root = connection.setup().roots[screen].root;
    let atoms = Atoms::new(&connection).unwrap().reply().unwrap();
    let closing = env::var("LITTLE_X11_CLOSING").unwrap_or_default();
    let stripes = env::var_os("LITTLE_X11_STRIPES").is_some();
    let mut little = Little {
        connection,
        root,
        atoms,
        class: env::var("LITTLE_X11_CLASS").unwrap_or("LittleX11".into()),
        answers: closing != "stays mute",
        shown: Vec::new(),
    };
    little.open(Part::Window, (0, 0), (300, 200));
    loop {
        little.connection.flush().unwrap();
        // The X server goes before we do.
        let Ok(event) = little.connection.wait_for_event() else {
            return;
        };
        let part = |window| {
            let mut shown = little.shown.iter();
            shown.find(|(_, w)| *w == window).map(|(part, _)| *part)
        };
        let mut say = |what: String| writeln!(log, "{what}").unwrap();
        match event {
            Event::Expose(event) if stripes => little.stripe(event.window),
            Event::ButtonPress(event) => {
                let Some(on) = part(event.event) else {
                    continue;
                };
                say(format!("click on {on:?}"));
                if on == Part::Window && little.shown.len() == 1 {
                    little.open(Part::Menu, (event.root_x, event.root_y), (200, 150));
                } else {
                    little.close(Part::Menu);
                }
            }
            Event::KeyPress(event) => {
                let Some(on) = part(event.event) else {
                    continue;
                };
                say(format!("key {} on {on:?}", event.detail - 8));
                match (on, event.detail) {
                    (Part::Window, KEY_D) => little.open(Part::Dialog, (0, 0), (300, 200)),
                    (Part::Window, KEY_F) => little.fill(event.event, true),
                    (Part::Window, KEY_G) => little.fill(event.event, false),
                    (Part::Window, KEY_C) => {
                        let clipboard = little.atoms.CLIPBOARD;
                        (little.connection)
                            .set_selection_owner(event.event, clipboard, event.time)
                            .unwrap();
                    }
                    (Part::Window, KEY_V) => {
                        let atoms = &little.atoms;
                        (little.connection)
                            .convert_selection(
                                event.event,
                                atoms.CLIPBOARD,
                                atoms.UTF8_STRING,
                                atoms.PASTED,
                                event.time,
                            )
                            .unwrap();
                    }
                    (Part::Dialog, KEY_D) => little.close(Part::Dialog),
                    _ => {}
                }
            }
            Event::SelectionRequest(asked) => little.hand_out(&asked),
            Event::SelectionNotify(answer) => say(format!("pasted {}", little.pasted(&answer))),
            Event::ClientMessage(mut event) => {
                let what = event.data.as_data32()[0];
                if what == little.atoms._NET_WM_PING {
                    event.window = little.root;
                    let mask = EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT;
                    let x = &little.connection;
                    x.send_event(false, little.root, mask, event).unwrap();
                } else if what == little.atoms.WM_DELETE_WINDOW {
                    let on = part(event.window);
                    say(format!("asked to close {:?}", on.unwrap()));
                    match closing.as_str() {
                        // Until whoever started us is gone, and the X server with it.
                        "hangs" => {
                            let parent = std::os::unix::process::parent_id();
                            while std::os::unix::process::parent_id() == parent {
                                std::thread::sleep(Duration::from_millis(200));
                            }
                            return;
                        }
                        "" => return,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}
