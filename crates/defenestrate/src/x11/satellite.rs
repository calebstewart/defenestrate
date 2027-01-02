//! The real xwayland-satellite, with apps that really need X11, and no world. Nobody has written
//! down what it does, so there is a test for each thing that we rely on. What shows its windows
//! in here is as small a Wayland server as will do.

#![expect(
    clippy::disallowed_methods,
    reason = "other programs have real time, and only to end a test that is stuck"
)]

use super::*;
use smithay::{
    backend::input::{ButtonState, KeyState},
    delegate_compositor, delegate_data_device, delegate_fractional_scale, delegate_output,
    delegate_seat, delegate_shm, delegate_viewporter, delegate_xdg_decoration, delegate_xdg_shell,
    input::{
        Seat, SeatHandler, SeatState,
        keyboard::FilterResult,
        pointer::{ButtonEvent, CursorImageStatus, MotionEvent},
    },
    output::{self, Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::EventLoop,
        wayland_protocols::xdg::{
            decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as Decoration,
            shell::server::xdg_toplevel,
        },
        wayland_server::{
            Client, Display as WaylandDisplay, DisplayHandle, Resource,
            protocol::{
                wl_buffer::WlBuffer, wl_output::WlOutput, wl_seat::WlSeat, wl_surface::WlSurface,
            },
        },
    },
    utils::{SERIAL_COUNTER, Serial},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            BufferAssignment, CompositorClientState, CompositorHandler, CompositorState,
            SurfaceAttributes, with_states,
        },
        fractional_scale::{
            FractionalScaleHandler, FractionalScaleManagerState, with_fractional_scale,
        },
        output::OutputHandler,
        selection::{
            SelectionHandler, SelectionSource, SelectionTarget,
            data_device::{
                ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
                request_data_device_client_selection, set_data_device_focus,
                set_data_device_selection,
            },
        },
        shell::xdg::{
            PopupSurface, PositionerState, ShellClient, ToplevelSurface, XdgShellHandler,
            XdgShellState, XdgToplevelSurfaceData,
            decoration::{XdgDecorationHandler, XdgDecorationState},
        },
        shm::{ShmHandler, ShmState, with_buffer_contents},
        viewporter::ViewporterState,
    },
};
use std::{cell::RefCell, collections::HashMap, io::Read};

#[path = "../../tests/little_x11_app.rs"]
mod little_x11_app;

/// How long something may take, if nothing is broken.
const LONG: Duration = Duration::from_secs(30);
/// How often the satellite has to wake up. It may ask the X server for something, put what that
/// says meanwhile aside, and sleep without a look at it (0.8.3): a window that wants to open then
/// does so once anything else happens.
const NUDGE: Duration = Duration::from_millis(100);
/// The size of a window, before it is scaled.
const SIZE: (i32, i32) = (656, 416);

/// Not a test: the app that needs X11.
#[test]
#[ignore = "the app the other tests open"]
fn play() {
    if let Some(log) = std::env::var_os("LITTLE_X11_LOG") {
        little_x11_app::run(File::create(log).unwrap());
    }
}

/// What a surface shows: its size, and red, green and blue for each pixel.
struct Picture {
    size: (i32, i32),
    pixels: Vec<[u8; 3]>,
}

impl Picture {
    fn is_all(&self, colour: [u8; 3]) -> bool {
        self.pixels.iter().all(|pixel| *pixel == colour)
    }

    /// Whether each column is of one colour, red and blue by turns.
    fn is_striped(&self) -> bool {
        let wide = self.size.0 as usize;
        let mut all = self.pixels.iter().enumerate();
        all.all(|(at, pixel)| {
            let red = (at % wide).is_multiple_of(2);
            *pixel == if red { RED } else { BLUE }
        })
    }
}

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

/// Who shows the satellite's windows.
struct Viewer {
    display: DisplayHandle,
    compositor: CompositorState,
    shell: XdgShellState,
    shm: ShmState,
    data_device: DataDeviceState,
    seats: SeatState<Viewer>,
    seat: Seat<Viewer>,
    x11: X11<Viewer>,
    scale: f64,

    pictures: HashMap<WlSurface, Picture>,
    windows: Vec<ToplevelSurface>,
    menus: Vec<PopupSurface>,
    satellite: Option<ShellClient>,
    /// How often the satellite said that it is there.
    pongs: usize,
    /// Whether a window wanted the whole screen, each time it said so.
    wishes: Vec<bool>,
    /// What the X server said.
    server: Option<Arc<dyn Ping>>,
    shown: Vec<Shown>,
    gone: Vec<u32>,
    answers: Vec<u32>,
    /// What each copy can be had as.
    copies: Vec<Vec<String>>,
}

impl Host for Viewer {
    fn x11(&mut self) -> &mut X11<Viewer> {
        &mut self.x11
    }

    fn x11_news(&mut self, news: News) {
        match news {
            News::Ready(server) => self.server = Some(server),
            News::Shown(shown) => self.shown.push(shown),
            News::Gone(window) => self.gone.push(window),
            News::Answers(window) => self.answers.push(window),
        }
    }
}

#[derive(Default)]
struct ClientState(CompositorClientState);

impl smithay::reexports::wayland_server::backend::ClientData for ClientState {}

impl CompositorHandler for Viewer {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().0
    }

    fn commit(&mut self, surface: &WlSurface) {
        let (buffer, callbacks) = with_states(surface, |states| {
            let mut all = states.cached_state.get::<SurfaceAttributes>();
            let now = all.current();
            (now.buffer.take(), std::mem::take(&mut now.frame_callbacks))
        });
        if let Some(BufferAssignment::NewBuffer(buffer)) = buffer {
            let picture = with_buffer_contents(&buffer, |bytes, _, data| {
                let row = |y: i32| {
                    let from = (data.offset + y * data.stride) as usize;
                    // SAFETY: that is where the buffer says its rows are.
                    unsafe { std::slice::from_raw_parts(bytes.add(from), data.width as usize * 4) }
                };
                let pixels = (0..data.height).flat_map(|y| row(y).as_chunks::<4>().0);
                Picture {
                    size: (data.width, data.height),
                    pixels: pixels.map(|[b, g, r, _]| [*r, *g, *b]).collect(),
                }
            });
            self.pictures.insert(surface.clone(), picture.unwrap());
            buffer.release();
        }
        for callback in callbacks {
            callback.done(0);
        }
        for window in self.windows.iter().filter(|w| w.wl_surface() == surface) {
            if !window.is_initial_configure_sent() {
                window.with_pending_state(|state| state.size = Some(SIZE.into()));
                window.send_configure();
            }
        }
        for menu in self.menus.iter().filter(|m| m.wl_surface() == surface) {
            if !menu.is_initial_configure_sent() {
                menu.send_configure().unwrap();
            }
        }
    }
}

impl XdgShellHandler for Viewer {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.shell
    }

    fn new_toplevel(&mut self, window: ToplevelSurface) {
        self.windows.push(window);
    }

    fn toplevel_destroyed(&mut self, window: ToplevelSurface) {
        self.windows.retain(|other| *other != window);
    }

    fn new_client(&mut self, client: ShellClient) {
        self.satellite = Some(client);
    }

    fn client_pong(&mut self, _: ShellClient) {
        self.pongs += 1;
    }

    fn fullscreen_request(&mut self, _: ToplevelSurface, _: Option<WlOutput>) {
        self.wishes.push(true);
    }

    fn unfullscreen_request(&mut self, _: ToplevelSurface) {
        self.wishes.push(false);
    }

    fn new_popup(&mut self, menu: PopupSurface, positioner: PositionerState) {
        menu.with_pending_state(|state| state.geometry = positioner.get_geometry());
        self.menus.push(menu);
    }

    fn popup_destroyed(&mut self, menu: PopupSurface) {
        self.menus.retain(|other| *other != menu);
    }

    fn grab(&mut self, _: PopupSurface, _: WlSeat, _: Serial) {}

    fn reposition_request(&mut self, menu: PopupSurface, positioner: PositionerState, token: u32) {
        menu.with_pending_state(|state| state.geometry = positioner.get_geometry());
        menu.send_repositioned(token);
    }
}

/// Nobody draws a title bar. Without this the satellite does.
impl XdgDecorationHandler for Viewer {
    fn new_decoration(&mut self, window: ToplevelSurface) {
        window.with_pending_state(|state| state.decoration_mode = Some(Decoration::ServerSide));
    }

    fn request_mode(&mut self, _: ToplevelSurface, _: Decoration) {}

    fn unset_mode(&mut self, _: ToplevelSurface) {}
}

impl SeatHandler for Viewer {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Viewer> {
        &mut self.seats
    }

    fn focus_changed(&mut self, seat: &Seat<Viewer>, focused: Option<&WlSurface>) {
        set_data_device_focus(&self.display, seat, focused.and_then(Resource::client));
    }

    fn cursor_image(&mut self, _: &Seat<Viewer>, _: CursorImageStatus) {}
}

impl DataDeviceHandler for Viewer {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device
    }
}

impl SelectionHandler for Viewer {
    /// The text that we have copied.
    type SelectionUserData = &'static str;

    fn new_selection(
        &mut self,
        _: SelectionTarget,
        source: Option<SelectionSource>,
        _: Seat<Viewer>,
    ) {
        self.copies.extend(source.map(|source| source.mime_types()));
    }

    fn send_selection(
        &mut self,
        _: SelectionTarget,
        _: String,
        fd: OwnedFd,
        _: Seat<Viewer>,
        text: &&'static str,
    ) {
        File::from(fd).write_all(text.as_bytes()).unwrap();
    }
}

impl ClientDndGrabHandler for Viewer {}
impl ServerDndGrabHandler for Viewer {}

impl ShmHandler for Viewer {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}

impl FractionalScaleHandler for Viewer {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        self.tell_scale(&surface);
    }
}

impl BufferHandler for Viewer {
    fn buffer_destroyed(&mut self, _: &WlBuffer) {}
}

impl OutputHandler for Viewer {}

delegate_compositor!(Viewer);
delegate_xdg_shell!(Viewer);
delegate_xdg_decoration!(Viewer);
delegate_shm!(Viewer);
delegate_data_device!(Viewer);
delegate_seat!(Viewer);
delegate_output!(Viewer);
delegate_viewporter!(Viewer);
delegate_fractional_scale!(Viewer);

impl Viewer {
    fn tell_scale(&self, surface: &WlSurface) {
        with_states(surface, |states| {
            with_fractional_scale(states, |scale| scale.set_preferred_scale(self.scale));
        });
    }

    fn picture(&self, window: &ToplevelSurface) -> Option<&Picture> {
        self.pictures.get(window.wl_surface())
    }
}

/// An X11 app, which ends with the test.
struct Little {
    process: Child,
    log: PathBuf,
}

impl Little {
    fn log(&self) -> Vec<String> {
        let log = fs::read_to_string(&self.log).unwrap_or_default();
        log.lines().map(str::to_owned).collect()
    }
}

impl Drop for Little {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

struct Stand {
    viewer: Viewer,
    events: EventLoop<'static, Viewer>,
    wayland: WaylandDisplay<Viewer>,
    tmp: tempfile::TempDir,
}

impl Stand {
    /// None if this computer has no satellite.
    fn new(scale: f64) -> Option<Stand> {
        if !on_path(PROGRAM) {
            let must = std::env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_some();
            assert!(!must, "there is no {PROGRAM}");
            eprintln!("skipped: there is no {PROGRAM}");
            return None;
        }
        let tmp = tempfile::tempdir().unwrap();
        let socket = tmp.path().join("wayland");
        let events = EventLoop::try_new().unwrap();
        let mut wayland = WaylandDisplay::<Viewer>::new().unwrap();
        let display = wayland.handle();

        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        let source = Generic::new(listener, Interest::READ, Mode::Level);
        events
            .handle()
            .insert_source(source, |_, listener, viewer: &mut Viewer| {
                while let Ok((stream, _)) = listener.accept() {
                    let state = Arc::new(ClientState::default());
                    viewer.display.insert_client(stream, state).unwrap();
                }
                Ok(PostAction::Continue)
            })
            .unwrap();
        // It only wakes us: `turn` hears them.
        let poll = wayland.backend().poll_fd().try_clone_to_owned().unwrap();
        let source = Generic::new(poll, Interest::READ, Mode::Level);
        let source = events
            .handle()
            .insert_source(source, |_, _, _| Ok(PostAction::Continue));
        source.unwrap();

        let mut seats = SeatState::new();
        let mut seat = seats.new_wl_seat(&display, "seat");
        seat.add_keyboard(Default::default(), 600, 25).unwrap();
        seat.add_pointer();
        let physical = PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "none".into(),
            model: "none".into(),
        };
        let output = Output::new("screen".into(), physical);
        output.create_global::<Viewer>(&display);
        let mode = output::Mode {
            size: (1980, 1260).into(),
            refresh: 60_000,
        };
        let fraction = output::Scale::Fractional(scale);
        output.change_current_state(Some(mode), None, Some(fraction), Some((0, 0).into()));
        output.set_preferred(mode);
        XdgDecorationState::new::<Viewer>(&display);
        ViewporterState::new::<Viewer>(&display);
        FractionalScaleManagerState::new::<Viewer>(&display);

        let x11 = X11::open(Which::Own, socket.as_os_str(), events.handle()).unwrap();
        assert!(x11.display.is_some(), "no number is free");
        Some(Stand {
            viewer: Viewer {
                compositor: CompositorState::new_v6::<Viewer>(&display),
                shell: XdgShellState::new::<Viewer>(&display),
                shm: ShmState::new::<Viewer>(&display, []),
                data_device: DataDeviceState::new::<Viewer>(&display),
                display,
                seats,
                seat,
                x11,
                scale,
                pictures: HashMap::new(),
                windows: Vec::new(),
                menus: Vec::new(),
                satellite: None,
                pongs: 0,
                wishes: Vec::new(),
                server: None,
                shown: Vec::new(),
                gone: Vec::new(),
                answers: Vec::new(),
                copies: Vec::new(),
            },
            events,
            wayland,
            tmp,
        })
    }

    /// Open an app that logs to a file by this name.
    fn open(&self, name: &str, set: &[(&str, &str)]) -> Little {
        let log = self.tmp.path().join(name);
        let mut command = Command::new(std::env::current_exe().unwrap());
        let (_, here) = module_path!().split_once("::").unwrap();
        command
            .args(["--exact", "--ignored", &format!("{here}::play")])
            .env("LITTLE_X11_LOG", &log)
            .envs(set.iter().copied())
            .stdout(Stdio::null());
        self.viewer.x11.connect(&mut command);
        Little {
            process: command.spawn().unwrap(),
            log,
        }
    }

    /// Hear everybody until this is so.
    fn until(&mut self, what: &str, is: impl Fn(&Viewer) -> bool) {
        let end = Instant::now() + LONG;
        let mut nudge = Instant::now() + NUDGE;
        while !is(&self.viewer) {
            assert!(Instant::now() < end, "waited {LONG:?} for {what}");
            if Instant::now() > nudge {
                nudge += NUDGE;
                if let Some(satellite) = &self.viewer.satellite {
                    // It may still owe us the last answer.
                    let _ = satellite.send_ping(SERIAL_COUNTER.next_serial());
                }
            }
            self.wayland.dispatch_clients(&mut self.viewer).unwrap();
            self.wayland.flush_clients().unwrap();
            // An app's log wakes nobody.
            let nap = Duration::from_millis(10);
            self.events.dispatch(nap, &mut self.viewer).unwrap();
        }
    }

    /// Wait for the only window, with something in it.
    fn window(&mut self) -> ToplevelSurface {
        self.until("a window", |v| {
            v.windows.len() == 1 && v.picture(&v.windows[0]).is_some() && !v.shown.is_empty()
        });
        self.viewer.windows[0].clone()
    }

    fn resize(&mut self, window: &ToplevelSurface, size: (i32, i32), fullscreen: bool) {
        window.with_pending_state(|state| {
            state.size = Some(size.into());
            if fullscreen {
                state.states.set(xdg_toplevel::State::Fullscreen);
            } else {
                state.states.unset(xdg_toplevel::State::Fullscreen);
            }
        });
        window.send_configure();
    }

    fn click(&mut self, surface: &WlSurface, at: (f64, f64)) {
        let (viewer, serial) = (&mut self.viewer, SERIAL_COUNTER.next_serial());
        let pointer = viewer.seat.get_pointer().unwrap();
        let motion = MotionEvent {
            location: at.into(),
            serial,
            time: 0,
        };
        let focus = Some((surface.clone(), (0.0, 0.0).into()));
        pointer.motion(viewer, focus, &motion);
        for state in [ButtonState::Pressed, ButtonState::Released] {
            let button = ButtonEvent {
                serial: SERIAL_COUNTER.next_serial(),
                time: 0,
                button: 0x110,
                state,
            };
            pointer.button(viewer, &button);
        }
        pointer.frame(viewer);
    }

    /// Read what an app has copied, as text.
    fn copied(&mut self) -> String {
        let (ours, theirs) = UnixStream::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        let seat = self.viewer.seat.clone();
        request_data_device_client_selection(&seat, TEXT.into(), theirs.into()).unwrap();
        let said = RefCell::new(Vec::new());
        self.until("the text", |_| {
            (&ours).read_to_end(&mut said.borrow_mut()).is_ok()
        });
        String::from_utf8(said.take()).unwrap()
    }

    fn key(&mut self, window: &ToplevelSurface, code: u32) {
        let (viewer, serial) = (&mut self.viewer, SERIAL_COUNTER.next_serial());
        let keyboard = viewer.seat.get_keyboard().unwrap();
        keyboard.set_focus(viewer, Some(window.wl_surface().clone()), serial);
        for state in [KeyState::Pressed, KeyState::Released] {
            let serial = SERIAL_COUNTER.next_serial();
            // X11 counts from 8.
            let code = (code + 8).into();
            keyboard.input::<(), _>(viewer, code, state, serial, 0, |_, _, _| {
                FilterResult::Forward
            });
        }
    }
}

/// What a window calls itself: its app ID and its title.
fn names(window: &ToplevelSurface) -> (Option<String>, Option<String>) {
    with_states(window.wl_surface(), |states| {
        let data = states.data_map.get::<XdgToplevelSurfaceData>().unwrap();
        let data = data.lock().unwrap();
        (data.app_id.clone(), data.title.clone())
    })
}

/// It starts for the first app, and passes on what each window calls itself as the X server has it.
/// That also knows the process of the app, which the satellite does not say.
#[test]
fn we_hear_whose_windows_they_are() {
    let Some(mut stand) = Stand::new(1.0) else {
        return;
    };
    assert!(stand.viewer.x11.satellite.is_none(), "nobody needs it yet");
    let apps = ["Ada", "Bob"].map(|class| stand.open(class, &[("LITTLE_X11_CLASS", class)]));
    let named = |v: &Viewer| v.windows.iter().all(|window| names(window).1.is_some());
    stand.until("both windows", |v| {
        v.windows.len() == 2 && v.shown.len() == 2 && named(v)
    });
    for (app, class) in apps.iter().zip(["Ada", "Bob"]) {
        let mut shown = stand.viewer.shown.iter();
        let shown = shown.find(|shown| shown.pid == Some(app.process.id()));
        let shown = shown.expect("the X server knows nothing of it");
        assert_eq!(shown.class.as_deref(), Some(class));
        let theirs = (shown.class.clone(), shown.title.clone());
        let windows = stand.viewer.windows.iter();
        assert_eq!(windows.filter(|window| names(window) == theirs).count(), 1);
    }
    let client = stand.viewer.windows[0].wl_surface().client().unwrap();
    let pid = client.get_credentials(&stand.viewer.display).unwrap().pid;
    assert!(stand.viewer.x11.is_satellite(Some(pid as u32)));
    assert!(!stand.viewer.x11.is_satellite(Some(std::process::id())));
}

/// It says that it is there also if an app is not, so we ask each app by way of the X server. One
/// that never said it would answer counts as there.
#[test]
fn it_answers_for_itself_only() {
    let Some(mut stand) = Stand::new(1.0) else {
        return;
    };
    let apps = ["hangs", "stays", "stays mute"].map(|closing| {
        let set = [
            ("LITTLE_X11_CLASS", closing),
            ("LITTLE_X11_CLOSING", closing),
        ];
        stand.open(closing, &set)
    });
    stand.until("the windows", |v| {
        v.windows.len() == 3 && v.shown.len() == 3
    });
    for window in &stand.viewer.windows {
        window.send_close();
    }
    stand.until("all to hear that they should close", |_| {
        apps.iter()
            .all(|app| app.log() == ["asked to close Window"])
    });

    // The first may be to a question from before.
    let before = stand.viewer.pongs;
    stand.until("the satellite to answer", |v| v.pongs >= before + 2);

    let number = |viewer: &Viewer, class: &str| {
        let mut shown = viewer.shown.iter();
        shown
            .find(|s| s.class.as_deref() == Some(class))
            .unwrap()
            .window
    };
    let [hangs, stays, mute] = ["hangs", "stays", "stays mute"].map(|c| number(&stand.viewer, c));
    let server = stand.viewer.server.clone().unwrap();
    // The one that hangs first, so that it had the most time.
    for window in [hangs, mute, stays] {
        server.ping(window).unwrap();
    }
    stand.until("the others to answer", |v| v.answers.len() == 2);
    stand.viewer.answers.sort_unstable();
    let mut there = [stays, mute];
    there.sort_unstable();
    assert_eq!(stand.viewer.answers, there);
}

/// Each pixel that an app draws arrives as it is. It is told of another scale before its size.
#[test]
fn every_pixel_arrives_whatever_the_scale() {
    for scales in [[1.0, 1.5], [1.5, 2.0], [2.0, 1.0]] {
        let Some(mut stand) = Stand::new(scales[0]) else {
            return;
        };
        let _app = stand.open("app", &[("LITTLE_X11_STRIPES", "1")]);
        let window = stand.window();
        for scale in scales {
            stand.viewer.scale = scale;
            stand.viewer.tell_scale(window.wl_surface());
            stand.resize(&window, SIZE, false);
            let drawn = |side: i32| (f64::from(side) * scale).round() as i32;
            let size = (drawn(SIZE.0), drawn(SIZE.1));
            stand.until(&format!("sharp stripes at {scale}"), |viewer| {
                let picture = viewer.picture(&window).unwrap();
                picture.size == size && picture.is_striped()
            });
        }
    }
}

/// Menus are popups of their window, and dialogs say whose they are. Both take clicks and keys.
#[test]
fn menus_and_dialogs_have_their_window() {
    let Some(mut stand) = Stand::new(1.0) else {
        return;
    };
    let app = stand.open("app", &[]);
    let window = stand.window();
    stand.click(window.wl_surface(), (50.0, 40.0));
    stand.until("a menu", |v| {
        v.menus
            .iter()
            .any(|menu| v.pictures.contains_key(menu.wl_surface()))
    });
    let menu = stand.viewer.menus[0].clone();
    assert_eq!(
        menu.get_parent_surface().as_ref(),
        Some(window.wl_surface())
    );
    let picture = &stand.viewer.pictures[menu.wl_surface()];
    assert_eq!(picture.size, (200, 150));
    assert!(picture.is_all([0, 255, 0]));
    stand.click(menu.wl_surface(), (20.0, 20.0));
    stand.until("the menu to close", |v| v.menus.is_empty());

    stand.key(&window, 32);
    stand.until("a dialog", |v| {
        v.windows.len() == 2 && v.windows[1].parent().is_some()
    });
    let dialog = stand.viewer.windows[1].clone();
    assert_eq!(dialog.parent().as_ref(), Some(window.wl_surface()));
    stand.key(&dialog, 32);
    stand.until("the dialog to close", |v| v.windows.len() == 1);
    assert_eq!(
        app.log(),
        [
            "click on Window",
            "click on Menu",
            "key 32 on Window",
            "key 32 on Dialog"
        ]
    );
}

/// An app hears that its window should close, and we hear that it has.
#[test]
fn a_window_closes_when_we_ask() {
    let Some(mut stand) = Stand::new(1.0) else {
        return;
    };
    let app = stand.open("app", &[]);
    stand.window().send_close();
    stand.until("it to close", |v| {
        v.windows.is_empty() && !v.gone.is_empty()
    });
    assert_eq!(app.log(), ["asked to close Window"]);
    assert_eq!(stand.viewer.gone, [stand.viewer.shown[0].window]);
}

/// An app may ask for the whole screen, and has all of it then, as sharp as it can be.
#[test]
fn an_app_can_fill_the_screen() {
    for scale in [1.0, 1.5] {
        let Some(mut stand) = Stand::new(scale) else {
            return;
        };
        let _app = stand.open("app", &[]);
        let window = stand.window();
        for (key, size, fills) in [(33, (990, 630), true), (34, SIZE, false)] {
            stand.key(&window, key);
            stand.until("a wish", |v| v.wishes.last() == Some(&fills));
            stand.resize(&window, size, fills);
            let drawn = |side: i32| (f64::from(side) * scale).round() as i32;
            let size = (drawn(size.0), drawn(size.1));
            stand.until(&format!("{size:?} of blue"), |viewer| {
                let picture = viewer.picture(&window).unwrap();
                picture.size == size && picture.is_all(BLUE)
            });
        }
        assert_eq!(stand.viewer.wishes, [true, false]);
    }
}

/// What text goes by, as the X server has it: the satellite leaves the names as they are.
const TEXT: &str = "UTF8_STRING";
const KEY_C: u32 = 46;
const KEY_V: u32 = 47;

/// What an app copies we can have. That it is a secret arrives with it.
#[test]
fn copies_arrive_with_what_they_say_of_themselves() {
    for secret in [None, Some(("LITTLE_X11_SECRET", "1"))] {
        let Some(mut stand) = Stand::new(1.0) else {
            return;
        };
        let _app = stand.open("app", secret.as_slice());
        let window = stand.window();
        stand.key(&window, KEY_C);
        stand.until("a copy", |v| !v.copies.is_empty());
        let mut types = vec![TEXT];
        types.extend(secret.map(|_| "x-kde-passwordManagerHint"));
        assert_eq!(stand.viewer.copies, [types]);
        assert_eq!(stand.copied(), "out of X11");
    }
}

/// What we have copied an app can paste.
#[test]
fn an_app_pastes_what_is_ours() {
    let Some(mut stand) = Stand::new(1.0) else {
        return;
    };
    let app = stand.open("app", &[]);
    let window = stand.window();
    let (display, seat) = (stand.viewer.display.clone(), stand.viewer.seat.clone());
    set_data_device_selection::<Viewer>(&display, &seat, vec![TEXT.into()], "into X11");
    // The X server hears of it in its own time, and the first may come too early.
    let end = Instant::now() + LONG;
    while !app.log().iter().any(|line| line == "pasted into X11") {
        assert!(Instant::now() < end, "{:?}", app.log());
        let before = app.log().len();
        stand.key(&window, KEY_V);
        stand.until("something to be pasted", |_| {
            let log = app.log();
            log.len() > before && log.last().unwrap().starts_with("pasted")
        });
    }
}

/// Once an app that has copied something is gone, the satellite still says that it is there. But it
/// is empty.
#[test]
fn a_copy_outlives_its_app_in_name_only() {
    let Some(mut stand) = Stand::new(1.0) else {
        return;
    };
    let app = stand.open("app", &[]);
    let window = stand.window();
    let _other = stand.open("other", &[]);
    stand.until("both windows", |v| v.windows.len() == 2);
    stand.key(&window, KEY_C);
    stand.until("a copy", |v| !v.copies.is_empty());
    drop(app);
    stand.until("its window to go", |v| v.windows.len() == 1);
    assert_eq!(stand.copied(), "");
}

/// Apps are told of our X server, or of none, and never of the one outside.
#[test]
fn apps_never_hear_of_another_x_server() {
    let told = |x11: &X11<Viewer>| {
        let mut command = Command::new("app");
        x11.connect(&mut command);
        let told = |name: &str| {
            let mut all = command.get_envs();
            let (_, value) = all.find(|(set, _)| *set == name).expect("left as it was");
            value.map(|value| value.to_str().unwrap().to_owned())
        };
        assert_eq!(told("XAUTHORITY"), None);
        told("DISPLAY")
    };
    let events = EventLoop::<Viewer>::try_new().unwrap();
    let none = X11::open(Which::None, OsStr::new(""), events.handle()).unwrap();
    assert_eq!(told(&none), None);
    let Some(stand) = Stand::new(1.0) else {
        return;
    };
    let number = stand.viewer.x11.display.as_ref().unwrap().number;
    assert_eq!(told(&stand.viewer.x11), Some(format!(":{number}")));
}
