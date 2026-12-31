//! Defenestrate: a toy desktop you walk around in.

mod app;
mod backend;
mod beeper;
mod bus;
mod desk;
mod disk;
mod displays;
mod doze;
mod files;
mod film;
mod gun;
mod hands;
mod home;
mod input;
mod keepsakes;
mod launcher;
mod lens;
mod lift;
mod lock;
mod luggage;
mod notify;
mod parcels;
mod properties;
mod rack;
mod render;
mod shutdown;
mod sound;
mod tablet;
mod trash;
mod wayland;
mod windows;

use anyhow::{Context, Result, bail};
use app::App;
use backend::window::Monitors;
use bus::Which;
use clap::Parser;
use defenestrate_world::{
    board::Board, camera::Camera, carry::Arms, focus::Focus, hands::Hands, hop::Hop,
    monitor::Monitor, room::Room, scan::scan,
};
use disk::trash::Mounts;
use doze::{After, Doze};
use glam::Vec2;
use input::{Held, ReleaseKey};
use smithay::{
    backend::renderer::glow::GlowRenderer,
    desktop::PopupManager,
    output::{Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::{EventLoop, Interest, Mode, PostAction, generic::Generic},
        wayland_server::Display,
    },
    wayland::socket::ListeningSocketSource,
};
use sound::Sounds;
use std::{
    env,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

/// How long you can do nothing before you nod off.
const SLEEP_AFTER: Duration = Duration::from_secs(5 * 60);

/// A toy desktop you walk around in. Directories are rooms, and apps are
/// windows on the wall.
///
/// Walk with WASD, run with Shift, and look with the mouse. Walk into a door
/// or portal, or click it, to go through. Click the cabinet for the files.
///
/// Right-click an open folder to take its file with you. Click another room's
/// cabinet to move it there, the trash can to throw it away, or the copier to
/// hold a copy instead. Right-click returns it.
///
/// Click the trash can to go through what is in it. E picks it up. Click the
/// window with it to empty it for good.
///
/// Click a window to type in it, or Shift+click to type from where you stand.
/// Tap Right Ctrl to stop typing, and again to get the mouse back. T opens a
/// terminal. Right-click uses what you hold: the portal gun opens a way home.
/// Tab looks in your bag, where new windows go and the Rolodex opens every other
/// app. E takes out the newest window, and hangs up what you hold. R reads the
/// beeper on your belt, where notifications come in.
///
/// A camera and a camcorder stand on the dresser at home. Click one to take it.
/// Right-click raises and lowers it, and a click takes a picture, or starts and
/// stops a tape. Click a cabinet with the photo or the tape to save it there, or
/// the window to throw it out. What you do not save is gone when you log out.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// The directory to start in [default: your home directory]
    path: Option<PathBuf>,

    /// The terminal to open [default: $TERMINAL, or alacritty, or foot]
    #[arg(long, value_name = "COMMAND")]
    terminal: Option<String>,

    /// Start without a terminal on the wall
    #[arg(long)]
    no_terminal: bool,

    /// The command that opens a file, given its path
    #[arg(long, value_name = "COMMAND", default_value = "xdg-open")]
    opener: String,

    /// The key that takes the keyboard back from a window when tapped
    #[arg(long, value_enum, default_value = "right-ctrl")]
    release_key: ReleaseKey,

    /// The D-Bus session bus for apps in here. Only on their own do notifications
    /// come to the beeper [default: own, or none if headless]
    #[arg(long, value_enum, value_name = "WHICH")]
    bus: Option<Which>,

    /// How long you can do nothing before you nod off, which locks: 90s, 5m, 1h or
    /// never [default: 5m, or never if headless]
    #[arg(long, value_name = "TIME")]
    sleep_after: Option<After>,

    /// Keep the beeper from making a sound
    #[arg(long)]
    no_beep: bool,

    /// Make no sound at all
    #[arg(long)]
    no_sound: bool,

    /// Run without a display, as --do says
    #[arg(long)]
    headless: bool,

    /// The size of the headless picture [default: that of the display]
    #[arg(long, value_parser = size, value_name = "WIDTHxHEIGHT", requires = "headless")]
    size: Option<(i32, i32)>,

    /// How many displays there are: the one you look through, and windows that
    /// stand in for the others, each with a monitor on the desk at home. `all`
    /// fills every other monitor of the desktop around this one
    #[arg(
        long,
        value_name = "NUMBER|all",
        default_value = "1",
        conflicts_with = "headless"
    )]
    monitors: Monitors,

    /// The display a headless run pretends to be on, which windows get their size
    /// from: its pixels, and how many of them an app counts as one. Any more have
    /// a monitor each on the desk at home
    #[arg(
        long,
        value_parser = display,
        value_name = "WIDTHxHEIGHT[@SCALE]",
        default_value = "1920x1080@1",
        requires = "headless"
    )]
    display: Vec<((i32, i32), f32)>,

    /// What to do when headless, e.g. "windows 1; click; type ls; key enter"
    #[arg(
        long = "do",
        value_name = "STEPS",
        requires = "headless",
        default_value = ""
    )]
    steps: String,

    /// Disks that may have a trash of their own, one topmost directory a line. A
    /// headless run without this looks on none, and deletes nothing for good
    #[arg(long, value_name = "FILE", requires = "headless")]
    mounts: Option<PathBuf>,

    /// Write down every sound a headless run would have made: the seconds since it
    /// began, its name, and how loud it is, up to 1
    #[arg(long, value_name = "FILE", requires = "headless")]
    sound_log: Option<PathBuf>,

    /// Save the last headless picture as a PNG
    #[arg(long, value_name = "FILE", requires = "headless")]
    screenshot: Option<PathBuf>,
}

fn size(text: &str) -> Result<(i32, i32)> {
    let (w, h) = text.split_once('x').context("expected WIDTHxHEIGHT")?;
    let (w, h) = (w.parse()?, h.parse()?);
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) {
        bail!("each side must be from 1 to 8192");
    }
    Ok((w, h))
}

fn display(text: &str) -> Result<((i32, i32), f32)> {
    let (pixels, scale) = text.split_once('@').unwrap_or((text, "1"));
    let scale: f32 = scale.parse()?;
    if !(0.5..=8.0).contains(&scale) {
        bail!("the scale must be from 0.5 to 8");
    }
    Ok((size(pixels)?, scale))
}

fn main() -> Result<()> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "warn,defenestrate=info".into());
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();

    let walk_in = args.path.is_none();
    let path = match args.path {
        Some(path) => path,
        None => env::home_dir().context("no home directory; name one to start in")?,
    };
    let listing = scan(&path).with_context(|| format!("opening {}", path.display()))?;
    let room = Room::new(&listing);
    let terminal = match find_terminal(args.terminal) {
        Err(_) if args.no_terminal => Vec::new(),
        found => found?,
    };
    let opener = args.opener.split_whitespace().map(str::to_owned).collect();
    let usual = if args.headless {
        Which::None
    } else {
        Which::Own
    };
    let may_erase = !args.headless || args.mounts.is_some();
    let mounts = match args.mounts {
        Some(file) => {
            let list = std::fs::read_to_string(&file);
            let list = list.with_context(|| format!("reading {}", file.display()))?;
            Mounts::Only(list.lines().map(PathBuf::from).collect())
        }
        None if args.headless => Mounts::Only(Vec::new()),
        None => Mounts::System,
    };
    let heard = !args.no_sound && !args.headless;
    let mut sounds = Sounds::new(heard, !args.no_beep, args.sound_log.as_deref())?;
    sounds.silent = args.no_sound;
    let after = match args.sleep_after {
        Some(After(after)) => after,
        None => (!args.headless).then_some(SLEEP_AFTER),
    };
    let setup = Setup {
        mounts,
        may_erase,
        bus: args.bus.unwrap_or(usual),
        sounds,
        doze: Doze::new(after, args.headless),
        room,
        terminal,
        bare: args.no_terminal,
        opener,
        held: Held::new(args.release_key),
        walk_in,
    };

    if args.headless {
        let mut steps = backend::headless::parse(&args.steps)?;
        steps.extend(args.screenshot.map(backend::headless::Step::Screenshot));
        let renderer = backend::headless::open()?;
        let (pixels, scale) = args.display[0];
        let view = args.size.unwrap_or(pixels);
        let (events, mut app) = start(renderer, view, Monitor::new(pixels, scale), setup)?;
        for (view, scale) in &args.display[1..] {
            app.plug(*view, *scale);
        }
        backend::headless::run(events, &mut app, &steps)
    } else {
        let (mut host, winit, renderer) = backend::window::open(args.release_key.name())?;
        let monitor = host.monitor();
        let (events, mut app) = start(renderer, host.size(), monitor, setup)?;
        host.stand_in(&winit, &mut app, args.monitors)?;
        backend::window::run(host, winit, events, &mut app)
    }
}

fn on_path(program: &str) -> bool {
    let paths = env::var_os("PATH").unwrap_or_default();
    program.contains('/') && Path::new(program).exists()
        || env::split_paths(&paths).any(|dir| dir.join(program).is_file())
}

fn find_terminal(asked: Option<String>) -> Result<Vec<String>> {
    let words = |command: String| command.split_whitespace().map(str::to_owned).collect();
    if let Some(command) = asked {
        let words: Vec<String> = words(command);
        match words.first() {
            Some(program) if on_path(program) => return Ok(words),
            Some(program) => bail!("no terminal called {program}"),
            None => bail!("--terminal is empty; did you mean --no-terminal?"),
        }
    }
    let candidates = env::var("TERMINAL").into_iter();
    candidates
        .chain(["alacritty".to_owned(), "foot".to_owned()])
        .map(words)
        .find(|words: &Vec<String>| words.first().is_some_and(|p| on_path(p)))
        .context("found no terminal; name one with --terminal, or use --no-terminal")
}

struct Setup {
    mounts: Mounts,
    /// Whether anything may be deleted from the trash.
    may_erase: bool,
    room: Room,
    terminal: Vec<String>,
    /// Leave out the first terminal.
    bare: bool,
    opener: Vec<String>,
    held: Held,
    /// Start at the front door rather than in the room.
    walk_in: bool,
    bus: Which,
    sounds: Sounds,
    doze: Doze,
}

/// Start listening for apps, hang the first terminal, and open the room.
fn start(
    mut renderer: GlowRenderer,
    view: (i32, i32),
    monitor: Monitor,
    setup: Setup,
) -> Result<(EventLoop<'static, App>, App)> {
    let events: EventLoop<App> = EventLoop::try_new()?;
    let display: Display<App> = Display::new()?;
    let handle = display.handle();

    let socket = ListeningSocketSource::new_auto().context("opening a socket for apps")?;
    let socket_name = socket.socket_name().to_owned();
    let insert = |e: String| anyhow::anyhow!("event loop: {e}");
    events
        .handle()
        .insert_source(socket, |stream, _, app| {
            let state = Arc::new(wayland::ClientState::default());
            if let Err(error) = app.display.insert_client(stream, state) {
                tracing::warn!("an app could not connect: {error}");
            }
        })
        .map_err(|e| insert(e.to_string()))?;
    events
        .handle()
        .insert_source(
            Generic::new(display, Interest::READ, Mode::Level),
            |_, display, app| {
                // SAFETY: the display is not dropped or replaced.
                unsafe { display.get_mut().dispatch_clients(app)? };
                Ok(PostAction::Continue)
            },
        )
        .map_err(|e| insert(e.to_string()))?;

    let mut protocols = wayland::Protocols::new(&handle, &renderer);
    let mut seat = protocols.seat.new_wl_seat(&handle, "defenestrate");
    let keyboard = seat
        .add_keyboard(Default::default(), 300, 30)
        .context("loading the keyboard layout")?;
    let pointer = seat.add_pointer();
    let output = Output::new(
        "defenestrate".into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::None,
            make: "Defenestrate".into(),
            model: "World".into(),
        },
    );
    output.create_global::<App>(&handle);

    let gl = renderer.with_context(Arc::clone)?;
    let scene = render::Scene::new(&gl)?;
    let watch = files::Watch::new(events.handle()).context("watching for changes")?;
    let parcels = parcels::Parcels::new(events.handle(), setup.may_erase)?;
    let trash = trash::Trash::new(events.handle(), setup.mounts)?;
    let optics = lens::Optics::new(events.handle())?;
    let line = beeper::Line::open(setup.bus, &events.handle())?;
    let belt = beeper::Belt::new(line, events.handle());
    let room = setup.room;

    let mut app = App {
        display: handle,
        protocols,
        keyboard,
        pointer,
        output,
        renderer,
        scene,
        view,
        scale: monitor.density(Vec2::new(view.0 as f32, view.1 as f32)),
        monitor,
        moving: None,
        resized: None,
        camera: Camera::entering(&room),
        room: room.clone(),
        trip: None,
        watch,
        drawer: 0,
        board: Board::default(),
        holding: None,
        refused: None,
        left: None,
        news: None,
        guns: Vec::new(),
        notice: None,
        focus: Focus::default(),
        hop: Hop::default(),
        sounds: setup.sounds,
        cursor: Vec2::ZERO,
        held: setup.held,
        windows: Vec::new(),
        next_id: 0,
        popups: PopupManager::default(),
        menu: None,
        arms: Arms::default(),
        hands: Hands::default(),
        bag: None,
        tosses: 0,
        tablet: tablet::Tablet::default(),
        displays: displays::Displays::default(),
        launcher: launcher::Launcher::default(),
        luggage: luggage::Luggage::default(),
        parcels,
        keepsakes: keepsakes::Keepsakes::default(),
        optics,
        trash,
        belt,
        flights: Vec::new(),
        gate: None,
        bolt: None,
        kick: 0.0,
        rest: home::Rest::default(),
        doze: setup.doze,
        bedroom: doze::Bedroom::new(),
        porch: lock::Porch::default(),
        shutdown: shutdown::Shutdown::default(),
        quit: false,
        terminal: setup.terminal,
        opener: setup.opener,
        socket: socket_name,
        children: Vec::new(),
        started: Instant::now(),
        last_frame: Instant::now(),
        stale: true,
        free_mouse: false,
    };
    app.announce_output();
    let id = room.id.clone();
    app.enter(room, &id)?;
    if let Some(home) = app.room.home.as_ref().filter(|_| setup.walk_in) {
        app.camera = home.at_front_door();
    }
    if !setup.bare {
        app.luggage.first = app.open_terminal().map(luggage::Program::new);
    }
    Ok((events, app))
}
