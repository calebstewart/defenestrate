//! Your own D-Bus session bus, as a session has it: with the portals, the keyring
//! and whatever else it starts when an app asks.
//!
//! What it starts has to find our display, so we tell it and systemd which that is.
//! That must not outlive us, however we end, so a second process, the broom, takes
//! it back. A desktop of yours that is already running keeps the bus to itself.

use super::helper::Helper;
use crate::bus::{escaped, with_us};
use anyhow::{Context, Result};
use defenestrate_world::apps::data_dirs;
use smithay::backend::session::libseat::LibSeatSession;
use std::{
    collections::HashMap,
    env, fs,
    io::{PipeWriter, Read, Write},
    os::unix::{net::UnixStream, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use zbus::{Connection, OwnedObjectPath, Proxy, connection::Builder};

/// What we are called, as apps and systemd know it.
pub const DESKTOP: &str = "Defenestrate";
/// The only argument of the broom.
pub const SWEEP: &str = "--sweep-up";

const SYSTEMD: &str = "org.freedesktop.systemd1";
const SYSTEMD_PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";
const UNIT: &str = "org.freedesktop.systemd1.Unit";
const NO_SUCH_UNIT: &str = "org.freedesktop.systemd1.NoSuchUnit";
const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_PATH: &str = "/org/freedesktop/login1";
const LOGIND_MANAGER: &str = "org.freedesktop.login1.Manager";
const LOGIND_SESSION: &str = "org.freedesktop.login1.Session";
const BUS: &str = "org.freedesktop.DBus";
const BUS_PATH: &str = "/org/freedesktop/DBus";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
/// Where X11 displays are.
const X11: &str = "/tmp/.X11-unix";
/// Active while a desktop runs, or after one has crashed.
const TARGET: &str = "graphical-session.target";

/// What we tell systemd and the bus.
const TOLD: [&str; 3] = ["WAYLAND_DISPLAY", "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE"];

/// How long anybody may take to answer. The watchdog waits longer.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long what a dead desktop left may take to stop.
const STOPPING: Duration = Duration::from_secs(5);
/// How long we wait for the broom.
const SWEEPING: Duration = Duration::from_secs(2);
/// How long the bus may take to pass on to systemd what we tell it.
const PASSING_ON: Duration = Duration::from_millis(300);
const NAP: Duration = Duration::from_millis(20);

/// A process that waits until we are gone, and then cleans up.
pub struct Broom {
    process: Child,
    /// It notices when this closes. No app inherits it.
    pipe: Option<PipeWriter>,
}

impl Broom {
    pub fn start() -> Result<Broom> {
        Broom::run(Command::new(env::current_exe()?).arg(SWEEP))
    }

    fn run(command: &mut Command) -> Result<Broom> {
        let (theirs, ours) = std::io::pipe()?;
        command.stdin(theirs);
        // SAFETY: these are plain system calls, which are fine after a fork.
        unsafe {
            command.pre_exec(|| {
                // The end of the session should not end it before its work is done.
                libc::signal(libc::SIGTERM, libc::SIG_IGN);
                libc::signal(libc::SIGHUP, libc::SIG_IGN);
                rustix::process::setsid()?;
                Ok(())
            });
        }
        Ok(Broom {
            process: command.spawn().context("starting the broom")?,
            pipe: Some(ours),
        })
    }

    /// From now on there is something to clean up, on this bus.
    fn mind(&mut self, address: &str, socket: &str) -> Result<()> {
        let pipe = self.pipe.as_mut().context("the broom is gone")?;
        Ok(pipe.write_all(format!("{address}\n{socket}").as_bytes())?)
    }
}

impl Drop for Broom {
    fn drop(&mut self) {
        self.pipe = None;
        let end = Instant::now() + SWEEPING;
        while matches!(self.process.try_wait(), Ok(None)) && Instant::now() < end {
            sleep(NAP);
        }
    }
}

/// What the broom does.
pub fn sweep() -> Result<()> {
    let mut told = String::new();
    std::io::stdin().read_to_string(&mut told)?;
    let Some((address, socket)) = told.split_once('\n') else {
        // It never came to that.
        return Ok(());
    };
    zbus::block_on(async { take_back(&connect(address).await?, socket).await })
}

async fn connect(address: &str) -> Result<Connection> {
    let builder = Builder::address(address).method_timeout(PATIENCE);
    builder.build().await.context("reaching your bus")
}

async fn systemd(connection: &Connection) -> zbus::Result<Proxy<'static>> {
    Proxy::new(connection, SYSTEMD, SYSTEMD_PATH, MANAGER).await
}

type Variables = HashMap<String, String>;

/// What systemd gives to all it starts.
async fn environment(systemd: &Proxy<'_>) -> zbus::Result<Variables> {
    let name = "org.freedesktop.DBus.Properties";
    let body = (MANAGER, "Environment");
    // Not kept from an earlier time.
    let connection = systemd.connection();
    let reply = connection.call_method(Some(SYSTEMD), SYSTEMD_PATH, Some(name), "Get", &body);
    let value: zbus::OwnedVariant = reply.await?.body().deserialize()?;
    let all = Vec::<String>::try_from(value)?;
    let pairs = all.iter().filter_map(|pair| pair.split_once('='));
    Ok(pairs.map(|(a, b)| (a.into(), b.into())).collect())
}

/// Tell the bus itself, for what it starts without systemd.
async fn tell_bus(connection: &Connection, all: &HashMap<&str, &str>) -> zbus::Result<()> {
    let (what, body) = ("UpdateActivationEnvironment", (all,));
    let sent = connection.call_method(Some(BUS), BUS_PATH, Some(BUS), what, &body);
    sent.await.map(drop)
}

async fn tell(connection: &Connection, socket: &str) -> Result<()> {
    let all = HashMap::from([
        ("WAYLAND_DISPLAY", socket),
        ("XDG_CURRENT_DESKTOP", DESKTOP),
        ("XDG_SESSION_TYPE", "wayland"),
    ]);
    let set: Vec<String> = all.iter().map(|(a, b)| format!("{a}={b}")).collect();
    // This one is another desktop's. Ours only goes to the apps we start.
    let body = (vec!["DISPLAY"], set);
    let systemd = systemd(connection).await?;
    let told = systemd.call::<_, _, ()>("UnsetAndSetEnvironment", &body);
    told.await.context("telling systemd about our display")?;
    let told = tell_bus(connection, &all).await;
    told.context("telling the bus about our display")
}

/// Undo that, unless somebody else has had their say since.
async fn take_back(connection: &Connection, socket: &str) -> Result<()> {
    let systemd = systemd(connection).await?;
    let now = environment(&systemd).await?;
    let read = |now: &Variables| {
        TOLD[..2]
            .iter()
            .map(|name| now.get(*name).cloned())
            .collect()
    };
    let ours = vec![Some(socket.to_owned()), Some(DESKTOP.to_owned())];
    let empty = vec![Some(String::new()); 2];
    if read(&now) != ours {
        return Ok(());
    }
    // The bus can only be told to make them empty. Some buses pass that on to
    // systemd, in their own time, and it would come back after we took it out.
    tell_bus(connection, &TOLD.map(|name| (name, "")).into()).await?;
    let end = Instant::now() + PASSING_ON;
    loop {
        let now: Vec<_> = read(&environment(&systemd).await?);
        if now == empty || now == ours && Instant::now() >= end {
            break;
        }
        // Halfway there is nobody's but ours too.
        let mixed = now.iter().zip(&ours);
        if mixed
            .clone()
            .any(|(now, ours)| now != ours && now.as_deref() != Some(""))
        {
            return Ok(());
        }
        sleep(NAP);
    }
    let body = (TOLD.as_slice(),);
    systemd
        .call::<_, _, ()>("UnsetEnvironment", &body)
        .await
        .context("clearing our display from systemd")
}

/// The right to your bus.
pub struct Claim {
    address: String,
    broom: Broom,
}

/// Whether we may have it.
pub enum Answer {
    Yes(Claimed),
    /// Another desktop of yours is running.
    Taken,
}

/// It is ours.
pub struct Claimed {
    pub address: String,
    connection: Connection,
    // Fields drop in order: the portal goes before the traces.
    portal: Option<Helper>,
    broom: Broom,
}

impl Claim {
    /// The session is proof that there is no desktop around us.
    pub fn new(_: &LibSeatSession, broom: Broom) -> Claim {
        let set = env::var("DBUS_SESSION_BUS_ADDRESS").ok();
        let set = set.filter(|address| !address.is_empty());
        let address = set.unwrap_or_else(|| {
            let bus = runtime_dir().join("bus");
            format!("unix:path={}", escaped(&bus))
        });
        Claim { address, broom }
    }

    /// Look around, and stop what a desktop that crashed has left. `socket` is ours.
    pub fn make(self, socket: &str) -> Result<Answer> {
        if zbus::block_on(another_session()) {
            return Ok(Answer::Taken);
        }
        self.settle(socket)
    }

    fn settle(self, socket: &str) -> Result<Answer> {
        let connection = zbus::block_on(connect(&self.address))?;
        let free = zbus::block_on(async {
            let systemd = systemd(&connection).await?;
            let environment = environment(&systemd).await.context("asking systemd")?;
            if answers(&environment, socket, &runtime_dir(), Path::new(X11)) {
                return anyhow::Ok(false);
            }
            stop_leftovers(&systemd).await?;
            Ok(true)
        })?;
        if !free {
            return Ok(Answer::Taken);
        }
        Ok(Answer::Yes(Claimed {
            address: self.address,
            connection,
            portal: None,
            broom: self.broom,
        }))
    }
}

impl Claimed {
    /// Let what the bus starts find our display, and start the portal.
    pub fn open(&mut self, socket: &str) -> Result<()> {
        self.broom.mind(&self.address, socket)?;
        zbus::block_on(tell(&self.connection, socket))?;
        match portal_command(&data_dirs()) {
            Some(words) => {
                let (address, socket) = (self.address.clone(), socket.to_owned());
                let command = move || portal(&words, &address, &socket);
                self.portal = Some(Helper::start("the portal", command)?);
            }
            None => tracing::info!("no portals are installed"),
        }
        Ok(())
    }
}

fn runtime_dir() -> PathBuf {
    let set = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    set.unwrap_or_else(|| {
        let you = rustix::process::getuid().as_raw();
        format!("/run/user/{you}").into()
    })
}

/// Whether there is somebody at the display that systemd was told of.
fn answers(environment: &Variables, ours: &str, runtime: &Path, x11: &Path) -> bool {
    let set = |name: &str| environment.get(name).filter(|value| !value.is_empty());
    // That we could have the same name means that its owner is gone.
    let display = set("WAYLAND_DISPLAY").filter(|display| *display != ours);
    if display.is_some_and(|display| UnixStream::connect(runtime.join(display)).is_ok()) {
        return true;
    }
    let number = set("DISPLAY").and_then(|display| display.strip_prefix(':'));
    let number = number.and_then(|rest| rest.split('.').next());
    number.is_some_and(|n| UnixStream::connect(x11.join(format!("X{n}"))).is_ok())
}

async fn stop_leftovers(systemd: &Proxy<'_>) -> Result<()> {
    let unit = systemd.call::<_, _, OwnedObjectPath>("GetUnit", &(TARGET,));
    let unit = match unit.await {
        Ok(unit) => unit,
        // It was never started.
        Err(zbus::Error::MethodError(name, ..)) if name == NO_SUCH_UNIT => return Ok(()),
        Err(error) => return Err(error).context("looking for an earlier desktop"),
    };
    let unit: Proxy<'_> = zbus::proxy::Builder::new(systemd.connection())
        .destination(SYSTEMD)
        .path(unit)
        .interface(UNIT)
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await?;
    let runs = async || {
        let state = unit.get_property::<String>("ActiveState").await?;
        zbus::Result::Ok(!matches!(state.as_str(), "inactive" | "failed"))
    };
    if !runs().await? {
        return Ok(());
    }
    tracing::info!("stopping what an earlier desktop left behind");
    let stopped = systemd.call::<_, _, OwnedObjectPath>("StopUnit", &(TARGET, "replace"));
    stopped.await.context("stopping an earlier desktop")?;
    let end = Instant::now() + STOPPING;
    while runs().await? {
        if Instant::now() > end {
            tracing::warn!("what an earlier desktop left behind takes long to stop");
            break;
        }
        sleep(NAP);
    }
    Ok(())
}

/// Whether logind knows of another desktop of yours.
async fn another_session() -> bool {
    let look = async {
        let builder = Builder::system().method_timeout(PATIENCE);
        let connection = builder.build().await?;
        let logind = Proxy::new(&connection, LOGIND, LOGIND_PATH, LOGIND_MANAGER).await?;
        type Listed = (String, u32, String, String, OwnedObjectPath);
        let all: Vec<Listed> = logind.call("ListSessions", &()).await?;
        // Started by systemd, we are in none, but may still know which one it is for.
        let own = logind.call("GetSessionByPID", &(std::process::id(),)).await;
        let own = own.ok().or_else(|| {
            let id = env::var("XDG_SESSION_ID").ok()?;
            let ours = all.iter().find(|(other, ..)| *other == id)?;
            Some(ours.4.clone())
        });
        let Some(own): Option<OwnedObjectPath> = own else {
            tracing::warn!("cannot tell which session is ours");
            return Ok(false);
        };
        let you = rustix::process::getuid().as_raw();
        for (_, uid, _, seat, path) in all {
            if uid != you || seat.is_empty() || own == path {
                continue;
            }
            let session = Proxy::new(&connection, LOGIND, path, LOGIND_SESSION).await?;
            // One that has just gone is no reason to give up.
            let read = async |name| session.get_property::<String>(name).await;
            let (class, kind) = (read("Class").await, read("Type").await);
            if let (Ok(class), Ok(kind), Ok(state)) = (class, kind, read("State").await)
                && is_desktop(&class, &kind, &state)
            {
                return zbus::Result::Ok(true);
            }
        }
        Ok(false)
    };
    look.await.unwrap_or_else(|error| {
        tracing::warn!("cannot tell whether another desktop is running: {error}");
        false
    })
}

fn is_desktop(class: &str, kind: &str, state: &str) -> bool {
    class.starts_with("user") && matches!(kind, "wayland" | "x11" | "mir") && state != "closing"
}

/// xdg-desktop-portal. Its systemd unit only starts where `graphical-session.target`
/// is active, and with that would come the bar, the lock and the rest of your other
/// desktop. So we run it ourselves. While it has its name, the bus starts no other.
fn portal(words: &[String], address: &str, socket: &str) -> Command {
    let mut command = Command::new(&words[0]);
    command
        .args(&words[1..])
        // One may still be there from before.
        .arg("--replace")
        .env("DBUS_SESSION_BUS_ADDRESS", address)
        .env("WAYLAND_DISPLAY", socket)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .stdin(Stdio::null());
    with_us(&mut command);
    command
}

/// How the bus would start it.
fn portal_command(dirs: &[PathBuf]) -> Option<Vec<String>> {
    let file = format!("dbus-1/services/{PORTAL}.service");
    let text = dirs
        .iter()
        .find_map(|dir| fs::read_to_string(dir.join(&file)).ok())?;
    let line = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("Exec"))?;
    let command = line.trim_start().strip_prefix('=')?;
    let words: Vec<String> = command.split_whitespace().map(str::to_owned).collect();
    (!words.is_empty()).then_some(words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::Bus;
    use std::{
        os::unix::net::UnixListener,
        sync::{Arc, Mutex, MutexGuard},
    };
    use zbus::{fdo, interface};

    #[derive(Default)]
    struct State {
        environment: Variables,
        /// Whether `graphical-session.target` is.
        active: bool,
        stopped: bool,
    }

    type Shared = Arc<Mutex<State>>;

    struct Manager(Shared);
    struct Unit(Shared);

    #[interface(name = "org.freedesktop.systemd1.Manager")]
    impl Manager {
        #[zbus(property)]
        fn environment(&self) -> Vec<String> {
            let state = self.0.lock().unwrap();
            let all = state.environment.iter();
            all.map(|(a, b)| format!("{a}={b}")).collect()
        }

        fn unset_and_set_environment(&self, unset: Vec<String>, set: Vec<String>) {
            let all = &mut self.0.lock().unwrap().environment;
            all.retain(|name, _| !unset.contains(name));
            let set = set.iter().filter_map(|pair| pair.split_once('='));
            all.extend(set.map(|(a, b)| (a.to_owned(), b.to_owned())));
        }

        fn unset_environment(&self, unset: Vec<String>) {
            let all = &mut self.0.lock().unwrap().environment;
            all.retain(|name, _| !unset.contains(name));
        }

        fn get_unit(&self, name: &str) -> fdo::Result<OwnedObjectPath> {
            assert_eq!(name, TARGET);
            Ok(OwnedObjectPath::try_from("/unit").unwrap())
        }

        fn stop_unit(&self, name: &str, _mode: &str) -> fdo::Result<OwnedObjectPath> {
            assert_eq!(name, TARGET);
            let mut state = self.0.lock().unwrap();
            (state.active, state.stopped) = (false, true);
            Ok(OwnedObjectPath::try_from("/job").unwrap())
        }
    }

    #[interface(name = "org.freedesktop.systemd1.Unit")]
    impl Unit {
        #[zbus(property)]
        fn active_state(&self) -> &str {
            let active = self.0.lock().unwrap().active;
            if active { "active" } else { "inactive" }
        }
    }

    /// A systemd on a bus of its own.
    struct Test {
        bus: Bus,
        _systemd: Connection,
        state: Shared,
    }

    impl Test {
        fn new(environment: &[(&str, &str)], active: bool) -> Option<Test> {
            // Elsewhere than in `nix develop` there may be no dbus-daemon.
            let bus = match Bus::start() {
                Ok(bus) => bus,
                Err(_) if env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_none() => return None,
                Err(error) => panic!("{error:#}"),
            };
            let pairs = environment.iter();
            let state = Shared::new(Mutex::new(State {
                environment: pairs.map(|(a, b)| ((*a).into(), (*b).into())).collect(),
                active,
                stopped: false,
            }));
            let systemd = zbus::block_on(async {
                let builder = Builder::address(&*bus.address);
                let builder = builder.serve_at(SYSTEMD_PATH, Manager(state.clone()));
                let builder = builder.serve_at("/unit", Unit(state.clone()));
                builder.name(SYSTEMD).build().await
            });
            Some(Test {
                bus,
                _systemd: systemd.unwrap(),
                state,
            })
        }

        fn state(&self) -> MutexGuard<'_, State> {
            self.state.lock().unwrap()
        }

        fn settle(&self) -> Result<Answer> {
            let claim = Claim {
                address: self.bus.address.clone(),
                broom: Broom::run(&mut Command::new("cat"))?,
            };
            claim.settle("wayland-77")
        }

        fn connection(&self) -> Connection {
            zbus::block_on(connect(&self.bus.address)).unwrap()
        }
    }

    #[test]
    fn tells_them_and_takes_it_back() {
        let Some(test) = Test::new(&[("DISPLAY", ":9"), ("LANG", "de")], false) else {
            return;
        };
        let connection = test.connection();
        zbus::block_on(tell(&connection, "wayland-77")).unwrap();
        {
            let all = &test.state().environment;
            assert_eq!(all["WAYLAND_DISPLAY"], "wayland-77");
            assert_eq!(all["XDG_CURRENT_DESKTOP"], DESKTOP);
            assert!(!all.contains_key("DISPLAY"));
        }
        zbus::block_on(take_back(&connection, "wayland-77")).unwrap();
        let left = Variables::from([("LANG".into(), "de".into())]);
        assert_eq!(test.state().environment, left);
    }

    #[test]
    fn leaves_alone_what_the_next_desktop_said() {
        // Not all of them say what they are called.
        for (display, name) in [("wayland-77", "Other"), ("wayland-1", DESKTOP)] {
            let next = [("WAYLAND_DISPLAY", display), ("XDG_CURRENT_DESKTOP", name)];
            let Some(test) = Test::new(&next, false) else {
                return;
            };
            zbus::block_on(take_back(&test.connection(), "wayland-77")).unwrap();
            assert_eq!(test.state().environment.len(), 2);
        }
    }

    #[test]
    fn stops_what_a_dead_desktop_left() {
        // One had the name that is ours now.
        for display in ["wayland-dead", "wayland-77"] {
            let Some(test) = Test::new(&[("WAYLAND_DISPLAY", display)], true) else {
                return;
            };
            assert!(matches!(test.settle().unwrap(), Answer::Yes(_)));
            assert!(test.state().stopped);
        }
    }

    #[test]
    fn leaves_a_living_desktop_alone() {
        let tmp = tempfile::tempdir().unwrap();
        // An absolute path is as good as a name.
        let socket = tmp.path().join("wayland-1");
        let _desktop = UnixListener::bind(&socket).unwrap();
        let display = [("WAYLAND_DISPLAY", socket.to_str().unwrap())];
        let Some(test) = Test::new(&display, true) else {
            return;
        };
        assert!(matches!(test.settle().unwrap(), Answer::Taken));
        assert!(!test.state().stopped);
    }

    #[test]
    fn an_x11_desktop_counts_after_a_dead_one() {
        let tmp = tempfile::tempdir().unwrap();
        let _desktop = UnixListener::bind(tmp.path().join("X3")).unwrap();
        let environment = Variables::from([
            ("WAYLAND_DISPLAY".into(), "wayland-77".into()),
            ("DISPLAY".into(), ":3.0".into()),
        ]);
        let lives = answers(
            &environment,
            "wayland-77",
            Path::new("/nowhere"),
            tmp.path(),
        );
        assert!(lives);
    }

    #[test]
    fn the_broom_hears_when_we_are_gone() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("address");
        let script = format!("cat > '{0}.new'; mv '{0}.new' '{0}'", file.display());
        let mut broom = Broom::run(Command::new("sh").args(["-c", &script])).unwrap();
        broom.mind("unix:path=/bus", "wayland-77").unwrap();
        // As a login manager may at the end of a session.
        let pid = rustix::process::Pid::from_child(&broom.process);
        rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();
        assert!(!file.exists());
        drop(broom);
        assert_eq!(
            fs::read_to_string(file).unwrap(),
            "unix:path=/bus\nwayland-77"
        );
    }

    /// For the processes below: what one of them is to do, on which bus, and where its
    /// files go.
    const PART: &str = "DEFENESTRATE_PART";
    const ADDRESS: &str = "DEFENESTRATE_ADDRESS";
    const PLACE: &str = "DEFENESTRATE_PLACE";
    /// How long a second is for the watchdog of one that hangs.
    const SECOND: Duration = Duration::from_millis(50);

    /// Start the function `play` below in a process of its own.
    fn player(part: &str) -> Command {
        let mut command = Command::new(env::current_exe().unwrap());
        let (_, here) = module_path!().split_once("::").unwrap();
        command.args(["--exact", &format!("{here}::play"), "--nocapture"]);
        command.env(PART, part);
        command
    }

    /// Does nothing in a usual run of the tests.
    #[test]
    fn play() {
        match env::var(PART).as_deref() {
            Err(_) => {}
            Ok("broom") => sweep().unwrap(),
            Ok(part) => be_a_session(part),
        }
    }

    /// What a session has to do with the bus and its log, without the screens. It can quit,
    /// hang, or go on until somebody kills it.
    fn be_a_session(part: &str) {
        let place = PathBuf::from(env::var_os(PLACE).unwrap());
        // SAFETY: that is a plain system call. It is going to crash, and nobody wants to
        // know where.
        unsafe {
            let none = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            libc::setrlimit(libc::RLIMIT_CORE, &none);
        }
        let log = crate::log::Log::keep().unwrap();
        crate::trace("info", false);
        let dog = log.watch_by(SECOND).unwrap();
        let claim = Claim {
            address: env::var(ADDRESS).unwrap(),
            broom: Broom::run(&mut player("broom")).unwrap(),
        };
        let broom = claim.broom.process.id().to_string();
        fs::write(place.join("broom"), broom).unwrap();
        let Answer::Yes(mut claimed) = claim.settle("wayland-77").unwrap() else {
            panic!("there is nobody else");
        };
        claimed.open("wayland-77").unwrap();
        // Longer than it would take the watchdog.
        let end = Instant::now() + SECOND * 30;
        while part == "lives" || Instant::now() < end {
            dog.fed();
            sleep(SECOND / 10);
        }
        if part == "hangs" {
            fs::write(place.join("hangs"), "").unwrap();
            sleep(Duration::from_secs(100));
        }
        drop(claimed);
        log.close(&Ok(()));
    }

    /// Whatever ends a session, the bus forgets it, and the broom is not left standing. One
    /// that hangs is ended by its watchdog.
    #[test]
    fn nothing_is_left_of_a_session_however_it_ends() {
        use std::os::unix::process::ExitStatusExt;
        for (part, signal) in [
            ("quits", None),
            ("lives", Some(libc::SIGKILL)),
            ("hangs", Some(libc::SIGABRT)),
        ] {
            let Some(test) = Test::new(&[("LANG", "de")], false) else {
                return;
            };
            let tmp = tempfile::tempdir().unwrap();
            let mut session = player(part)
                .env(ADDRESS, &test.bus.address)
                .env(PLACE, tmp.path())
                .env("HOME", tmp.path())
                .env("XDG_STATE_HOME", tmp.path())
                // There is no portal in there, nor another desktop.
                .env("XDG_DATA_HOME", tmp.path())
                .env("XDG_DATA_DIRS", tmp.path())
                .env("XDG_RUNTIME_DIR", tmp.path())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let wait_for = |what: &str, is: &dyn Fn() -> bool| {
                let end = Instant::now() + Duration::from_secs(20);
                while !is() {
                    assert!(Instant::now() < end, "{part}: waited for {what}");
                    sleep(NAP);
                }
            };
            let told = || test.state().environment.contains_key("WAYLAND_DISPLAY");
            wait_for("the bus to be told", &told);
            if part == "lives" {
                // Only that one, and not the broom.
                session.kill().unwrap();
            }
            let status = session.wait().unwrap();
            if part == "quits" {
                // It waits for that itself.
                assert!(!told());
            }
            wait_for("the bus to forget", &|| !told());
            let left = Variables::from([("LANG".into(), "de".into())]);
            assert_eq!(test.state().environment, left, "{part}");
            assert_eq!(status.signal(), signal, "{part}");
            assert!(signal.is_some() || status.success());
            let broom = fs::read_to_string(tmp.path().join("broom")).unwrap();
            wait_for("the broom to end", &|| {
                let stat = fs::read_to_string(format!("/proc/{broom}/stat"));
                // Nobody may have noticed yet that it has.
                stat.map_or(true, |stat| stat.contains(") Z "))
            });

            let mut said = String::new();
            session.stderr.unwrap().read_to_string(&mut said).unwrap();
            let log = fs::read_to_string(tmp.path().join("defenestrate/session.log")).unwrap();
            let hung = part == "hangs";
            assert_eq!(tmp.path().join("hangs").exists(), hung, "{part}: {log}");
            assert_eq!(said.contains("Defenestrate hung"), hung, "{said}");
            assert_eq!(log.contains("nothing moved"), hung, "{log}");
            assert_eq!(log.contains("the end"), part == "quits", "{log}");
        }
    }

    #[test]
    fn knows_a_desktop_from_a_shell() {
        assert!(is_desktop("user", "wayland", "online"));
        assert!(is_desktop("user", "x11", "active"));
        assert!(!is_desktop("user", "tty", "active"));
        assert!(!is_desktop("user", "wayland", "closing"));
        assert!(!is_desktop("greeter", "wayland", "active"));
    }

    #[test]
    fn finds_the_portal() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = [tmp.path().join("none"), tmp.path().to_owned()];
        assert_eq!(portal_command(&dirs), None);
        let services = tmp.path().join("dbus-1/services");
        fs::create_dir_all(&services).unwrap();
        let text = format!("[D-BUS Service]\nName={PORTAL}\nExec=/lib/portal --x\n");
        fs::write(services.join(format!("{PORTAL}.service")), text).unwrap();
        assert_eq!(portal_command(&dirs).unwrap(), ["/lib/portal", "--x"]);
    }
}
