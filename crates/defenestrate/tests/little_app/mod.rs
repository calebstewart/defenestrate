//! An app with just enough in it to test with: a blue window, a green menu
//! wherever you click it, and a red dialog when you press D. H takes its picture
//! down, as apps do on closing. It writes what
//! happens to it to a log, a line each. It can be told to draw as
//! often as it is let, which it notes in a file of its own, as it does every size
//! its window is asked to be. Or it can keep the screen on, like a video player. F asks
//! for the whole screen and G gives it back, and it can ask as it opens. V hides the mouse.
//!
//! X lets other apps hang dialogs on its window: it writes down how to name it. Another
//! one of these can be such a dialog, red. Or it is red and nobody's, and calls itself
//! whatever it is told to.
//!
//! It draws at the scale it is asked to, whole or not. Its window can have another colour, or
//! every other column red, so that a picture of it shows whether it was blurred. R turns it red.
//!
//! What it does by itself it does on cue, see `LittleApp::cue`. As a program it gets those
//! from the run that started it, over a socket (`src/cues.rs`), and says when it is done.

mod copies;

use copies::Copies;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{
    env,
    ffi::OsString,
    fs,
    fs::File,
    io::{BufRead, BufReader, Write},
    os::{
        fd::AsFd,
        linux::net::SocketAddrExt,
        unix::{
            ffi::OsStrExt,
            net::{SocketAddr, UnixStream},
        },
    },
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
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
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::wp::idle_inhibit::zv1::client::{
    zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1, zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use wayland_protocols::xdg::foreign::zv2::client::{
    zxdg_exported_v2::{self, ZxdgExportedV2},
    zxdg_exporter_v2::ZxdgExporterV2,
    zxdg_imported_v2::ZxdgImportedV2,
    zxdg_importer_v2::ZxdgImporterV2,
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
const KEY_R: u32 = 19;
const KEY_V: u32 = 47;
const KEY_X: u32 = 45;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Window,
    Dialog,
    Menu,
    Another,
    /// All that an app shows which only asks something.
    Prompt,
}

struct Shown {
    part: Part,
    surface: WlSurface,
    xdg: XdgSurface,
    toplevel: Option<XdgToplevel>,
    popup: Option<XdgPopup>,
    size: (i32, i32),
    viewport: WpViewport,
    fraction: WpFractionalScaleV1,
    /// How many pixels go in 120 of its units.
    scale: u32,
    /// It knows its size.
    ready: bool,
}

struct State {
    compositor: WlCompositor,
    shell: XdgWmBase,
    shm: WlShm,
    viewporter: WpViewporter,
    fractions: WpFractionalScaleManagerV1,
    seat: WlSeat,
    shown: Vec<Shown>,
    pointer_on: Option<WlSurface>,
    pointer_at: (f64, f64),
    keys_on: Option<WlSurface>,
    log: File,
    closing: Closing,
    /// It hangs from now on.
    stuck: Option<Closing>,
    /// Grows by a byte for each frame it may draw.
    frames: Option<File>,
    /// Gets a line for each size it is asked to be.
    sizes: Option<File>,
    orders: Option<File>,
    /// Whether it was told last that its window is fullscreen.
    fullscreen: bool,
    /// The mouse, and when that came to it.
    pointer: WlPointer,
    entered: u32,
    /// It shows nothing any more.
    hidden: bool,
    done: bool,
    id: String,
    /// It only asks something.
    asks: bool,
    colour: u32,
    stripes: bool,
    exporter: ZxdgExporterV2,
    copies: Copies,
    /// Where to write down the name that other apps can use for its window.
    handle: Option<PathBuf>,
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
    /// Hang until somebody wakes it, and stay open.
    Naps,
    /// Close the window, but stay for a cue.
    Lingers,
    /// Nothing, but it is there.
    Stays,
}

/// What it is like, besides.
#[derive(Default)]
pub struct Setup {
    pub closing: Closing,
    /// It opens no window before it gets the cue.
    pub waits: bool,
    pub frames: Option<File>,
    pub sizes: Option<File>,
    /// For those and its scales, in order.
    pub orders: Option<File>,
    pub plays: bool,
    pub fills: bool,
    pub handle: Option<PathBuf>,
    /// Of its window, if that is not blue.
    pub colour: Option<u32>,
    /// Every other column of its window is red.
    pub stripes: bool,
    /// It only asks something, and calls itself this.
    pub prompt: Option<String>,
    /// Where the name is of the window that it is a dialog of.
    pub parent: Option<PathBuf>,
}

/// One of these while it runs.
pub struct LittleApp {
    connection: Connection,
    queue: EventQueue<State>,
    state: State,
    globals: GlobalList,
    parent: Option<PathBuf>,
    plays: bool,
    fills: bool,
}

/// Run one as a program, which is like its environment says, until it is done.
pub fn play() {
    let path = |name| env::var_os(name).map(PathBuf::from);
    let file = |name| path(name).map(|path| File::create(path).unwrap());
    let name = env::var("LITTLE_APP_NAME").unwrap_or("app".into());
    // First of all, as somebody waits for that.
    let mut cues = Cues::connect(&name);
    let setup = Setup {
        closing: match env::var("LITTLE_APP_CLOSING").as_deref() {
            Err(_) => Closing::Quits,
            Ok("asks") => Closing::Asks,
            Ok("hangs") => Closing::Hangs,
            Ok("naps") => Closing::Naps,
            Ok("lingers") => Closing::Lingers,
            Ok("stays") => Closing::Stays,
            Ok(other) => panic!("{other}?"),
        },
        waits: path("LITTLE_APP_WAITS").is_some(),
        frames: None,
        sizes: file("LITTLE_APP_SIZES"),
        orders: None,
        plays: path("LITTLE_APP_PLAYS").is_some(),
        fills: path("LITTLE_APP_FILLS").is_some(),
        handle: path("LITTLE_APP_HANDLE"),
        colour: env::var("LITTLE_APP_COLOUR")
            .ok()
            .map(|hex| 0xff000000 | u32::from_str_radix(&hex, 16).unwrap()),
        stripes: path("LITTLE_APP_STRIPES").is_some(),
        prompt: env::var("LITTLE_APP_PROMPT").ok(),
        parent: path("LITTLE_APP_PARENT"),
    };
    // Several may share one, one after another.
    let log = path("LITTLE_APP_LOG").expect("it needs a log");
    let log = File::options().create(true).append(true).open(log).unwrap();
    let mut app = LittleApp::open(Connection::connect_to_env().unwrap(), log, setup);
    let (mut heard, mut hung) = (0, false);
    while !app.done() {
        let (ours, world) = app.wait(&cues, hung);
        if world && !hung {
            heard += app.hear(Duration::ZERO);
            hung |= app.stuck().is_some();
        }
        if !ours {
            continue;
        }
        let Some(line) = cues.next() else {
            // Whoever started us is gone.
            return;
        };
        let answer = match line.strip_prefix("cue ") {
            None if hung => "hung".into(),
            None => {
                heard += app.queue.roundtrip(&mut app.state).unwrap();
                hung |= app.stuck().is_some();
                format!("done {}", std::mem::take(&mut heard))
            }
            Some("hang") => {
                hung = true;
                "ok".into()
            }
            Some("wake") => {
                hung = false;
                "ok".into()
            }
            Some(what) => app.cue(what),
        };
        cues.say(&answer);
    }
    // What it took down should be down before it ends.
    let _ = app.queue.flush();
}

/// The line to whoever gives the cues.
struct Cues {
    lines: BufReader<UnixStream>,
}

impl Cues {
    fn connect(name: &str) -> Cues {
        let address = env::var("DEFENESTRATE_CUES").expect("a run with --cues");
        let address = SocketAddr::from_abstract_name(address).unwrap();
        let stream = UnixStream::connect_addr(&address).unwrap();
        let mut cues = Cues {
            lines: BufReader::new(stream),
        };
        cues.say(&format!("hello {name}"));
        cues
    }

    fn say(&mut self, what: &str) {
        // If nobody listens any more, the next line says so.
        let _ = writeln!(self.lines.get_mut(), "{what}");
    }

    /// None once the run has ended. They come one at a time, so none is left in the buffer.
    fn next(&mut self) -> Option<String> {
        let mut line = String::new();
        let count = self.lines.read_line(&mut line).unwrap_or(0);
        (count > 0).then(|| line.trim_end().to_owned())
    }
}

impl LittleApp {
    /// Waits for the other side to answer.
    pub fn open(connection: Connection, log: File, setup: Setup) -> LittleApp {
        let Setup {
            closing,
            waits,
            frames,
            sizes,
            orders,
            plays,
            fills,
            handle: written,
            colour,
            stripes,
            prompt,
            parent,
        } = setup;
        let (globals, queue) = registry_queue_init::<State>(&connection).unwrap();
        let handle = queue.handle();
        let seat: WlSeat = globals.bind(&handle, 1..=5, ()).unwrap();
        let pointer = seat.get_pointer(&handle, ());
        seat.get_keyboard(&handle, ());
        let copies = Copies::new(&globals, &handle, &seat);
        let state = State {
            copies,
            compositor: globals.bind(&handle, 1..=4, ()).unwrap(),
            shell: globals.bind(&handle, 1..=3, ()).unwrap(),
            shm: globals.bind(&handle, 1..=1, ()).unwrap(),
            viewporter: globals.bind(&handle, 1..=1, ()).unwrap(),
            fractions: globals.bind(&handle, 1..=1, ()).unwrap(),
            seat,
            shown: Vec::new(),
            pointer_on: None,
            pointer_at: (0.0, 0.0),
            keys_on: None,
            log,
            closing,
            stuck: None,
            frames,
            sizes,
            orders,
            fullscreen: false,
            pointer,
            entered: 0,
            hidden: false,
            done: false,
            id: prompt.clone().unwrap_or("little-app".into()),
            asks: prompt.is_some(),
            colour: colour.unwrap_or(BLUE),
            stripes,
            exporter: globals.bind(&handle, 1..=1, ()).unwrap(),
            handle: written,
        };
        let mut app = LittleApp {
            connection,
            queue,
            state,
            globals,
            parent,
            plays,
            fills,
        };
        if !waits {
            app.show();
        }
        app
    }

    /// Open its window.
    fn show(&mut self) {
        let handle = self.queue.handle();
        let part = if self.state.asks {
            Part::Prompt
        } else {
            Part::Window
        };
        self.state.open(&handle, part, (300, 200));
        if let Some(parent) = self.parent.take() {
            self.adopt(&parent);
        }
        if self.fills {
            self.state.fill();
        }
        if self.plays {
            let manager: ZwpIdleInhibitManagerV1 = self.globals.bind(&handle, 1..=1, ()).unwrap();
            manager.create_inhibitor(&self.state.window().surface, &handle, ());
        }
    }

    /// Say whose dialog it is: of the window whose name is in this file.
    fn adopt(&mut self, parent: &Path) {
        let handle = self.queue.handle();
        let name = fs::read_to_string(parent).unwrap();
        let importer: ZxdgImporterV2 = self.globals.bind(&handle, 1..=1, ()).unwrap();
        let imported = importer.import_toplevel(name, &handle, ());
        imported.set_parent_of(&self.state.window().surface);
    }

    /// Do something by itself, and say how that went:
    ///
    /// - `open`: the window, if it waits with that
    /// - `another`: a green window, as some browsers are asked for while they run
    /// - `adopt FILE`: say whose dialog it is, by the name of a window in this file
    /// - `fill`: ask for the whole screen
    /// - `start NAME [SET=TO]...`: another one of these, which is called that and has its log
    ///   beside ours
    /// - `where`: write down the directory it is in
    /// - `env NAME`: write down what its environment says of this
    /// - `exit CODE`
    /// - what has to do with copying: see `LittleApp::copies`
    ///
    /// Programs can also `hang` and `wake`.
    pub fn cue(&mut self, what: &str) -> String {
        let handle = self.queue.handle();
        let words: Vec<&str> = what.split(' ').collect();
        match words[..] {
            ["open"] => self.show(),
            ["another"] => self.state.open(&handle, Part::Another, (300, 200)),
            ["adopt", parent] => self.adopt(Path::new(parent)),
            ["fill"] => self.state.fill(),
            ["start", name, ref set @ ..] => {
                let log = env::var_os("LITTLE_APP_LOG").map(PathBuf::from);
                let log = log.unwrap().with_file_name(format!("{name}.log"));
                let mut command = Command::new(env::current_exe().unwrap());
                let all = env::vars_os().map(|(name, _)| name);
                let ours = |name: &OsString| name.as_bytes().starts_with(b"LITTLE_APP_");
                for name in all.filter(ours) {
                    command.env_remove(name);
                }
                command
                    .args(env::args_os().skip(1))
                    .env("LITTLE_APP_NAME", name)
                    .env("LITTLE_APP_LOG", log)
                    .envs(set.iter().map(|set| set.split_once('=').unwrap()));
                return format!("ok {}", command.spawn().unwrap().id());
            }
            ["where"] => {
                let place = env::current_dir().unwrap();
                self.state.say(format!("in {}", place.display()));
            }
            ["env", name] => {
                let value = env::var(name).unwrap_or("not set".into());
                self.state.say(format!("{name} is {value}"));
            }
            ["exit", code] => std::process::exit(code.parse().unwrap()),
            _ if self.copies(&words) => {}
            _ => return format!("no, what is {what:?}?"),
        }
        "ok".into()
    }

    /// Wait for a cue, or if it does not hang for the world too. Says which there is.
    fn wait(&mut self, cues: &Cues, hung: bool) -> (bool, bool) {
        self.queue.flush().unwrap();
        if !hung && self.queue.dispatch_pending(&mut self.state).unwrap() > 0 {
            return (false, true);
        }
        let cues = PollFd::new(cues.lines.get_ref(), PollFlags::IN);
        let mut fds = vec![cues];
        if !hung {
            fds.push(PollFd::new(&self.connection, PollFlags::IN));
        }
        poll(&mut fds, None).unwrap();
        let ready = |fd: Option<&PollFd>| fd.is_some_and(|fd| !fd.revents().is_empty());
        (ready(fds.first()), ready(fds.get(1)))
    }

    /// Send what it has to say, and do what it is told within so much time. Returns how
    /// much that was.
    pub fn hear(&mut self, patience: Duration) -> usize {
        self.queue.flush().unwrap();
        if let Some(guard) = self.queue.prepare_read() {
            let mut fds = [PollFd::new(&self.connection, PollFlags::IN)];
            let patience = Timespec {
                tv_sec: 0,
                tv_nsec: patience.subsec_nanos().into(),
            };
            if poll(&mut fds, Some(&patience)).unwrap() > 0 {
                guard.read().unwrap();
            }
        }
        self.queue.dispatch_pending(&mut self.state).unwrap()
    }

    pub fn done(&self) -> bool {
        self.state.done
    }

    /// How it hangs, if it has just begun to: for good, or for a `NAP`. Until that is over
    /// nobody may have it `hear` anything.
    pub fn stuck(&mut self) -> Option<Closing> {
        self.state.stuck.take()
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

    /// Ask for the whole screen.
    fn fill(&self) {
        let window = self.window().toplevel.as_ref();
        window.unwrap().set_fullscreen(None);
    }

    fn open(&mut self, handle: &QueueHandle<State>, part: Part, size: (i32, i32)) {
        let surface = self.compositor.create_surface(handle, ());
        let xdg = self.shell.get_xdg_surface(&surface, handle, ());
        let toplevel = xdg.get_toplevel(handle, ());
        toplevel.set_title(format!("{part:?}"));
        toplevel.set_app_id(self.id.clone());
        if part == Part::Dialog {
            toplevel.set_parent(self.window().toplevel.as_ref());
        }
        self.show(handle, part, (surface, xdg), (Some(toplevel), None), size);
    }

    fn show(
        &mut self,
        handle: &QueueHandle<State>,
        part: Part,
        (surface, xdg): (WlSurface, XdgSurface),
        (toplevel, popup): (Option<XdgToplevel>, Option<XdgPopup>),
        size: (i32, i32),
    ) {
        let viewport = self.viewporter.get_viewport(&surface, handle, ());
        let fraction = self.fractions.get_fractional_scale(&surface, handle, ());
        surface.commit();
        self.shown.push(Shown {
            part,
            surface,
            xdg,
            toplevel,
            popup,
            size,
            viewport,
            fraction,
            scale: 120,
            ready: false,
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
        self.show(
            handle,
            Part::Menu,
            (surface, xdg),
            (None, Some(popup)),
            size,
        );
    }

    /// Draw this one, if it is time to.
    fn draw(&self, handle: &QueueHandle<State>, shown: &Shown) {
        if self.hidden || !shown.ready {
            return;
        }
        let colour = match shown.part {
            Part::Window => self.colour,
            Part::Dialog | Part::Prompt => RED,
            Part::Menu | Part::Another => GREEN,
        };
        let stripes = self.stripes && shown.part == Part::Window;
        let pixels = |units: i32| (units * shown.scale as i32 + 60) / 120;
        let (w, h) = (pixels(shown.size.0), pixels(shown.size.1));
        let pixel = |x: i32| match stripes && x % 2 == 0 {
            true => RED.to_le_bytes(),
            false => colour.to_le_bytes(),
        };
        let row: Vec<u8> = (0..w).flat_map(pixel).collect();
        let pixels = row.repeat(h as usize);
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&pixels).unwrap();
        let (fd, size) = (file.as_fd(), pixels.len() as i32);
        let pool = self.shm.create_pool(fd, size, handle, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, handle, ());
        pool.destroy();
        shown.viewport.set_destination(shown.size.0, shown.size.1);
        shown.surface.attach(Some(&buffer), 0, 0);
        shown.surface.damage_buffer(0, 0, w, h);
        if self.frames.is_some() && shown.part == Part::Window {
            shown.surface.frame(handle, ());
        }
        shown.surface.commit();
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
            shown.fraction.destroy();
            shown.viewport.destroy();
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
        if let Some(i) = state.shown.iter().position(|s| s.xdg == *xdg) {
            state.shown[i].ready = true;
            state.draw(handle, &state.shown[i]);
        }
    }
}

impl Dispatch<WpFractionalScaleV1, ()> for State {
    fn event(
        state: &mut State,
        fraction: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<State>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event
            && let Some(i) = state.shown.iter().position(|s| s.fraction == *fraction)
            && state.shown[i].scale != scale
        {
            state.shown[i].scale = scale;
            if state.shown[i].part == Part::Window
                && let Some(orders) = &mut state.orders
            {
                writeln!(orders, "scale {}", f64::from(scale) / 120.0).unwrap();
            }
            state.draw(handle, &state.shown[i]);
        }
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
        _: &Connection,
        handle: &QueueHandle<State>,
    ) {
        let mut all = state.shown.iter_mut();
        let Some(shown) = all.find(|s| s.toplevel.as_ref() == Some(toplevel)) else {
            return;
        };
        match event {
            // It may choose, as dialogs do.
            xdg_toplevel::Event::Configure {
                width: 0,
                height: 0,
                ..
            } if shown.part == Part::Prompt => shown.size = (300, 200),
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
                if let Some(orders) = state.orders.as_mut().filter(|_| part == Part::Window) {
                    writeln!(orders, "{width}x{height}").unwrap();
                }
            }
            xdg_toplevel::Event::Close => {
                let part = shown.part;
                state.say(format!("asked to close {part:?}"));
                if state.closing == Closing::Stays {
                    return;
                }
                if matches!(state.closing, Closing::Naps | Closing::Hangs) {
                    state.stuck = Some(state.closing);
                    return;
                }
                if state.closing == Closing::Lingers && part == Part::Window {
                    return state.close(part);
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
            wl_keyboard::Event::Enter { surface, keys, .. } => {
                state.keys_on = Some(surface);
                if !keys.is_empty() {
                    state.say(format!("held {keys:?}"));
                }
            }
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
                    (Some(Part::Window), KEY_F) => state.fill(),
                    (Some(Part::Window), KEY_G) => {
                        state.window().toplevel.as_ref().unwrap().unset_fullscreen();
                    }
                    (Some(Part::Window), KEY_R) => {
                        state.colour = RED;
                        state.draw(handle, state.window());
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
                    (Some(Part::Prompt), KEY_D) => state.done = true,
                    (Some(Part::Window), KEY_X) => {
                        let surface = &state.window().surface;
                        state.exporter.export_toplevel(surface, handle, ());
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<ZxdgExportedV2, ()> for State {
    fn event(
        state: &mut State,
        _: &ZxdgExportedV2,
        event: zxdg_exported_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let zxdg_exported_v2::Event::Handle { handle } = event {
            let path = state.handle.as_ref().unwrap();
            // At once, as somebody waits for it.
            let draft = path.with_extension("draft");
            fs::write(&draft, handle).unwrap();
            fs::rename(draft, path).unwrap();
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
delegate_noop!(State: ignore WpFractionalScaleManagerV1);
delegate_noop!(State: ignore WpViewporter);
delegate_noop!(State: ignore WpViewport);
delegate_noop!(State: ignore ZwpIdleInhibitManagerV1);
delegate_noop!(State: ignore ZwpIdleInhibitorV1);
delegate_noop!(State: ignore ZxdgExporterV2);
delegate_noop!(State: ignore ZxdgImporterV2);
delegate_noop!(State: ignore ZxdgImportedV2);
