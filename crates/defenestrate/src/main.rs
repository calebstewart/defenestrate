//! Defenestrate: a toy desktop you walk around in.

mod antenna;
mod app;
mod backend;
mod battery;
mod beeper;
mod boom;
mod buds;
mod bus;
mod clerk;
mod clipboard;
mod clock;
mod coffee;
mod cues;
mod desk;
mod disk;
mod displays;
mod doze;
mod files;
mod film;
mod fullscreen;
mod guard;
mod gun;
mod hands;
mod home;
mod input;
mod keepsakes;
mod kept;
mod ladder;
mod lamps;
mod launcher;
mod lens;
mod lift;
#[cfg(test)]
#[path = "../tests/little_app/mod.rs"]
#[allow(
    dead_code,
    clippy::disallowed_methods,
    reason = "the tests of the whole program have it do more, and by real time"
)]
mod little_app;
mod lock;
mod log;
mod luggage;
mod map;
mod matches;
mod microphone;
mod notify;
mod parcels;
mod power;
mod prompts;
mod properties;
mod pulse;
mod rack;
mod render;
mod roof;
mod servers;
mod shutdown;
mod sound;
#[cfg(test)]
mod stage;
mod tablet;
mod ticks;
mod timedate;
mod trash;
mod tuner;
mod volume;
mod walkman;
mod wayland;
mod windows;
mod x11;

use anyhow::{Context, Result, bail};
use app::App;
use backend::{
    tty::{
        Scale, Wishes,
        userbus::{self, Broom, Claim, DESKTOP},
    },
    window::Monitors,
};
use buds::Buds;
use bus::Which;
use clap::Parser;
use clerk::Clerk;
use clock::Clock;
use coffee::Coffee;
use cues::Cues;
use defenestrate_world::{
    battery::Charge, board::Board, camera::Camera, carry::Arms, focus::Focus, hands::Hands,
    hop::Hop, monitor::Monitor, night::Nights, room::Room, scan::scan, walkman::Level,
};
use disk::trash::Mounts;
use doze::{After, Doze};
use film::Tapes;
use glam::Vec2;
use input::{Held, ReleaseKey};
use lamps::Lamps;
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
use sound::{Sounds, Yells};
use std::{
    env,
    path::{Path, PathBuf},
    rc::Rc,
    str::FromStr,
    sync::Arc,
    time::Duration,
};
use tracing_subscriber::{filter::filter_fn, layer::SubscriberExt, util::SubscriberInitExt};
use volume::Volume;
use x11::X11;

const NESTED: &str =
    "there is a desktop here already; log in on another terminal, with Ctrl+Alt+F3";

/// How long you can do nothing before you nod off.
const SLEEP_AFTER: Duration = Duration::from_secs(5 * 60);
/// And from then until a computer on battery is suspended.
const SUSPEND_AFTER: Duration = Duration::from_secs(15 * 60);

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
/// Tap Right Ctrl to stop typing, and again to get the mouse back. In a session of
/// its own it is Super. T opens a
/// terminal. Right-click uses what you hold: the portal gun opens a way home.
/// Tab looks in your bag, where new windows go and the Rolodex opens every other
/// app. E takes out the newest window, and hangs up what you hold. R reads the
/// beeper on your belt, where notifications come in. V lifts the Walkman beside it,
/// which is how loud the computer is. The keyboard's volume keys work too.
/// While an app listens to your microphone, a boom mic hangs in view. M, a click on it or
/// the keyboard's microphone key mutes.
/// The ear buds in your bag stop the background sound.
/// Coffee from the thermos in there keeps you from nodding off for an hour.
///
/// In a session, when something needs your password to change the system, Pam from the front
/// office holds out a slip for you to sign. P brings it up, and Super+P anywhere. An app can
/// draw something that looks like it, but never gets that key.
///
/// Click the clock on the wall from near by to climb up to it. Pull its plug and turn
/// its hands, and its red middle sets the computer's time. Only a session of its own can.
///
/// By night the lamps are on, and their warm light falls on apps too. Click the cord
/// under the lamp for white light, and so for true colours.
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
    /// [default: super in a session, or right-ctrl, as a desktop may want super]
    #[arg(long, value_enum)]
    release_key: Option<ReleaseKey>,

    /// The D-Bus session bus for apps in here
    /// [default: user in a session, none if headless, or own]
    #[arg(long, value_enum, value_name = "WHICH")]
    bus: Option<Which>,

    /// The X server for apps that need X11, which takes xwayland-satellite. It starts
    /// with the first of them [default: own, or none if headless]
    #[arg(long, value_enum, value_name = "WHICH")]
    x11: Option<x11::Which>,

    /// How long you can do nothing before you nod off, which locks: 90s, 5m, 1h or
    /// never [default: 5m, or never if headless]
    #[arg(long, value_name = "TIME")]
    sleep_after: Option<After>,

    /// How long after you nodded off a session suspends the computer, if it is on
    /// battery: 90s, 15m, 1h or never. Sleeping in the bed always does [default: 15m]
    #[arg(long, value_name = "TIME")]
    suspend_after: Option<After>,

    /// When it is night: from when to when, or never. It falls in the first hour and
    /// lifts in the last. With a desktop around this one whose own night light is
    /// on, never keeps the two from adding up
    #[arg(long, value_name = "HOURS", default_value = "18:00-07:00")]
    night: Nights,

    /// Keep the beeper from making a sound
    #[arg(long)]
    no_beep: bool,

    /// How many of a hundred things that fly out of a window hit somebody, who yells.
    /// With 100 all of them do, unless the last one is still yelling [default: 20,
    /// and nobody for 20 seconds after that, or 0 if headless]
    #[arg(
        long,
        value_name = "PERCENT",
        value_parser = clap::value_parser!(u8).range(..=100)
    )]
    yells: Option<u8>,

    /// Make no sound at all. The volume keys still work, for your apps
    #[arg(long)]
    no_sound: bool,

    /// Run as a session of its own, from a virtual terminal you logged in on, with
    /// no desktop around it. Ctrl+Alt+Backspace quits at once, and Ctrl+Alt+F1 to
    /// F12 show another terminal. While you are locked out only those do. Each run leaves a log in
    /// ~/.local/state/defenestrate
    #[arg(long, conflicts_with_all = ["headless", "monitors"])]
    session: bool,

    /// How many of a screen's pixels an app counts as one, in a session, for all
    /// displays or for one: 1.5 or DP-1=2 [default: what suits the size of each]
    #[arg(long, value_name = "[NAME=]SCALE", requires = "session")]
    scale: Vec<Scale>,

    /// The display to look through in a session, such as DP-1. The log has their names
    /// [default: the laptop's own, or else the first]
    #[arg(long, value_name = "NAME", requires = "session")]
    main_display: Option<String>,

    /// The login screen started this, so that nothing is left behind when it ends. From
    /// a terminal there is a shell, and the lock says so
    #[arg(long, requires = "session")]
    login_screen: bool,

    /// Who asks for your password when something wants to change the system, such as its
    /// time: own for a slip that you sign in here, none, or the command of another polkit
    /// agent, which runs for as long as the session
    #[arg(
        long,
        value_name = "own|none|COMMAND",
        default_value = "own",
        requires = "session"
    )]
    agent: Agent,

    /// Who asks for the keyring's passwords and those of your keys, for gnome-keyring, gcr's
    /// SSH agent and GnuPG: own for Pam, or none for whatever the bus starts, gcr-prompter
    #[arg(
        long,
        value_name = "own|none",
        default_value = "own",
        requires = "session"
    )]
    prompter: Prompter,

    /// Quit the session by itself after this long, such as 60s or 5m. For a first
    /// try on a computer
    #[arg(long, value_name = "TIME", requires = "session")]
    quit_after: Option<After>,

    /// Have a headless run lock for real, with this word as the password. It has nothing
    /// to do with yours
    #[arg(long, value_name = "WORD", requires = "headless")]
    password_is: Option<String>,

    /// Let a headless run have slips to sign, for which this word is the signature. It has
    /// nothing to do with yours
    #[arg(long, value_name = "WORD", requires = "headless")]
    signature: Option<String>,

    /// Let a headless run have a keyring that asks for passwords, of which this word is the
    /// right one. It has nothing to do with yours
    #[arg(long, value_name = "WORD", requires = "headless")]
    keyring: Option<String>,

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

    /// What time it is in a headless run, all the while: 2026-12-31 17:20
    /// [default: 2026-12-31 10:10]
    #[arg(long, value_parser = clock::moment, value_name = "DATE TIME", requires = "headless")]
    time: Option<jiff::civil::DateTime>,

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

    /// Have something stand in for the computer in a headless run, and write down
    /// here what it was told: off, sleep, or ready for it. Without this it all
    /// only pretends
    #[arg(long, value_name = "FILE", requires = "headless")]
    power_log: Option<PathBuf>,

    /// What moves the clock of a headless run: the computer's own, or only the steps.
    /// Then `wait 5000` takes no time, and nothing is drawn but screenshots. It goes by
    /// itself once the run starts another program, which would not keep up, but not with --cues
    #[arg(long, value_enum, default_value_t, requires = "headless")]
    clock: Moves,

    /// The programs that a headless run starts say when they are done, as the little app in
    /// the tests does. So the clock stands still for them. Any other program has to end
    #[arg(long, requires = "headless")]
    cues: bool,

    /// What a headless run makes its tapes with. `raw` keeps the pictures and the sounds as they
    /// are, and needs no other program, so the clock stands still for it
    #[arg(long, value_enum, default_value_t, requires = "headless")]
    tapes: Tapes,

    /// Have something stand in for what sets the computer's time in a headless run, and
    /// write down here what it was told: move by so many minutes, and sync on or off.
    /// Without this nothing can
    #[arg(long, value_name = "FILE", requires = "headless")]
    time_log: Option<PathBuf>,

    /// Give a headless run networks to find with the antenna on the roof. It only pretends. Each
    /// line of this file is one: its strength in percent, then known, password or account if it is
    /// any of those, and its name, as in "72 known password: Office". Every password is "balloons"
    #[arg(long, value_name = "FILE", requires = "headless")]
    sky: Option<PathBuf>,

    /// Give a headless run something to turn up, this loud in percent. It never
    /// touches the computer's own volume
    #[arg(long, value_name = "PERCENT", requires = "headless")]
    volume: Option<u32>,

    /// Give a headless run a microphone that apps can listen to. It never touches the
    /// computer's own
    #[arg(long, requires = "headless")]
    mic: bool,

    /// Give a headless run a battery that is this full, in percent. It never looks
    /// at the computer's own
    #[arg(
        long,
        value_name = "PERCENT",
        requires = "headless",
        value_parser = clap::value_parser!(u8).range(..=100)
    )]
    battery: Option<u8>,

    /// Give a headless run a server room with this many made-up units, or with those that a
    /// file lists: a line for each, such as `system cups.service running`. It never looks at
    /// the computer's own
    #[arg(long, value_name = "NUMBER|FILE", requires = "headless")]
    units: Option<String>,

    /// Where a headless run keeps whether your ear buds are in and the lamps are warm,
    /// for the next one. It never touches your own [default: nowhere]
    #[arg(long, value_name = "DIRECTORY", requires = "headless")]
    state: Option<PathBuf>,

    /// Save the last headless picture as a PNG
    #[arg(long, value_name = "FILE", requires = "headless")]
    screenshot: Option<PathBuf>,
}

/// Who asks for the keyring's passwords.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum Prompter {
    Own,
    None,
}

/// Who asks for your password on behalf of polkit.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Agent {
    Own,
    None,
    Command(Vec<String>),
}

impl FromStr for Agent {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Agent> {
        let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        Ok(
            match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
                [] => bail!("expected own, none or a command"),
                ["own"] => Agent::Own,
                ["none"] => Agent::None,
                _ => Agent::Command(words),
            },
        )
    }
}

/// What a headless run has to turn up.
fn pretend(percent: Option<u32>) -> Volume {
    Volume::Pretend(percent.map(|percent| volume::Output {
        name: "Speakers".into(),
        level: Level {
            percent,
            muted: false,
        },
    }))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum)]
enum Moves {
    #[default]
    Real,
    Steps,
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
    let (pixels, density) = text.split_once('@').unwrap_or((text, "1"));
    Ok((size(pixels)?, scale(density)?))
}

fn scale(text: &str) -> Result<f32> {
    let scale: f32 = text.parse()?;
    if !(0.5..=8.0).contains(&scale) {
        bail!("the scale must be from 0.5 to 8");
    }
    Ok(scale)
}

fn main() -> Result<()> {
    // Before the log and everything else that could keep a password.
    if env::args_os().skip(1).eq([backend::tty::pam::HELPER]) {
        std::process::exit(backend::tty::pam::help().into());
    }
    if env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == userbus::SWEEP)
    {
        return userbus::sweep();
    }
    let args = Args::try_parse();
    let session = match &args {
        Ok(args) => args.session,
        // A login screen shows no errors, so this one belongs in the log too.
        Err(error) => error.use_stderr() && env::args_os().any(|arg| arg == "--session"),
    };
    if !session {
        let args = args.unwrap_or_else(|error| error.exit());
        trace("warn,defenestrate=info", true);
        return run(args, None);
    }
    let nested = env::var_os("WAYLAND_DISPLAY").is_some();
    if nested && log::live() {
        // Typed in a terminal by mistake. The log is that of the running session.
        args.map_err(misread)?;
        bail!(NESTED);
    }
    // Before anything else that can fail.
    let log = log::Log::keep()?;
    // What there is to know about the screen, but nothing of what you type.
    trace(
        "warn,defenestrate=info,smithay=info,\
         smithay::backend::drm=debug,smithay::backend::session=debug",
        false,
    );
    tracing::info!("Defenestrate {}", env!("CARGO_PKG_VERSION"));
    let result = args.map_err(misread).and_then(|args| alone(args, &log));
    log.close(&result);
    if result.is_err() {
        std::process::exit(1);
    }
    Ok(())
}

/// What is wrong with the arguments, without the "error:" that we add ourselves.
fn misread(error: clap::Error) -> anyhow::Error {
    let text = error.to_string();
    anyhow::anyhow!(
        "{}",
        text.trim_start_matches("error: ").trim_end().to_owned()
    )
}

/// Run as a session of our own.
fn alone(args: Args, log: &log::Log) -> Result<()> {
    if env::var_os("WAYLAND_DISPLAY").is_some() {
        bail!(NESTED);
    }
    // Before the watchdog, which is a thread.
    // SAFETY: there are no other threads yet.
    unsafe {
        // Apps go by these, and so do the entries for the Rolodex.
        env::set_var("XDG_SESSION_TYPE", "wayland");
        env::set_var("XDG_CURRENT_DESKTOP", DESKTOP);
    }
    run(args, Some(log.watchdog()?))
}

/// Write down what happens, on standard error.
fn trace(usual: &str, colours: bool) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env();
    let mut lines = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);
    if !colours {
        // Else it goes by NO_COLOR.
        lines.set_ansi(false);
    }
    tracing_subscriber::registry()
        .with(filter.unwrap_or_else(|_| usual.into()))
        .with(filter_fn(tells_no_keys))
        .with(lines)
        .init();
}

/// Smithay can write down every key. A password is typed with those, so that stays
/// off whatever RUST_LOG says.
fn tells_no_keys(what: &tracing::Metadata) -> bool {
    !what.target().starts_with("smithay::input") || *what.level() <= tracing::Level::INFO
}

/// The key that takes the keyboard back.
fn release_key(args: &Args) -> ReleaseKey {
    let usual = if args.session {
        ReleaseKey::Super
    } else {
        ReleaseKey::RightCtrl
    };
    args.release_key.unwrap_or(usual)
}

/// Everything the arguments say about the world, and what sweeps up after a session.
fn set_up(args: &mut Args) -> Result<(Setup, Option<Broom>)> {
    let alone = args.bus.is_none_or(|bus| bus == Which::None)
        && args.x11.is_none_or(|x11| x11 == x11::Which::None);
    if args.clock == Moves::Steps && alone {
        // Before anything that remembers when it began.
        ticks::stop();
    }
    let walk_in = args.path.is_none();
    let path = match args.path.take() {
        Some(path) => path,
        None => env::home_dir().context("no home directory; name one to start in")?,
    };
    let listing = scan(&path).with_context(|| format!("opening {}", path.display()))?;
    let room = Room::new(&listing);
    let terminal = match find_terminal(args.terminal.take()) {
        Err(_) if args.no_terminal => Vec::new(),
        found => found?,
    };
    let opener = args.opener.split_whitespace().map(str::to_owned).collect();
    let usual = if args.headless {
        Which::None
    } else if args.session {
        Which::User
    } else {
        Which::Own
    };
    let mut bus = args.bus.unwrap_or(usual);
    if args.headless && bus == Which::User {
        bail!("a headless run stays away from your bus; use --bus own or none");
    }
    // Early, so that nothing we do can come before it.
    let broom = match args.session && bus == Which::User {
        true => Broom::start()
            .inspect_err(|error| {
                tracing::warn!("apps get a bus of their own: {error:#}");
                bus = Which::Own;
            })
            .ok(),
        false => None,
    };
    let usual = if args.headless {
        x11::Which::None
    } else {
        x11::Which::Own
    };
    let x11 = args.x11.unwrap_or(usual);
    let may_erase = !args.headless || args.mounts.is_some();
    let mounts = match args.mounts.take() {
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
    *sounds.yells.get_mut() = Yells::new(args.yells, args.headless);
    let after = match args.sleep_after {
        Some(After(after)) => after,
        None => (!args.headless).then_some(SLEEP_AFTER),
    };
    let suspend_after = match args.suspend_after {
        Some(After(after)) => after,
        None => Some(SUSPEND_AFTER),
    };
    let state = if args.headless {
        args.state.take()
    } else {
        log::state().ok()
    };
    let setup = Setup {
        mounts,
        may_erase,
        bus,
        x11,
        claim: None,
        // In a window, apps keep what they have. Elsewhere that is not for them.
        otherwise: match args.headless || args.session {
            true => Which::None,
            false => Which::User,
        },
        sounds,
        volume: args.headless.then(|| pretend(args.volume)),
        // Never the real one in there.
        mic: args.headless.then_some(if args.mic {
            microphone::Mood::Fine
        } else {
            microphone::Mood::Gone
        }),
        battery: if args.headless {
            battery::Source::Pretend(args.battery.map(|percent| Charge {
                percent,
                plugged: false,
            }))
        } else {
            battery::Source::Computer
        },
        buds: Buds::open(state.as_deref()),
        lamps: Lamps::open(args.night, state.as_deref()),
        doze: Doze::new(after, suspend_after),
        clock: if args.headless {
            Clock::standing(args.time)
        } else {
            Clock::real()
        },
        room,
        terminal,
        bare: args.no_terminal,
        opener,
        held: Held::new(release_key(args)),
        walk_in,
        tapes: args.tapes,
        cues: args.cues.then(Cues::open).transpose()?,
    };

    Ok((setup, broom))
}

/// A world without a display, and what stands in for the computer that it runs on.
fn rehearse(mut args: Args) -> Result<backend::headless::Stage> {
    let (setup, _) = set_up(&mut args)?;
    let renderer = backend::headless::open()?;
    let (pixels, scale) = args.display[0];
    let view = args.size.unwrap_or(pixels);
    let (events, mut app) = start(renderer, view, Monitor::new(pixels, scale), setup)?;
    for (view, scale) in &args.display[1..] {
        app.plug(*view, *scale);
    }
    let units = match &args.units {
        Some(units) => Some(app.make_up(&events.handle(), servers::listed(units)?)?),
        None => None,
    };
    let computer = match args.power_log {
        Some(log) => Some(backend::headless::stand_in(&events, &mut app, &log)?),
        None => None,
    };
    let keeper = match args.password_is {
        Some(word) => Some(backend::headless::lock_with(&events, &mut app, word)?),
        None => None,
    };
    let timekeeper = match args.time_log {
        Some(log) => Some(backend::headless::time_with(&events, &mut app, &log)?),
        None => None,
    };
    let airwaves = match args.sky {
        Some(sky) => Some(backend::headless::tune_with(&events, &mut app, &sky)?),
        None => None,
    };
    let office = match args.signature {
        Some(word) => Some(backend::headless::sign_with(&events, &mut app, word)?),
        None => None,
    };
    let keyring = match args.keyring {
        Some(word) => Some(backend::headless::keyring_with(&events, &mut app, word)?),
        None => None,
    };
    let cast = backend::headless::Cast {
        computer,
        units,
        keeper,
        timekeeper,
        airwaves,
        office,
        keyring,
    };
    Ok(backend::headless::Stage::new(events, app, cast))
}

/// A watchdog comes with a session of our own.
fn run(mut args: Args, session: Option<log::Watchdog>) -> Result<()> {
    if args.headless {
        let mut steps = backend::headless::parse(&args.steps)?;
        let last = args.screenshot.take();
        steps.extend(last.map(backend::headless::Step::Screenshot));
        return backend::headless::run(rehearse(args)?, &steps);
    }
    let release_key = release_key(&args);
    let (mut setup, broom) = set_up(&mut args)?;
    if let Some(watchdog) = session {
        let quit_after = args.quit_after.and_then(|After(after)| after);
        let wishes = Wishes {
            scales: args.scale,
            main: args.main_display,
        };
        let (mut host, renderer) = backend::tty::open(watchdog, wishes, quit_after)?;
        let (view, monitor) = host.view().context("no display is connected")?;
        setup.claim = broom.map(|broom| host.claim(broom));
        let (events, mut app) = start(renderer, view, monitor, setup)?;
        // Nothing else has a computer to give.
        app.empower(&events.handle(), |news| host.machine(news))?;
        // Nor anybody who knows your password.
        app.arm(&events.handle(), !args.login_screen, |answers| {
            host.checker(answers)
        })?;
        app.keep_time(&events.handle(), |news| host.timekeeper(news))?;
        app.tune(&events.handle(), |news| host.tuner(news))?;
        let yours = app.belt.users_bus().map(ToOwned::to_owned);
        app.mind_units(&events.handle(), |news| host.units(yours, news))?;
        let asking = match args.agent {
            Agent::Own => app.open_office(&events.handle(), |news| host.office(news)),
            Agent::None => Ok(()),
            Agent::Command(words) => host.ask_with(words, &app),
        };
        if let Err(error) = asking {
            tracing::warn!("nothing asks for your password: {error:#}");
            app.notice("Nothing can ask for your password here. The log says why");
        }
        // Only on your bus, which the keyring is on.
        if let (Prompter::Own, Some(bus)) = (args.prompter, app.belt.users_bus()) {
            let bus = bus.to_owned();
            let prompting = app.open_office(&events.handle(), |news| host.prompter(bus, news));
            if let Err(error) = prompting {
                tracing::warn!("gcr-prompter asks for the keyring's passwords: {error:#}");
            }
        }
        backend::tty::run(events, host, &mut app)
    } else {
        let (mut host, winit, renderer) = backend::window::open(release_key.name())?;
        let monitor = host.monitor();
        let (events, mut app) = start(renderer, host.size(), monitor, setup)?;
        host.stand_in(&winit, &mut app, args.monitors)?;
        // The computer's own are only for a session.
        let made_up = app.make_up(&events.handle(), servers::made_up(servers::FEW))?;
        made_up.have_them_talk();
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
    x11: x11::Which,
    /// Only a session has one.
    claim: Option<Claim>,
    /// What apps get if we cannot make a bus for them.
    otherwise: Which,
    sounds: Sounds,
    /// None for the computer's own.
    volume: Option<Volume>,
    /// The same for the microphone: what one that only pretends is like.
    mic: Option<microphone::Mood>,
    battery: battery::Source,
    doze: Doze,
    buds: Buds,
    lamps: Lamps,
    clock: Clock,
    cues: Option<Cues>,
    tapes: Tapes,
}

/// Start listening for apps, hang the first terminal, and open the room.
fn start(
    mut renderer: GlowRenderer,
    view: (i32, i32),
    monitor: Monitor,
    setup: Setup,
) -> Result<(EventLoop<'static, App>, App)> {
    disk::clear_names();
    let events: EventLoop<App> = EventLoop::try_new()?;
    let display: Display<App> = Display::new()?;
    let handle = display.handle();

    let socket = ListeningSocketSource::new_auto().context("opening a socket for apps")?;
    let socket_name = socket.socket_name().to_owned();
    let insert = |e: String| anyhow::anyhow!("event loop: {e}");
    events
        .handle()
        .insert_source(socket, |stream, _, app| {
            let state = Arc::new(wayland::ClientState::new(&app.clipboard.gone));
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
    let optics = lens::Optics::new(events.handle(), setup.tapes)?;
    let socket = socket_name.to_string_lossy();
    let line = beeper::Line::open(
        setup.bus,
        setup.claim,
        setup.otherwise,
        &socket,
        &events.handle(),
    )?;
    let belt = beeper::Belt::new(line, events.handle());
    let x11 = X11::open(setup.x11, &socket_name, events.handle())?;
    let walkman = walkman::Walkman::new(setup.volume, events.handle())?;
    let boom = boom::Boom::new(setup.mic, events.handle())?;
    let clipboard = clipboard::Clipboard::new(&events.handle())?;
    let room = setup.room;

    let mut app = App {
        display: handle,
        events: events.handle(),
        protocols,
        seat,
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
        fullscreen: fullscreen::Fullscreen::default(),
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
        map: map::Map::default(),
        clipboard,
        servers: servers::Servers::default(),
        luggage: luggage::Luggage::default(),
        parcels,
        keepsakes: keepsakes::Keepsakes::default(),
        optics,
        buds: setup.buds,
        coffee: Coffee::new(),
        matches: matches::Matches::default(),
        lamps: setup.lamps,
        ladder: ladder::Ladder::default(),
        hatch: roof::Hatch::default(),
        mast: antenna::Mast::default(),
        trash,
        belt,
        x11,
        walkman,
        boom,
        battery: battery::Battery::default(),
        clerk: Clerk::default(),
        flights: Vec::new(),
        gate: None,
        bolt: None,
        kick: 0.0,
        rest: home::Rest::default(),
        doze: setup.doze,
        clock: setup.clock,
        bedroom: doze::Bedroom::new(),
        porch: lock::Porch::default(),
        guard: guard::Guard::default(),
        plain: false,
        shutdown: shutdown::Shutdown::default(),
        power: power::Power::default(),
        quit: false,
        terminal: setup.terminal,
        opener: setup.opener,
        socket: socket_name,
        #[cfg(test)]
        understudy: None,
        cues: setup.cues.map(Rc::new),
        children: Vec::new(),
        started: ticks::now(),
        last_frame: ticks::now(),
        stale: true,
        free_mouse: false,
    };
    app.announce_output();
    match setup.battery {
        battery::Source::Computer => battery::watch(&events.handle())?,
        battery::Source::Pretend(charge) => app.battery_is(charge),
    }
    let id = room.id.clone();
    app.enter(room, &id)?;
    if let Some(home) = app.room.home.as_ref().filter(|_| setup.walk_in) {
        app.camera = home.at_front_door();
    }
    if let Some(text) = app.belt.about_bus() {
        app.notice_for(text, Duration::from_secs(8));
    }
    if !setup.bare {
        app.luggage.first = app.open_terminal().map(luggage::Program::new);
    }
    Ok((events, app))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io,
        sync::{Mutex, PoisonError},
    };

    #[derive(Clone, Default)]
    struct Written(Arc<Mutex<Vec<u8>>>);

    impl io::Write for Written {
        fn write(&mut self, text: &[u8]) -> io::Result<usize> {
            let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            all.write(text)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn no_log_has_your_keys() {
        let written = Written::default();
        let writer = written.clone();
        let everything = tracing_subscriber::registry()
            .with(tracing_subscriber::EnvFilter::new(
                "trace,smithay::input::keyboard=trace",
            ))
            .with(filter_fn(tells_no_keys))
            .with(tracing_subscriber::fmt::layer().with_writer(move || writer.clone()));
        tracing::subscriber::with_default(everything, || {
            tracing::trace!(target: "smithay::input::keyboard", sym = "h", "Calling input filter");
            tracing::debug!(target: "smithay::input::keyboard", "debug");
            tracing::info!(target: "smithay::input::keyboard", "Loaded Keymap");
            tracing::trace!("anything else");
        });
        let text = String::from_utf8(written.0.lock().unwrap().clone()).unwrap();
        assert!(text.contains("Loaded Keymap") && text.contains("anything else"));
        assert!(
            !text.contains("Calling") && !text.contains("debug"),
            "{text}"
        );
    }
}
