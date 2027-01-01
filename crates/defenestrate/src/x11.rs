//! An X server for the apps in here that need one. xwayland-satellite runs it and
//! shows us each X11 window as an ordinary Wayland one. It starts when the first
//! app connects.
//!
//! All those windows come from the satellite's process. Which app one really
//! belongs to only the X server knows, so we ask that, on a connection of our own.
//!
//! What runs all that only knows a `Host`, which has little to do with a world. So the tests in
//! `satellite.rs` see whether the real one does what we rely on, and those in `stage/x11.rs` what the
//! world makes of it.

#[cfg(test)]
mod satellite;

use crate::{
    app::{App, Id},
    launcher::{app_id, descends},
    luggage::Place,
    on_path, ticks,
    windows::{AppWindow, Spot},
};
use anyhow::{Context, Result, anyhow, bail};
use rustix::{
    io::{Errno, FdFlags, fcntl_setfd},
    process::{
        Pid, PidfdFlags, Signal, getuid, kill_process, pidfd_open, set_parent_process_death_signal,
        test_kill_process,
    },
};
use smithay::reexports::calloop::{
    Interest, LoopHandle, Mode, PostAction, RegistrationToken,
    channel::{self, Event, Sender},
    generic::Generic,
};
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    fs::{self, DirBuilder, File},
    io::{ErrorKind, Write},
    os::{
        fd::{AsRawFd, OwnedFd},
        linux::net::SocketAddrExt,
        unix::{
            fs::{DirBuilderExt, MetadataExt, PermissionsExt},
            net::{SocketAddr, UnixListener, UnixStream},
            process::CommandExt,
        },
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event as XEvent,
        res::{ClientIdMask, ClientIdSpec, ConnectionExt as _},
        xproto::{
            AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _, EventMask,
            MapState,
        },
    },
    rust_connection::{DefaultStream, RustConnection},
};

const PROGRAM: &str = "xwayland-satellite";
/// Where X servers have their sockets, and their locks.
const SOCKETS: &str = "/tmp/.X11-unix";
const LOCKS: &str = "/tmp";
/// The highest display we try, and the last number there is a lock for.
const DISPLAYS: u32 = 64;
/// It may end this often in this time before we give up on it.
const FAILURES: usize = 3;
const LATELY: Duration = Duration::from_secs(60);
/// How long a window waits for word of its app.
const WORD: Duration = Duration::from_millis(250);
/// How long what the X server said of a window waits for one of ours. Some never
/// become one, and others have changed their name by then.
const STAY: Duration = Duration::from_secs(1);
/// How long the satellite may take to pass on that a window should close.
const DETOUR: Duration = Duration::from_millis(300);
/// How long it may take to end.
const PATIENCE: Duration = Duration::from_secs(1);

/// Which X server the apps in here get.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Which {
    /// One of their own, once one of them needs it.
    Own,
    /// None at all.
    None,
}

/// What an X11 window was when it opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub window: u32,
    pub pid: Option<u32>,
    pub class: Option<String>,
    pub title: Option<String>,
}

/// What the X server has to say.
pub enum News {
    Ready(Arc<dyn Ping>),
    Shown(Shown),
    /// It is no longer on the screen.
    Gone(u32),
    /// Its app is there.
    Answers(u32),
}

/// Asks the app behind a window whether it is there. If so, `News::Answers` comes.
pub trait Ping: Send + Sync {
    fn ping(&self, window: u32) -> Result<()>;
}

/// Whoever shows the satellite's windows, and hears what the X server says of them.
pub trait Host: Sized + 'static {
    fn x11(&mut self) -> &mut X11<Self>;
    fn x11_news(&mut self, news: News);
}

/// What makes a window of ours one that needs X11.
#[derive(Debug, Default)]
pub struct Behind {
    /// Its number in there, once we know.
    window: Option<u32>,
    /// We still hope to hear whose it is.
    unsure: bool,
    /// It has something to show, and waits for that.
    held: bool,
    /// That wait has an end.
    timed: bool,
    /// We asked its app whether it is there, and have yet to hear.
    asked: bool,
    /// The satellite is there. Without it the app hears nothing from us.
    passes: bool,
}

impl Behind {
    pub fn new() -> Behind {
        Behind {
            unsure: true,
            ..Behind::default()
        }
    }

    pub fn is_unsure(&self) -> bool {
        self.unsure
    }
}

/// What the X server says of its windows, as long as none of ours goes with it.
#[derive(Debug, Default)]
struct Guests(Vec<(Instant, Shown)>);

impl Guests {
    fn add(&mut self, shown: Shown, now: Instant) {
        self.remove(shown.window);
        self.0.push((now, shown));
    }

    fn remove(&mut self, window: u32) {
        self.0.retain(|(_, guest)| guest.window != window);
    }

    /// Forget those nobody came for, or a later window could be taken for one.
    fn tidy(&mut self, now: Instant) {
        (self.0).retain(|(since, _)| now.saturating_duration_since(*since) < STAY);
    }

    /// The one that calls itself this. Of several the oldest, as the satellite
    /// opens them in the order they came.
    fn take(&mut self, class: &Option<String>, title: &Option<String>) -> Option<Shown> {
        let same = |guest: &Shown| guest.class == *class && guest.title == *title;
        let index = self.0.iter().position(|(_, guest)| same(guest))?;
        Some(self.0.remove(index).1)
    }

    /// One that may have changed its title since. Only if there is no doubt about
    /// the app.
    fn guess(&mut self, class: &Option<String>) -> Option<Shown> {
        let like = |guest: &Shown| guest.class.is_none() || guest.class == *class;
        let index = self.0.iter().position(|(_, guest)| like(guest))?;
        let pid = self.0[index].1.pid;
        let mut others = self.0.iter().filter(|(_, guest)| like(guest));
        let sure = others.all(|(_, guest)| guest.pid == pid);
        sure.then(|| self.0.remove(index).1)
    }
}

/// Holds a display number for us, with the sockets that apps look for.
struct Display {
    number: u32,
    lock: PathBuf,
    socket: PathBuf,
    /// By name in the file system, and the abstract one, which most try first.
    listeners: Vec<UnixListener>,
}

impl Drop for Display {
    fn drop(&mut self) {
        // The socket first: whoever has the lock may make another.
        let _ = fs::remove_file(&self.socket);
        let _ = fs::remove_file(&self.lock);
    }
}

/// Write our number in the lock of a display, unless somebody has it.
fn lock(path: &Path) -> Result<()> {
    for _ in 0..2 {
        match File::create_new(path) {
            Ok(mut file) => {
                let written = writeln!(file, "{:>10}", std::process::id());
                return written.map_err(|error| {
                    let _ = fs::remove_file(path);
                    error.into()
                });
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        let owner = fs::read_to_string(path)?;
        // One that is still being written says nothing.
        let owner = owner.trim().parse().ok().and_then(Pid::from_raw);
        let owner = owner.context("somebody takes it just now")?;
        if test_kill_process(owner) != Err(Errno::SRCH) {
            bail!("it is taken");
        }
        // Left behind by one that crashed.
        fs::remove_file(path)?;
    }
    bail!("it was taken just now")
}

/// The directory for sockets belongs to everyone, so it has to be the system's
/// or ours, and nobody may swap what is in it.
fn check(dir: &Path) -> Result<()> {
    let mut builder = DirBuilder::new();
    match builder.mode(0o1777).create(dir) {
        // The mask took some of that away.
        Ok(()) => fs::set_permissions(dir, fs::Permissions::from_mode(0o1777))?,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    let is = fs::symlink_metadata(dir)?;
    let trusted = is.uid() == 0 || is.uid() == getuid().as_raw();
    let open = is.mode() & 0o022 != 0 && is.mode() & 0o1000 == 0;
    if !is.is_dir() || !trusted || open {
        bail!("{} is not safe to use", dir.display());
    }
    Ok(())
}

impl Display {
    /// The first that is free.
    fn take(sockets: &Path, locks: &Path) -> Result<Display> {
        check(sockets)?;
        let mut last = None;
        for number in 0..DISPLAYS {
            match Display::numbered(number, sockets, locks) {
                Ok(display) => return Ok(display),
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| anyhow!("there are none")))
    }

    fn numbered(number: u32, sockets: &Path, locks: &Path) -> Result<Display> {
        let path = locks.join(format!(".X{number}-lock"));
        lock(&path)?;
        let unlock = |error: std::io::Error| {
            let _ = fs::remove_file(&path);
            error
        };
        let socket = sockets.join(format!("X{number}"));
        // The kernel knows best whether a server without a lock has this one.
        let named = SocketAddr::from_abstract_name(socket.as_os_str().as_encoded_bytes());
        let hidden = named.and_then(|name| UnixListener::bind_addr(&name));
        let hidden = hidden.map_err(unlock)?;
        let mut open = UnixListener::bind(&socket);
        if let Err(error) = &open
            && error.kind() == ErrorKind::AddrInUse
            && let Err(silence) = UnixStream::connect(&socket)
            && silence.kind() == ErrorKind::ConnectionRefused
        {
            // Left behind, like a lock.
            open = fs::remove_file(&socket).and_then(|()| UnixListener::bind(&socket));
        }
        let open = open.map_err(unlock)?;
        Ok(Display {
            number,
            lock: path,
            socket,
            listeners: vec![open, hidden],
        })
    }
}

/// The satellite while it runs.
struct Satellite {
    process: Child,
    /// Tells its news from that of the last one.
    run: u64,
    /// Our connection to its X server, once there is one.
    server: Option<Arc<dyn Ping>>,
}

#[expect(clippy::disallowed_methods, reason = "a process has real time")]
impl Drop for Satellite {
    fn drop(&mut self) {
        if let Some(pid) = Pid::from_raw(self.process.id() as i32) {
            let _ = kill_process(pid, Signal::TERM);
        }
        let since = Instant::now();
        while matches!(self.process.try_wait(), Ok(None)) {
            if since.elapsed() > PATIENCE {
                // It hangs, and you should not have to wait for that.
                let _ = self.process.kill();
                let _ = self.process.wait();
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// X11 for the apps in here.
pub struct X11<H: Host = App> {
    // Before the display, so that this ends before its number is free.
    satellite: Option<Satellite>,
    display: Option<Display>,
    events: LoopHandle<'static, H>,
    /// The Wayland socket it should use.
    wayland: OsString,
    /// What tells us of the first app that connects.
    waiting: Vec<RegistrationToken>,
    runs: u64,
    ends: Vec<Instant>,
    guests: Guests,
    /// On the stage every window is the satellite's, and this its X server.
    #[cfg(test)]
    stand_in: Option<Arc<dyn Ping>>,
}

impl<H: Host> X11<H> {
    /// Before any app starts, as they are told of it only then.
    pub fn open(which: Which, wayland: &OsStr, events: LoopHandle<'static, H>) -> Result<X11<H>> {
        let mut x11 = X11 {
            satellite: None,
            display: None,
            events,
            wayland: wayland.to_owned(),
            waiting: Vec::new(),
            runs: 0,
            ends: Vec::new(),
            guests: Guests::default(),
            #[cfg(test)]
            stand_in: None,
        };
        if which == Which::None {
            return Ok(x11);
        }
        if !on_path(PROGRAM) {
            tracing::warn!("apps that need X11 will not open: there is no {PROGRAM}");
            return Ok(x11);
        }
        match Display::take(Path::new(SOCKETS), Path::new(LOCKS)) {
            Ok(display) => x11.display = Some(display),
            Err(error) => tracing::warn!("apps that need X11 will not open: {error:#}"),
        }
        x11.listen()?;
        Ok(x11)
    }

    /// Show a program which X server to use, and never that of the desktop
    /// outside.
    pub fn connect(&self, command: &mut Command) {
        command.env_remove("XAUTHORITY");
        match &self.display {
            Some(display) => command.env("DISPLAY", format!(":{}", display.number)),
            None => command.env_remove("DISPLAY"),
        };
    }

    /// Start the satellite as soon as somebody connects. They wait meanwhile.
    fn listen(&mut self) -> Result<()> {
        for listener in self.display.iter().flat_map(|d| &d.listeners) {
            let source = Generic::new(listener.try_clone()?, Interest::READ, Mode::Level);
            let token = self.events.insert_source(source, |_, _, host: &mut H| {
                host.x11().wake();
                Ok(PostAction::Continue)
            });
            let token = token.map_err(|e| anyhow!("event loop: {}", e.error))?;
            self.waiting.push(token);
        }
        Ok(())
    }

    fn wake(&mut self) {
        for token in self.waiting.drain(..) {
            self.events.remove(token);
        }
        if self.satellite.is_some() {
            return;
        }
        if let Err(error) = self.start() {
            tracing::warn!("apps that need X11 will not open: {error:#}");
            self.satellite = None;
            self.display = None;
        }
    }

    fn start(&mut self) -> Result<()> {
        let display = self.display.as_ref().context("there is no display")?;
        self.runs += 1;
        let run = self.runs;
        let mut command = Command::new(PROGRAM);
        command.arg(format!(":{}", display.number));
        let sockets: std::io::Result<Vec<OwnedFd>> = (display.listeners.iter())
            .map(|listener| listener.try_clone().map(OwnedFd::from))
            .collect();
        let sockets = sockets?;
        for socket in &sockets {
            command.args(["-listenfd", &socket.as_raw_fd().to_string()]);
        }
        command
            .env("WAYLAND_DISPLAY", &self.wayland)
            // These are about the desktop outside, or about us.
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY")
            .env_remove("XAUTHORITY")
            .env_remove("NOTIFY_SOCKET")
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        if std::env::var_os("RUST_LOG").is_none() {
            // Without a syslog it tells us, and at length.
            command.env("RUST_LOG", "error");
        }
        // SAFETY: these are plain system calls, which are fine after a fork.
        unsafe {
            command.pre_exec(move || {
                for socket in &sockets {
                    fcntl_setfd(socket, FdFlags::empty())?;
                }
                // However we end, it does too.
                set_parent_process_death_signal(Some(Signal::TERM))?;
                Ok(())
            });
        }
        let process = command.spawn().context(PROGRAM)?;
        let pid = Pid::from_child(&process);
        self.satellite = Some(Satellite {
            process,
            run,
            server: None,
        });

        let ended = Generic::new(
            pidfd_open(pid, PidfdFlags::empty())?,
            Interest::READ,
            Mode::Level,
        );
        let ended = self.events.insert_source(ended, move |_, _, host: &mut H| {
            host.x11().ended(run);
            Ok(PostAction::Remove)
        });
        ended.map_err(|e| anyhow!("event loop: {}", e.error))?;

        let (news, inbox) = channel::channel();
        let inbox = self
            .events
            .insert_source(inbox, move |event, _, host: &mut H| {
                let current = (host.x11().satellite.as_ref()).is_some_and(|s| s.run == run);
                if let Event::Msg(news) = event
                    && current
                {
                    host.x11_news(news);
                }
            });
        inbox.map_err(|e| anyhow!("event loop: {}", e.error))?;
        let socket = display.socket.clone();
        // It ends with the X server.
        thread::Builder::new().name("x11".into()).spawn(move || {
            if let Err(error) = watch(&socket, &news) {
                tracing::debug!("the X server is gone: {error:#}");
            }
        })?;
        Ok(())
    }

    /// The satellite is gone, and all windows from it.
    #[expect(clippy::disallowed_methods, reason = "it is not to run in circles")]
    fn ended(&mut self, run: u64) {
        if self.satellite.take_if(|s| s.run == run).is_none() {
            return;
        }
        self.guests = Guests::default();
        self.ends.retain(|end| end.elapsed() < LATELY);
        self.ends.push(Instant::now());
        if self.ends.len() >= FAILURES {
            tracing::warn!("{PROGRAM} ended {FAILURES} times in a minute, so no more X11");
            self.display = None;
            return;
        }
        tracing::warn!("{PROGRAM} ended. It starts again for the next app");
        if let Err(error) = self.listen() {
            tracing::warn!("no more X11: {error:#}");
            self.display = None;
        }
    }

    /// Whether this Wayland client is the satellite.
    pub fn is_satellite(&self, pid: Option<u32>) -> bool {
        #[cfg(test)]
        if self.stand_in.is_some() {
            return true;
        }
        let satellite = self.satellite.as_ref().map(|s| s.process.id());
        satellite
            .zip(pid)
            .is_some_and(|(own, pid)| descends(pid, own))
    }

    /// Have the windows that open from now on be the satellite's, with this behind them.
    #[cfg(test)]
    pub fn stand_in(&mut self, server: Arc<dyn Ping>) {
        self.stand_in = Some(server);
    }

    fn server(&self) -> Option<Arc<dyn Ping>> {
        #[cfg(test)]
        if self.stand_in.is_some() {
            return self.stand_in.clone();
        }
        self.satellite.as_ref()?.server.clone()
    }

    fn behind(&self, window: &AppWindow) -> Option<(Arc<dyn Ping>, u32)> {
        Some((self.server()?, window.behind.as_ref()?.window?))
    }
}

impl Host for App {
    fn x11(&mut self) -> &mut X11 {
        &mut self.x11
    }

    fn x11_news(&mut self, news: News) {
        match news {
            News::Ready(server) => {
                if let Some(satellite) = &mut self.x11.satellite {
                    satellite.server = Some(server);
                }
            }
            News::Shown(shown) => {
                self.x11.guests.add(shown, ticks::now());
                self.recognise();
            }
            News::Gone(window) => self.x11.guests.remove(window),
            News::Answers(window) => {
                let theirs = |w: &&mut AppWindow| {
                    let behind = w.behind.as_ref();
                    behind.is_some_and(|behind| behind.window == Some(window))
                };
                if let Some(ours) = self.windows.iter_mut().find(theirs)
                    && let Some(behind) = &mut ours.behind
                {
                    behind.asked = false;
                    let (id, passes) = (ours.id, behind.passes);
                    if passes {
                        self.is_there(id);
                    }
                }
            }
        }
    }
}

/// Windows that need X11.
impl App {
    /// See which of our windows go with what the X server told us.
    pub fn recognise(&mut self) {
        self.x11.guests.tidy(ticks::now());
        let unsure = |w: &&AppWindow| w.behind.as_ref().is_some_and(Behind::is_unsure);
        let unsure: Vec<Id> = self.windows.iter().filter(unsure).map(|w| w.id).collect();
        for id in unsure {
            let Some(window) = self.window(id) else {
                continue;
            };
            let (class, title) = (app_id(window), window.own_title());
            if class.is_none() && title.is_none() {
                // It has yet to say.
                continue;
            }
            if let Some(shown) = self.x11.guests.take(&class, &title) {
                self.recognised(id, Some(shown));
            }
        }
    }

    /// We know now whose window this is, or that we never will.
    fn recognised(&mut self, id: Id, shown: Option<Shown>) {
        let pid = shown.as_ref().and_then(|shown| shown.pid);
        // Before it has its process, or it would be found itself.
        let from = pid.and_then(|pid| self.room_of(pid));
        let placed = self.has_card(id);
        let here = self.room.id.clone();
        let Some(window) = self.window(id) else {
            return;
        };
        // Its token may have told us already, and a dialog is where its window is.
        let settled = placed || window.asked.is_some() || window.spot != Spot::Carried;
        let place = (!settled).then(|| self.place_for(pid, &from, id));
        let Some(window) = self.window_mut(id) else {
            return;
        };
        let behind = window.behind.get_or_insert_default();
        behind.window = shown.map(|shown| shown.window);
        behind.unsure = false;
        let held = std::mem::take(&mut behind.held);
        window.pid = pid;
        window.from = from.filter(|from| *from != here);
        if let Some(place) = place {
            let Place {
                card,
                room,
                spot,
                asked,
            } = place;
            (window.room, window.spot, window.asked) = (room, spot, asked);
            let surface = window.toplevel().wl_surface().clone();
            match card {
                Some(card) => self.claim(card, id),
                None => self.named(&surface),
            }
        }
        // It may hang somewhere else now.
        self.stale = true;
        if held {
            self.opened(id);
        }
    }

    /// Wait for word of this window's app only for a moment from now. Also if you
    /// would not hear of it yet, or it could be taken for a later one.
    pub fn wait_for_word(&mut self, id: Id) {
        let behind = self.window_mut(id).and_then(|w| w.behind.as_mut());
        let Some(behind) = behind.filter(|b| b.unsure && !b.timed) else {
            return;
        };
        behind.timed = true;
        let timer = ticks::after(&self.x11.events, WORD, move |app| {
            app.stop_waiting(id);
            None
        });
        if let Err(error) = timer {
            tracing::warn!("{error}");
            self.stop_waiting(id);
        }
    }

    /// Whether this window, which has something to show now, has to wait before you
    /// hear of it, as we do not know yet whose it is.
    pub fn is_unsure(&mut self, id: Id) -> bool {
        let settled = self.has_card(id);
        let Some(window) = self.window_mut(id) else {
            return false;
        };
        let loose = window.spot == Spot::Carried && !settled;
        let Some(behind) = window.behind.as_mut().filter(|b| b.unsure) else {
            return false;
        };
        behind.held = loose;
        loose
    }

    fn stop_waiting(&mut self, id: Id) {
        let window = self.window(id);
        let unsure = |w: &&AppWindow| w.behind.as_ref().is_some_and(Behind::is_unsure);
        let Some(window) = window.filter(unsure) else {
            return;
        };
        let class = app_id(window);
        self.x11.guests.tidy(ticks::now());
        let shown = self.x11.guests.guess(&class);
        if shown.is_none() {
            tracing::debug!("no telling whose X11 window {class:?} is");
        }
        self.recognised(id, shown);
    }

    /// The Wayland client of this window is there. For one that needs X11 that is
    /// the satellite, and its app has to answer too.
    pub fn ponged(&mut self, id: Id) {
        let behind = self.window_mut(id).and_then(|w| w.behind.as_mut());
        if let Some(behind) = behind {
            behind.passes = true;
            if behind.asked {
                return;
            }
        }
        self.is_there(id);
    }

    /// Ask the apps behind these windows whether they are there, as the satellite
    /// answers for itself only.
    pub fn ping_x11(&mut self) {
        let mut asked = Vec::new();
        for window in &mut self.windows {
            let server = self.x11.behind(window);
            if let Some(behind) = &mut window.behind {
                (behind.asked, behind.passes) = (server.is_some(), false);
            }
            asked.extend(server);
        }
        let Some((server, _)) = asked.first().cloned() else {
            return;
        };
        let windows: Vec<u32> = asked.iter().map(|(_, window)| *window).collect();
        // What they were told before goes through the satellite, and has to be there first: one
        // that hangs over it may well answer until then.
        let ping = ticks::after(&self.x11.events, DETOUR, move |_| {
            let (server, windows) = (server.clone(), windows.clone());
            // The X server may be busy, perhaps with waiting for us.
            let asking = thread::Builder::new().name("x11 ping".into());
            let asking = asking.spawn(move || {
                for window in windows {
                    if let Err(error) = server.ping(window) {
                        tracing::debug!("asking after an X11 window: {error:#}");
                    }
                }
            });
            if let Err(error) = asking {
                tracing::warn!("asking after X11 windows: {error}");
            }
            None
        });
        if let Err(error) = ping {
            tracing::warn!("{error}");
        }
    }
}

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_WM_NAME,
        _NET_WM_PING,
        UTF8_STRING,
        WM_PROTOCOLS,
    }
}

/// Our connection to the X server, for threads that may wait.
struct Server {
    connection: RustConnection,
    atoms: Atoms,
    news: Sender<News>,
}

/// Tell what happens to windows for as long as the X server runs.
fn watch(socket: &Path, news: &Sender<News>) -> Result<()> {
    let (stream, _) = DefaultStream::from_unix_stream(UnixStream::connect(socket)?)?;
    let connection = RustConnection::connect_to_stream(stream, 0)?;
    let root = connection.setup().roots.first().context("no screen")?.root;
    let atoms = Atoms::new(&connection)?.reply()?;
    let server = Arc::new(Server {
        connection,
        atoms,
        news: news.clone(),
    });
    // The windows on the screen, and also the answers to our pings.
    let aux = ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_NOTIFY);
    let x = &server.connection;
    x.change_window_attributes(root, &aux)?.check()?;
    x.res_query_version(1, 2)?.reply()?;
    news.send(News::Ready(server.clone()))?;

    let mut shown = HashSet::new();
    // The app that woke the satellite may have been faster than we were.
    for window in x.query_tree(root)?.reply()?.children {
        let is = x.get_window_attributes(window)?.reply();
        let ours = is.is_ok_and(|is| is.map_state == MapState::VIEWABLE && !is.override_redirect);
        if ours && shown.insert(window) {
            server.introduce(window)?;
        }
    }
    loop {
        match x.wait_for_event()? {
            // Those that place themselves are menus and such.
            XEvent::MapNotify(event) if !event.override_redirect && shown.insert(event.window) => {
                server.introduce(event.window)?;
            }
            XEvent::UnmapNotify(event) if shown.remove(&event.window) => {
                news.send(News::Gone(event.window))?;
            }
            XEvent::DestroyNotify(event) if shown.remove(&event.window) => {
                news.send(News::Gone(event.window))?;
            }
            XEvent::ClientMessage(event) if event.type_ == atoms.WM_PROTOCOLS => {
                let [what, _, window, ..] = event.data.as_data32();
                if what == atoms._NET_WM_PING {
                    news.send(News::Answers(window))?;
                }
            }
            _ => {}
        }
    }
}

impl Server {
    /// Say what a window is. One that is gone again is no reason to stop.
    fn introduce(&self, window: u32) -> Result<()> {
        let atoms = &self.atoms;
        let title = match self.property(window, atoms._NET_WM_NAME, atoms.UTF8_STRING)? {
            Some(title) => Some(title),
            None => self.property(window, AtomEnum::WM_NAME.into(), AtomEnum::STRING.into())?,
        };
        let class = self.property(window, AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into())?;
        self.news.send(News::Shown(Shown {
            window,
            pid: self.owner(window)?,
            class: class.map(|class| class_in(&class)),
            title: title.map(|title| title_in(&title)),
        }))?;
        Ok(())
    }

    /// As much of it as the satellite reads.
    fn property(&self, window: u32, name: u32, kind: u32) -> Result<Option<Vec<u8>>> {
        let cookie = (self.connection).get_property(false, window, name, kind, 0, 256)?;
        let reply = expect_window(cookie.reply())?;
        Ok(reply.filter(|r| r.type_ == kind).map(|r| r.value))
    }

    /// The process that connected to the X server for this window.
    fn owner(&self, window: u32) -> Result<Option<u32>> {
        let spec = ClientIdSpec {
            client: window,
            mask: ClientIdMask::LOCAL_CLIENT_PID,
        };
        let reply = self.connection.res_query_client_ids(&[spec])?.reply();
        let ids = expect_window(reply)?.map(|reply| reply.ids);
        let pid = ids.into_iter().flatten().find_map(|id| {
            let local = id.spec.mask == ClientIdMask::LOCAL_CLIENT_PID;
            id.value.first().copied().filter(|_| local)
        });
        Ok(pid.filter(|pid| *pid > 0))
    }
}

impl Ping for Server {
    /// Ask the app behind a window whether it is there. One that never said it
    /// would answer gets the benefit of the doubt.
    fn ping(&self, window: u32) -> Result<()> {
        let atoms = &self.atoms;
        let kind: u32 = AtomEnum::ATOM.into();
        let cookie =
            (self.connection).get_property(false, window, atoms.WM_PROTOCOLS, kind, 0, 64)?;
        let reply = expect_window(cookie.reply())?;
        let answers = reply.is_some_and(|reply| {
            let mut all = reply.value32().into_iter().flatten();
            all.any(|atom| atom == atoms._NET_WM_PING)
        });
        if !answers {
            self.news.send(News::Answers(window))?;
            return Ok(());
        }
        let data = [atoms._NET_WM_PING, x11rb::CURRENT_TIME, window, 0, 0];
        let ping = ClientMessageEvent::new(32, window, atoms.WM_PROTOCOLS, data);
        self.connection
            .send_event(false, window, EventMask::NO_EVENT, ping)?;
        self.connection.flush()?;
        Ok(())
    }
}

/// A window may be gone before we ask about it.
fn expect_window<T>(reply: Result<T, x11rb::errors::ReplyError>) -> Result<Option<T>> {
    match reply {
        Ok(reply) => Ok(Some(reply)),
        Err(x11rb::errors::ReplyError::X11Error(_)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// What the satellite makes the app ID: the class, which comes after the name of
/// the window's instance.
fn class_in(property: &[u8]) -> String {
    let mut parts = property.split(|b| *b == 0).filter(|part| !part.is_empty());
    let instance = parts.next().unwrap_or_default();
    String::from_utf8_lossy(parts.next().unwrap_or(instance)).into_owned()
}

/// And what it makes the title.
fn title_in(property: &[u8]) -> String {
    let title = property.split(|b| *b == 0).next().unwrap_or_default();
    String::from_utf8_lossy(title).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(window: u32, pid: u32, class: &str, title: &str) -> Shown {
        Shown {
            window,
            pid: Some(pid),
            class: Some(class.into()),
            title: Some(title.into()),
        }
    }

    fn name(text: &str) -> Option<String> {
        Some(text.into())
    }

    #[test]
    fn finds_windows_by_what_they_call_themselves() {
        let (mut guests, now) = (Guests::default(), ticks::now());
        guests.add(shown(1, 10, "XTerm", "one"), now);
        guests.add(shown(2, 20, "XTerm", "two"), now);
        guests.add(shown(3, 30, "XTerm", "two"), now);
        let mut take = |class, title| {
            let found = guests.take(&name(class), &name(title));
            found.map(|found| found.window)
        };
        assert_eq!(take("Gimp", "two"), None);
        assert_eq!(take("XTerm", "two"), Some(2), "the oldest");
        assert_eq!(take("XTerm", "two"), Some(3));
        assert_eq!(take("XTerm", "two"), None);
        assert_eq!(take("XTerm", "one"), Some(1));
    }

    #[test]
    fn guesses_only_where_one_app_is_possible() {
        let (mut guests, now) = (Guests::default(), ticks::now());
        guests.add(shown(1, 10, "Gimp", "a title"), now);
        guests.add(shown(2, 20, "XTerm", "one"), now);
        guests.add(shown(3, 30, "XTerm", "two"), now);
        assert_eq!(guests.guess(&name("XTerm")), None);
        assert_eq!(guests.guess(&name("Gimp")).map(|g| g.window), Some(1));
        guests.remove(3);
        assert_eq!(guests.guess(&name("XTerm")).map(|g| g.window), Some(2));
    }

    #[test]
    fn a_window_that_comes_back_is_there_once() {
        let (mut guests, now) = (Guests::default(), ticks::now());
        guests.add(shown(1, 10, "Gimp", "old"), now);
        guests.add(shown(1, 10, "Gimp", "new"), now);
        assert_eq!(guests.0, [(now, shown(1, 10, "Gimp", "new"))]);
    }

    #[test]
    fn a_later_window_is_not_taken_for_one_nobody_came_for() {
        let (mut guests, now) = (Guests::default(), ticks::now());
        guests.add(shown(1, 10, "XTerm", "xterm"), now);
        guests.add(shown(2, 20, "XTerm", "xterm"), now + STAY);
        guests.tidy(now + STAY);
        let found = guests.take(&name("XTerm"), &name("xterm"));
        assert_eq!(found.map(|found| found.window), Some(2));
    }

    #[test]
    fn reads_names_as_the_satellite_does() {
        assert_eq!(class_in(b"xterm\0XTerm\0"), "XTerm");
        assert_eq!(class_in(b"only\0"), "only");
        assert_eq!(class_in(b""), "");
        assert_eq!(title_in(b"a title\0more"), "a title");
    }

    #[test]
    fn takes_a_free_display_and_gives_it_back() {
        // A process that another test just started would still hold what we gave back.
        crate::stage::alone(|| {
            let tmp = tempfile::tempdir().unwrap();
            let (sockets, locks) = (tmp.path().join("sockets"), tmp.path().to_owned());
            let take = || Display::take(&sockets, &locks).unwrap();
            // The first has a server, the second one that crashed.
            fs::write(locks.join(".X0-lock"), format!("{:>10}\n", 1)).unwrap();
            fs::write(locks.join(".X1-lock"), format!("{:>10}\n", i32::MAX)).unwrap();
            let first = take();
            let left = UnixListener::bind(sockets.join("X2")).unwrap();
            let second = take();
            assert_eq!((first.number, second.number), (1, 3), "somebody is at 2");
            drop((first, left));
            assert!(!sockets.join("X1").exists() && !locks.join(".X1-lock").exists());
            let (again, next) = (take(), take());
            assert_eq!((again.number, next.number), (1, 2), "nobody is at 2 now");
            assert!(locks.join(".X0-lock").exists());
        });
    }

    #[test]
    fn stays_away_from_a_directory_that_anyone_can_change() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("sockets");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(check(&dir).is_err());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o1777)).unwrap();
        assert!(check(&dir).is_ok());
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(check(&link).is_err());
    }
}
