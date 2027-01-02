//! A close look at one unit, and having it started, stopped or restarted.
//!
//! What your session hangs on is found by asking, each time anew: which units hold the
//! processes that we could not do without, and the mounts that your files and this program are
//! on. Whatever would stop one of those has a cover, and whatever would do so by starting has
//! no button at all. Nor has what turns the computer off or puts it to sleep.

use super::{
    Bus, MANAGER, PROPERTIES, Patience, SYSTEMD, SYSTEMD_PATH, UNIT, UNIT_PATHS, by_name, within,
};
use crate::{
    disk::trash::mounted,
    files::parent_of,
    servers::{News, Wish},
};
use defenestrate_world::{
    front::{Act, Details, Ends, Guard, Outcome, Starts, Why},
    units::{Kind, Side, UnitId},
};
use jiff::{Timestamp, ZonedDateTime};
use smithay::reexports::calloop::channel;
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    future::poll_fn,
    path::{Path, PathBuf},
    pin::{Pin, pin},
    sync::mpsc,
    task::Poll,
    time::Duration,
};
use zbus::{
    Connection, MatchRule, Message, MessageStream, OwnedObjectPath, OwnedVariant, Proxy, Variant,
    export::futures_core::Stream,
    message::Type,
    proxy::{CacheProperties, MethodFlags},
};

const BUS: &str = "org.freedesktop.DBus";
const BUS_PATH: &str = "/org/freedesktop/DBus";
/// Without these there is no session, nor a way to ask for your signature.
const NEEDED: [&str; 3] = [BUS, "org.freedesktop.login1", "org.freedesktop.PolicyKit1"];

/// What stops as well when something does, as the properties of that have it.
const STOPS: [&str; 6] = [
    "RequiredBy",
    "RequisiteOf",
    "BoundBy",
    "ConsistsOf",
    "PropagatesStopTo",
    "SliceOf",
];
/// And what starts as well.
const PULLS: [&str; 5] = ["Requires", "Wants", "BindsTo", "Upholds", "OnSuccess"];
/// Whatever has one of these start ends all you do. systemd gives these names a meaning of
/// their own, in `systemd.special`.
const ENDS: [&str; 4] = [
    "shutdown.target",
    "sleep.target",
    "rescue.service",
    "emergency.service",
];

/// How often we look whether a job is done, in case we missed the word of it.
const GLANCE: Duration = Duration::from_secs(1);

/// What we could not do without.
pub(super) struct Ours {
    /// This process, which those that started it hold up.
    pub process: u32,
    /// Where your own bus is. Your systemd has it run.
    pub bus: Option<Bus>,
    /// Your files, and this program.
    pub paths: Vec<PathBuf>,
    /// What is mounted, as the kernel has it.
    pub mounts: PathBuf,
}

impl Ours {
    pub fn new(bus: Option<Bus>) -> Ours {
        let paths = [
            env::home_dir(),
            env::current_exe().ok(),
            env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
        ];
        let paths = paths.into_iter().flatten();
        Ours {
            process: std::process::id(),
            bus,
            paths: paths
                .map(|path| path.canonicalize().unwrap_or(path))
                .collect(),
            mounts: "/proc/self/mountinfo".into(),
        }
    }

    /// The units of the mounts that our paths are on, and those that these are on.
    fn mounts(&self) -> zbus::Result<Vec<String>> {
        let table = fs::read(&self.mounts).map_err(|e| zbus::Error::Failure(e.to_string()))?;
        let tops = mounted(&table).map(|(top, _)| top);
        let holds = |top: &PathBuf| self.paths.iter().any(|path| path.starts_with(top));
        Ok(tops.filter(holds).map(|top| mount_unit(&top)).collect())
    }
}

/// The name that systemd gives to the unit of what is mounted here.
fn mount_unit(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let path = path.as_os_str().as_bytes();
    let path = path.strip_prefix(b"/").unwrap_or(path);
    if path.is_empty() {
        return "-.mount".into();
    }
    let mut name = String::new();
    for (i, byte) in path.iter().enumerate() {
        match byte {
            b'/' => name.push('-'),
            b'.' if i > 0 => name.push('.'),
            b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' | b':' | b'_' => name.push(char::from(*byte)),
            _ => name.push_str(&format!("\\x{byte:02x}")),
        }
    }
    name + ".mount"
}

/// Where systemd has a unit on the bus.
fn path_of(name: &str) -> String {
    let mut path = format!("{UNIT_PATHS}/");
    for (i, byte) in name.bytes().enumerate() {
        if byte.is_ascii_alphabetic() || (i > 0 && byte.is_ascii_digit()) {
            path.push(char::from(byte));
        } else {
            path.push_str(&format!("_{byte:02x}"));
        }
    }
    path
}

/// The properties of something.
struct Facts(HashMap<String, OwnedVariant>);

impl Facts {
    fn get(&self, name: &str) -> Option<&Variant<'static>> {
        self.0.get(name).map(|value| &**value)
    }

    fn text(&self, name: &str) -> &str {
        match self.get(name) {
            Some(Variant::Str(text)) => text.as_str(),
            _ => "",
        }
    }

    fn all(&self, name: &str) -> Vec<String> {
        let Some(Variant::Array(all)) = self.get(name) else {
            return Vec::new();
        };
        let texts = all.iter().filter_map(|one| match one {
            Variant::Str(text) => Some(text.to_string()),
            _ => None,
        });
        texts.collect()
    }

    /// Yes, unless it says otherwise.
    fn yes(&self, name: &str) -> bool {
        !matches!(self.get(name), Some(Variant::Bool(false)))
    }

    fn number(&self, name: &str) -> Option<u64> {
        match self.get(name)? {
            Variant::U64(number) => Some(*number),
            Variant::U32(number) => Some(u64::from(*number)),
            Variant::I32(number) => u64::try_from(*number).ok(),
            _ => None,
        }
    }

    fn is_on(&self) -> bool {
        !matches!(self.text("ActiveState"), "inactive" | "failed" | "")
    }

    /// Once it is through, the computer goes off, or systemd ends.
    fn ends_all(&self) -> bool {
        !matches!(self.text("SuccessAction"), "" | "none")
    }

    /// The same, if it does not work out.
    fn ends_all_if_it_fails(&self) -> bool {
        !matches!(self.text("FailureAction"), "" | "none")
    }
}

/// What we could not do without, as units, and why.
struct Needed {
    units: HashMap<String, Ends>,
    /// Those that these were found by.
    processes: Vec<u32>,
}

/// Everything that one look has found out.
type Seen = HashMap<String, Facts>;

/// On a bus, for questions that have to be answered in time.
struct Near<'a> {
    connection: Connection,
    side: Side,
    ours: &'a Ours,
    patience: Patience,
}

impl<'a> Near<'a> {
    async fn open(
        side: Side,
        bus: &Bus,
        ours: &'a Ours,
        patience: Patience,
    ) -> zbus::Result<Near<'a>> {
        let builder = bus().method_timeout(patience.answer);
        Ok(Near {
            connection: within(patience.answer, builder.build()).await?,
            side,
            ours,
            patience,
        })
    }

    async fn facts(&self, name: &str, interface: &str) -> zbus::Result<Facts> {
        let (path, body) = (path_of(name), (interface,));
        let to = Some(SYSTEMD);
        let call =
            self.connection
                .call_method(to, path.as_str(), Some(PROPERTIES), "GetAll", &body);
        Ok(Facts(call.await?.body().deserialize()?))
    }

    async fn unit(&self, name: &str) -> zbus::Result<Facts> {
        self.facts(name, UNIT).await
    }

    /// What it has as one of its kind.
    async fn own(&self, name: &str, kind: Kind) -> zbus::Result<Facts> {
        let kind = match kind {
            Kind::Target | Kind::Device => return Ok(Facts(HashMap::new())),
            Kind::Service => "Service",
            Kind::Timer => "Timer",
            Kind::Socket => "Socket",
            Kind::Path => "Path",
            Kind::Mount => "Mount",
            Kind::Automount => "Automount",
            Kind::Swap => "Swap",
            Kind::Scope => "Scope",
            Kind::Slice => "Slice",
        };
        self.facts(name, &format!("{SYSTEMD}.{kind}")).await
    }

    /// The process that has this name on a bus, if any has.
    async fn owner(connection: &Connection, name: &str) -> zbus::Result<Option<u32>> {
        let (to, interface) = (Some(BUS), Some(BUS));
        let (call, body) = ("GetConnectionUnixProcessID", (name,));
        let reply = connection.call_method(to, BUS_PATH, interface, call, &body);
        match reply.await {
            Ok(reply) => Ok(Some(reply.body().deserialize()?)),
            Err(error) if by_name(&error) == "org.freedesktop.DBus.Error.NameHasNoOwner" => {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// The unit that a process is in, if this systemd has it in one.
    async fn unit_with(&self, process: u32) -> zbus::Result<Option<String>> {
        let (to, interface, body) = (Some(SYSTEMD), Some(MANAGER), (process,));
        let call = "GetUnitByPID";
        let reply = self
            .connection
            .call_method(to, SYSTEMD_PATH, interface, call, &body);
        let path: OwnedObjectPath = match reply.await {
            Ok(reply) => reply.body().deserialize()?,
            Err(error) if by_name(&error) == "org.freedesktop.systemd1.NoUnitForPID" => {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        let (to, interface) = (Some(SYSTEMD), Some(PROPERTIES));
        let reply = self
            .connection
            .call_method(to, path.as_str(), interface, "Get", &(UNIT, "Id"));
        let id: OwnedVariant = reply.await?.body().deserialize()?;
        let id = Facts([("Id".into(), id)].into());
        Ok(Some(id.text("Id").to_owned()))
    }

    async fn needed(&self) -> zbus::Result<Needed> {
        let mut processes = Vec::new();
        for name in NEEDED {
            processes.extend(Near::owner(&self.connection, name).await?);
        }
        if let (Side::System, Some(bus)) = (self.side, &self.ours.bus) {
            let answer = self.patience.answer;
            let yours = within(answer, bus().method_timeout(answer).build()).await?;
            processes.extend(Near::owner(&yours, BUS).await?);
        }
        let mut process = Some(self.ours.process);
        // The first of all is not one that you could do without, but nobody can stop it.
        while let Some(one) = process.filter(|one| *one > 1) {
            processes.push(one);
            process = parent_of(one);
        }
        let mounts = self.ours.mounts()?.into_iter();
        // What mounts one when somebody looks takes it away again when it stops.
        let mounts = mounts.flat_map(|name| [name.replace(".mount", ".automount"), name]);
        let mut units: HashMap<_, _> = mounts.map(|name| (name, Ends::Files)).collect();
        processes.sort_unstable();
        processes.dedup();
        for process in &processes {
            let unit = self.unit_with(*process).await?;
            units.extend(unit.map(|name| (name, Ends::Session)));
        }
        Ok(Needed { units, processes })
    }

    /// All that these lead to, themselves included. `through` says which to go on from.
    async fn follow(
        &self,
        seen: &mut Seen,
        from: impl IntoIterator<Item = String>,
        ways: &[&str],
        through: impl Fn(&Facts) -> bool,
    ) -> zbus::Result<HashSet<String>> {
        let mut left: Vec<String> = from.into_iter().collect();
        let mut all: HashSet<String> = left.iter().cloned().collect();
        while let Some(name) = left.pop() {
            if !seen.contains_key(&name) {
                let facts = self.unit(&name).await?;
                seen.insert(name.clone(), facts);
            }
            let facts = &seen[&name];
            if !through(facts) {
                continue;
            }
            for next in ways.iter().flat_map(|way| facts.all(way)) {
                if all.insert(next.clone()) {
                    left.push(next);
                }
            }
        }
        Ok(all)
    }

    /// What we would lose if all of these stopped, if anything.
    async fn loses(
        &self,
        seen: &Seen,
        needed: &Needed,
        stop: &HashSet<String>,
    ) -> zbus::Result<Option<Ends>> {
        let units = stop.iter().filter_map(|name| needed.units.get(name));
        // The worst of it.
        let worst = units.min_by_key(|ends| **ends != Ends::Session).copied();
        if worst == Some(Ends::Session) {
            return Ok(worst);
        }
        // A login from a terminal is in a unit of its own, and still it is the main process of
        // the one that had the terminal.
        for name in stop {
            if Kind::of(name) == Some(Kind::Service) && seen[name].is_on() {
                let main = self.own(name, Kind::Service).await?.number("MainPID");
                let ours = |main| needed.processes.iter().any(|one| u64::from(*one) == main);
                if main.is_some_and(ours) {
                    return Ok(Some(Ends::Session));
                }
            }
        }
        Ok(worst)
    }

    /// Whether starting these ends all you do, whatever else it does.
    async fn ends_all(
        &self,
        seen: &mut Seen,
        needed: &Needed,
        from: impl IntoIterator<Item = String>,
    ) -> zbus::Result<bool> {
        let start = self.follow(seen, from, &PULLS, |_| true).await?;
        let ends = |name: &String| ENDS.contains(&name.as_str()) || seen[name].ends_all();
        if start.iter().any(ends) {
            return Ok(true);
        }
        let ways = ["Conflicts", "ConflictedBy"];
        let against = start
            .iter()
            .flat_map(|name| ways.map(|way| seen[name].all(way)));
        let against: Vec<String> = against.flatten().collect();
        let stop = self.follow(seen, against, &STOPS, |_| true).await?;
        Ok(self.loses(seen, needed, &stop).await?.is_some())
    }

    /// What stands between you and this, and how many others would come or go with it.
    async fn guard(&self, name: &str, act: Act) -> zbus::Result<(Guard, usize)> {
        let needed = self.needed().await?;
        let mut seen = Seen::new();
        let first = || [name.to_owned()];
        let (mut guard, mut along) = (Guard::Free, 0);
        // Those that may fail by it.
        let mut risky = vec![name.to_owned()];
        if act == Act::Start {
            if self.ends_all(&mut seen, &needed, first()).await? {
                return Ok((Guard::Sealed, 0));
            }
            // What it needs is mostly there already, and that is no news.
            let off = |facts: &Facts| !facts.is_on() && facts.text("LoadState") == "loaded";
            let new = self.follow(&mut seen, first(), &PULLS, off).await?;
            let new = new.into_iter().filter(|other| other != name);
            let new: Vec<String> = new.filter(|other| off(&seen[other])).collect();
            if Kind::of(name) == Some(Kind::Target) {
                along = new.len();
            }
            risky.extend(new);
        } else {
            let stop = self.follow(&mut seen, first(), &STOPS, |_| true).await?;
            let on = stop.iter().filter(|other| seen[*other].is_on()).cloned();
            let on: Vec<String> = on.collect();
            along = on.iter().filter(|other| *other != name).count();
            // That it was told to stop counts as success, and has others start.
            let then: Vec<String> = on
                .iter()
                .flat_map(|name| seen[name].all("OnSuccess"))
                .collect();
            if on.iter().any(|name| seen[name].ends_all())
                || self.ends_all(&mut seen, &needed, then).await?
            {
                return Ok((Guard::Sealed, along));
            }
            let loses = self.loses(&seen, &needed, &stop).await?;
            guard = loses.map_or(Guard::Free, Guard::Covered);
            risky.extend(on);
        }
        if guard == Guard::Free {
            let mut then = Vec::new();
            // A target never fails, and many have a rescue shell start if what is in them does.
            if Kind::of(name) != Some(Kind::Target) {
                then = seen[name].all("OnFailure");
            }
            if risky.iter().any(|name| seen[name].ends_all_if_it_fails())
                || self.ends_all(&mut seen, &needed, then).await?
            {
                guard = Guard::Covered(Ends::Computer);
            }
        }
        Ok((guard, along))
    }

    async fn details(&self, id: &UnitId) -> zbus::Result<Details> {
        let name = &id.name;
        let kind = Kind::of(name).unwrap_or(Kind::Service);
        let unit = self.unit(name).await?;
        let own = self.own(name, kind).await?;
        let on = unit.is_on();
        let act = if on { Act::Stop } else { Act::Start };
        let (guard, along) = match kind {
            // There is nothing to guard.
            Kind::Device => (Guard::Free, 0),
            _ => self.guard(name, act).await.unwrap_or_else(|error| {
                tracing::warn!("nobody knows what hangs on {name}: {error}");
                (Guard::Covered(Ends::Unknown), 0)
            }),
        };
        let id_of_it = unit.text("Id");
        let mut also = unit.all("Names");
        also.retain(|other| other != name && other != id_of_it);
        also.sort();
        let started_by = unit.all("TriggeredBy");
        let wanted = ["WantedBy", "RequiredBy"].map(|way| unit.all(way));
        let starts = match (unit.text("UnitFileState"), id.side) {
            ("enabled" | "enabled-runtime", Side::System) => Some(Starts::WithComputer),
            ("enabled" | "enabled-runtime", Side::Yours) => Some(Starts::WhenYouLogIn),
            ("disabled" | "static" | "linked", _)
                if started_by.is_empty() && wanted.iter().all(Vec::is_empty) =>
            {
                Some(Starts::ByItself)
            }
            _ => None,
        };
        let known = |number: u64| (number != u64::MAX && number != 0).then_some(number);
        let file = unit.text("FragmentPath");
        Ok(Details {
            about: unit.text("Description").to_owned(),
            also,
            since: unit
                .number("ActiveEnterTimestamp")
                .filter(|_| on)
                .and_then(known)
                .and_then(|at| since(at, &ZonedDateTime::now())),
            failed: (unit.text("ActiveState") == "failed").then(|| failure(&own)),
            memory: own.number("MemoryCurrent").and_then(known),
            process: own
                .number("MainPID")
                .and_then(known)
                .and_then(|pid| u32::try_from(pid).ok()),
            starts,
            started_by,
            file: (!file.is_empty()).then(|| file.to_owned()),
            can_start: unit.yes("CanStart"),
            can_stop: unit.yes("CanStop"),
            guard,
            along,
            made_up: false,
        })
    }

    /// How it went, by how the unit is now.
    async fn outcome(&self, wish: &Wish, result: &str) -> zbus::Result<Outcome> {
        let name = &wish.id.name;
        let kind = Kind::of(name).unwrap_or(Kind::Service);
        let unit = self.unit(name).await?;
        let own = self.own(name, kind).await?;
        let failed = unit.text("ActiveState") == "failed";
        let why = match result {
            "dependency" => Why::Needs,
            "canceled" => Why::Overtaken,
            "skipped" | "assert" => Why::Conditions,
            _ if wish.act == Act::Stop => {
                if unit.is_on() {
                    Why::Other
                } else if own.text("Result") == "timeout" {
                    return Ok(Outcome::Killed);
                } else {
                    return self.comes_back(&unit).await;
                }
            }
            _ if failed || result == "failed" => failure(&own),
            "timeout" => Why::TooSlow,
            "done" if !unit.is_on() && !unit.yes("ConditionResult") => Why::Conditions,
            "done" => return Ok(Outcome::Done),
            _ => Why::Other,
        };
        Ok(Outcome::Failed(why))
    }

    /// It is off, but something else may be waiting to start it.
    async fn comes_back(&self, unit: &Facts) -> zbus::Result<Outcome> {
        let mut others = Vec::new();
        for other in unit.all("TriggeredBy") {
            if self.unit(&other).await?.is_on() {
                others.push(other);
            }
        }
        Ok(if others.is_empty() {
            Outcome::Done
        } else {
            Outcome::ComesBack(others)
        })
    }
}

/// Why something of this kind has failed.
fn failure(own: &Facts) -> Why {
    match own.text("Result") {
        "exit-code" => match own.number("ExecMainStatus") {
            // Something that was to run before or after it has.
            None | Some(0) => Why::Other,
            Some(error) => Why::Program(error as i32),
        },
        "signal" | "core-dump" | "watchdog" | "oom-kill" => Why::Crashed,
        "timeout" => Why::TooSlow,
        "start-limit-hit" => Why::TooOften,
        _ => Why::Other,
    }
}

/// Microseconds as systemd counts them: the time of a day like today, or else the date.
fn since(at: u64, now: &ZonedDateTime) -> Option<String> {
    let at = Timestamp::from_microsecond(i64::try_from(at).ok()?).ok()?;
    let at = at.to_zoned_datetime(now.time_zone().clone());
    let format = if at.date() == now.date() {
        "%H:%M"
    } else if at.year() == now.year() {
        "%-d %B"
    } else {
        "%-d %B %Y"
    };
    Some(at.strftime(format).to_string())
}

/// Look at whichever you ask for last, until nobody asks any more.
pub(super) fn look(
    side: Side,
    bus: &Bus,
    ours: &Ours,
    patience: Patience,
    inbox: &mpsc::Receiver<UnitId>,
    news: &channel::Sender<News>,
) {
    let mut near: Option<Near<'_>> = None;
    loop {
        let asked = match near {
            None => inbox
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            Some(_) => inbox.recv_timeout(patience.linger),
        };
        let mut id = match asked {
            Ok(id) => id,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                near = None;
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        while let Ok(later) = inbox.try_recv() {
            id = later;
        }
        let looked = zbus::block_on(async {
            if near.is_none() {
                near = Some(Near::open(side, bus, ours, patience).await?);
            }
            match &near {
                Some(near) => near.details(&id).await,
                None => Err(zbus::Error::Failure("no connection".into())),
            }
        });
        let told = match looked {
            Ok(details) => News::About(id, Box::new(details)),
            Err(error) => {
                tracing::warn!("nothing is known of {}: {error}", id.name);
                near = None;
                News::Unknown(id)
            }
        };
        if news.send(told).is_err() {
            return;
        }
    }
}

/// Have it done, and wait until it is. polkit may ask for your signature, which takes as long
/// as you do.
pub(super) fn switch(bus: &Bus, ours: &Ours, patience: Patience, wish: &Wish) -> Outcome {
    zbus::block_on(async {
        let silent = |error: zbus::Error| {
            tracing::warn!("systemd was not asked for anything: {error}");
            Outcome::Failed(Why::Silent)
        };
        match ready(bus, ours, patience, wish).await {
            Ok(Ok((near, far))) => far.switch(&near, wish).await,
            Ok(Err(why)) => Outcome::Failed(why),
            Err(error) => silent(error),
        }
    })
}

/// Look again whether you may, as much may have happened since you were told.
async fn ready<'a>(
    bus: &Bus,
    ours: &'a Ours,
    patience: Patience,
    wish: &Wish,
) -> zbus::Result<Result<(Near<'a>, Far), Why>> {
    // It has to listen for a while before anything happens.
    let far = Far::open(bus, patience).await?;
    let near = Near::open(wish.id.side, bus, ours, patience).await?;
    let unit = near.unit(&wish.id.name).await?;
    if unit.text("LoadState") == "not-found" && !unit.is_on() {
        return Ok(Err(Why::Gone));
    }
    let guard = near.guard(&wish.id.name, wish.act).await;
    let guard = guard.map(|(guard, _)| guard).unwrap_or_else(|error| {
        tracing::warn!("nobody knows what hangs on {}: {error}", wish.id.name);
        Guard::Covered(Ends::Unknown)
    });
    Ok(match guard {
        Guard::Sealed => Err(Why::Sealed),
        Guard::Covered(ends) if !wish.lifted => Err(Why::Covered(ends)),
        Guard::Free | Guard::Covered(_) => Ok((near, far)),
    })
}

/// On a bus, for what may take any time.
struct Far {
    systemd: Proxy<'static>,
    /// It says which jobs have ended. Somebody always has to read it, or once there are many they
    /// hold up everything else on this connection.
    ended: MessageStream,
}

impl Far {
    async fn open(bus: &Bus, patience: Patience) -> zbus::Result<Far> {
        let opening = async {
            let connection = bus().build().await?;
            let ended = MatchRule::builder()
                .msg_type(Type::Signal)
                .sender(SYSTEMD)
                .interface(MANAGER)
                .member("JobRemoved")
                .build()?;
            let ended = MessageStream::for_match_rule(ended, &connection, None).await?;
            let systemd: Proxy<'static> = zbus::proxy::Builder::new(&connection)
                .destination(SYSTEMD)
                .path(SYSTEMD_PATH)
                .interface(MANAGER)
                .cache_properties(CacheProperties::No)
                .build()
                .await?;
            systemd.call::<_, _, ()>("Subscribe", &()).await?;
            Ok(Far { systemd, ended })
        };
        within(patience.answer, opening).await
    }

    async fn switch(mut self, near: &Near<'_>, wish: &Wish) -> Outcome {
        let call = match wish.act {
            Act::Start => "StartUnit",
            Act::Stop => "StopUnit",
            Act::Restart => "RestartUnit",
        };
        let name = &wish.id.name;
        tracing::info!("asking systemd: {call} {name}");
        let ask = MethodFlags::ALLOW_INTERACTIVE_AUTH;
        let body = (name, "replace");
        let mut results = HashMap::new();
        // You may think about your signature for long, and many other jobs end meanwhile. Ours
        // may too, before we know which it is.
        let job = {
            let (systemd, ended) = (&self.systemd, &mut self.ended);
            let job = systemd.call_with_flags::<_, _, OwnedObjectPath>(call, ask, &body);
            let (mut job, mut open) = (pin!(job), true);
            poll_fn(|cx| {
                while open && let Poll::Ready(signal) = Pin::new(&mut *ended).poll_next(cx) {
                    match signal {
                        Some(signal) => results.extend(signal.and_then(|one| result_of(&one)).ok()),
                        None => open = false,
                    }
                }
                job.as_mut().poll(cx)
            })
            .await
        };
        let job = match job {
            Ok(Some(job)) => job,
            Ok(None) => return Outcome::Failed(Why::Lost),
            Err(error) => {
                tracing::warn!("{call} {name}: {error}");
                return Outcome::Failed(why(&error));
            }
        };
        let result = match results.remove(&job) {
            Some(result) => Ok(result),
            None => self.wait_for(&job, near, name).await,
        };
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                tracing::warn!("nobody knows what became of {name}: {error}");
                return Outcome::Failed(Why::Lost);
            }
        };
        tracing::info!("{call} {name}: {result}");
        let outcome = near.outcome(wish, &result).await;
        outcome.unwrap_or_else(|error| {
            tracing::warn!("nobody knows what became of {name}: {error}");
            Outcome::Failed(Why::Lost)
        })
    }

    /// How a job has ended, in systemd's word for it.
    async fn wait_for(
        &mut self,
        job: &OwnedObjectPath,
        near: &Near<'_>,
        name: &str,
    ) -> zbus::Result<String> {
        let mut gone = false;
        loop {
            let ended = &mut self.ended;
            let next = async { Ok(poll_fn(|cx| Pin::new(&mut *ended).poll_next(cx)).await) };
            match within(GLANCE, next).await {
                Ok(Some(signal)) => {
                    let (other, result) = result_of(&signal?)?;
                    if other == *job {
                        return Ok(result);
                    }
                }
                Ok(None) => return Err(zbus::Error::Failure("the connection is gone".into())),
                // For one second more it may still be on its way.
                Err(_) if gone => return Ok("done".into()),
                Err(_) => {
                    let unit = near.unit(name).await?;
                    let at = match unit.get("Job") {
                        Some(Variant::Structure(at)) => at.fields().get(1),
                        _ => None,
                    };
                    let there = match at {
                        Some(Variant::ObjectPath(path)) => path.as_str() == job.as_str(),
                        _ => false,
                    };
                    gone = !there;
                }
            }
        }
    }
}

/// Which job has ended, and how.
fn result_of(signal: &Message) -> zbus::Result<(OwnedObjectPath, String)> {
    let body = signal.body();
    let (_, job, _, result): (u32, OwnedObjectPath, String, String) = body.deserialize()?;
    Ok((job, result))
}

fn why(error: &zbus::Error) -> Why {
    match &*by_name(error) {
        "org.freedesktop.DBus.Error.AccessDenied" => Why::NotAllowed,
        "org.freedesktop.DBus.Error.InteractiveAuthorizationRequired" => Why::NobodyAsks,
        "org.freedesktop.systemd1.NoSuchUnit" => Why::Gone,
        // It went while it had our question.
        "org.freedesktop.DBus.Error.NoReply" | "" => Why::Lost,
        _ => Why::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::fake::Fake;
    use std::{
        collections::BTreeMap,
        sync::{Arc, Mutex},
        thread::sleep,
        time::Instant,
    };
    use zbus::{DBusError, connection::Builder, interface};

    /// How long something may take, if nothing is broken.
    const LONG: Duration = Duration::from_secs(30);

    #[derive(Debug, DBusError)]
    #[zbus(prefix = "org.freedesktop")]
    enum Refusal {
        #[zbus(error)]
        ZBus(zbus::Error),
        #[zbus(name = "DBus.Error.AccessDenied")]
        Denied(String),
        #[zbus(name = "DBus.Error.InteractiveAuthorizationRequired")]
        Challenge(String),
        #[zbus(name = "systemd1.NoUnitForPID")]
        NoUnit(String),
    }

    /// What becomes of a unit that it is asked to switch.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Mood {
        Fine,
        Denies,
        NobodyAsks,
        /// It never answers anything again.
        Hangs,
        /// It thinks for so long about whether you may, while many other jobs end.
        Thinks(Duration),
        /// The job ends like this, and the unit's program so.
        Ends(&'static str, &'static str),
        /// It is done, but nobody hears of that.
        Mute,
    }

    #[derive(Debug, Clone, Default)]
    struct One {
        on: bool,
        failed: bool,
        /// What its file says, such as `Requires`.
        says: Vec<(&'static str, &'static str)>,
        ends_all: bool,
        halts_if_it_fails: bool,
        /// Its main process.
        main: u32,
        result: &'static str,
    }

    struct Computer {
        units: BTreeMap<String, One>,
        mood: Mood,
        /// Which unit each process is in.
        processes: HashMap<u32, String>,
        /// What it was asked to do.
        told: Vec<String>,
        /// Whether a job runs.
        job: bool,
    }

    impl Computer {
        /// Those whose file says this of the other.
        fn saying(&self, way: &str, of: &str) -> Vec<String> {
            let units = self.units.iter();
            let units = units.filter(|(_, one)| one.says.contains(&(way, leaked(of))));
            units.map(|(name, _)| name.clone()).collect()
        }

        fn said(&self, way: &str, by: &str) -> Vec<String> {
            let says = self.units[by].says.iter();
            let says = says.filter(|(other, _)| *other == way);
            says.map(|(_, what)| (*what).to_owned()).collect()
        }
    }

    fn leaked(text: &str) -> &'static str {
        text.to_owned().leak()
    }

    type Shared = Arc<Mutex<Computer>>;

    struct Systemd(Shared);

    impl Systemd {
        async fn hang(&self) {
            if self.0.lock().unwrap().mood == Mood::Hangs {
                std::future::pending::<()>().await;
            }
        }

        async fn switch(
            &self,
            (call, name): (&str, String),
            connection: &Connection,
        ) -> Result<OwnedObjectPath, Refusal> {
            self.hang().await;
            let mood = {
                let mut computer = self.0.lock().unwrap();
                computer.told.push(format!("{call} {name}"));
                computer.mood
            };
            match mood {
                Mood::Denies => return Err(Refusal::Denied("no".into())),
                Mood::NobodyAsks => return Err(Refusal::Challenge("who".into())),
                Mood::Thinks(time) => {
                    let other = OwnedObjectPath::try_from("/org/freedesktop/systemd1/job/6");
                    let body = (6u32, other.unwrap(), "other.service", "done");
                    for _ in 0..300 {
                        let to = None::<zbus::names::BusName<'_>>;
                        let signal = (SYSTEMD_PATH, MANAGER, "JobRemoved");
                        let (path, interface, member) = signal;
                        let sent = connection.emit_signal(to, path, interface, member, &body);
                        sent.await.unwrap();
                    }
                    sleep(time);
                }
                _ => {}
            }
            self.0.lock().unwrap().job = true;
            let (units, connection) = (Arc::clone(&self.0), connection.clone());
            let call = call.to_owned();
            std::thread::spawn(move || {
                // As if it took a while.
                sleep(Duration::from_millis(30));
                let result = {
                    let mut computer = units.lock().unwrap();
                    computer.job = false;
                    let one = computer.units.get_mut(&name).unwrap();
                    let (result, own) = match mood {
                        Mood::Ends(result, own) => (result, own),
                        _ => ("done", "success"),
                    };
                    one.result = own;
                    one.failed = own != "success";
                    one.on = call != "StopUnit" && result == "done" && !one.failed;
                    result
                };
                if mood != Mood::Mute {
                    let to = None::<zbus::names::BusName<'_>>;
                    let body = (7u32, job(), &name, result);
                    let sent =
                        connection.emit_signal(to, SYSTEMD_PATH, MANAGER, "JobRemoved", &body);
                    zbus::block_on(sent).unwrap();
                }
            });
            Ok(job())
        }
    }

    fn job() -> OwnedObjectPath {
        OwnedObjectPath::try_from("/org/freedesktop/systemd1/job/7").unwrap()
    }

    #[interface(name = "org.freedesktop.systemd1.Manager")]
    impl Systemd {
        async fn subscribe(&self) {
            self.hang().await;
        }

        #[zbus(name = "GetUnitByPID")]
        async fn unit_with(&self, process: u32) -> Result<OwnedObjectPath, Refusal> {
            let computer = self.0.lock().unwrap();
            let none = || Refusal::NoUnit("none".into());
            let name = computer.processes.get(&process).ok_or_else(none)?;
            Ok(OwnedObjectPath::try_from(path_of(name)).unwrap())
        }

        async fn start_unit(
            &self,
            name: String,
            mode: String,
            #[zbus(connection)] connection: &Connection,
        ) -> Result<OwnedObjectPath, Refusal> {
            assert_eq!(mode, "replace");
            self.switch(("StartUnit", name), connection).await
        }

        async fn stop_unit(
            &self,
            name: String,
            mode: String,
            #[zbus(connection)] connection: &Connection,
        ) -> Result<OwnedObjectPath, Refusal> {
            assert_eq!(mode, "replace");
            self.switch(("StopUnit", name), connection).await
        }

        async fn restart_unit(
            &self,
            name: String,
            mode: String,
            #[zbus(connection)] connection: &Connection,
        ) -> Result<OwnedObjectPath, Refusal> {
            assert_eq!(mode, "replace");
            self.switch(("RestartUnit", name), connection).await
        }
    }

    /// One of its units, by what `org.freedesktop.systemd1(5)` says of their properties.
    struct Loaded(String, Shared);

    impl Loaded {
        fn one(&self) -> One {
            self.1.lock().unwrap().units[&self.0].clone()
        }

        fn said(&self, way: &str) -> Vec<String> {
            self.1.lock().unwrap().said(way, &self.0)
        }

        /// What the files of others say of it.
        fn of_it(&self, way: &str) -> Vec<String> {
            self.1.lock().unwrap().saying(way, &self.0)
        }
    }

    #[interface(name = "org.freedesktop.systemd1.Unit")]
    impl Loaded {
        #[zbus(property)]
        fn id(&self) -> String {
            self.0.clone()
        }
        #[zbus(property)]
        fn names(&self) -> Vec<String> {
            vec!["another.service".into(), self.0.clone()]
        }
        #[zbus(property)]
        fn description(&self) -> String {
            format!("The {}", self.0)
        }
        #[zbus(property)]
        fn load_state(&self) -> String {
            "loaded".into()
        }
        #[zbus(property)]
        fn active_state(&self) -> String {
            let one = self.one();
            let state = match (one.on, one.failed) {
                (true, _) => "active",
                (_, true) => "failed",
                _ => "inactive",
            };
            state.into()
        }
        #[zbus(property)]
        fn unit_file_state(&self) -> String {
            "enabled".into()
        }
        #[zbus(property)]
        fn fragment_path(&self) -> String {
            format!("/etc/systemd/system/{}", self.0)
        }
        #[zbus(property)]
        fn success_action(&self) -> String {
            let ends_all = self.one().ends_all;
            if ends_all { "poweroff-force" } else { "none" }.into()
        }
        #[zbus(property)]
        fn failure_action(&self) -> String {
            let halts = self.one().halts_if_it_fails;
            if halts { "halt" } else { "none" }.into()
        }
        #[zbus(property)]
        fn on_success(&self) -> Vec<String> {
            self.said("OnSuccess")
        }
        #[zbus(property)]
        fn on_failure(&self) -> Vec<String> {
            self.said("OnFailure")
        }
        #[zbus(property)]
        fn can_stop(&self) -> bool {
            self.0 != "init.scope"
        }
        #[zbus(property)]
        fn condition_result(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn job(&self) -> (u32, OwnedObjectPath) {
            if self.1.lock().unwrap().job {
                (7, job())
            } else {
                (0, OwnedObjectPath::try_from("/").unwrap())
            }
        }
        #[zbus(property)]
        fn requires(&self) -> Vec<String> {
            self.said("Requires")
        }
        #[zbus(property)]
        fn required_by(&self) -> Vec<String> {
            self.of_it("Requires")
        }
        #[zbus(property)]
        fn wants(&self) -> Vec<String> {
            self.said("Wants")
        }
        #[zbus(property)]
        fn slice_of(&self) -> Vec<String> {
            self.of_it("Slice")
        }
        #[zbus(property)]
        fn consists_of(&self) -> Vec<String> {
            self.of_it("PartOf")
        }
        #[zbus(property)]
        fn bound_by(&self) -> Vec<String> {
            self.of_it("BindsTo")
        }
        #[zbus(property)]
        fn conflicts(&self) -> Vec<String> {
            self.said("Conflicts")
        }
        #[zbus(property)]
        fn conflicted_by(&self) -> Vec<String> {
            self.of_it("Conflicts")
        }
        #[zbus(property)]
        fn triggered_by(&self) -> Vec<String> {
            self.of_it("Triggers")
        }
    }

    /// And what a service has besides.
    struct Service(String, Shared);

    #[interface(name = "org.freedesktop.systemd1.Service")]
    impl Service {
        #[zbus(property)]
        fn result(&self) -> String {
            self.1.lock().unwrap().units[&self.0].result.into()
        }
        #[zbus(property)]
        fn exec_main_status(&self) -> i32 {
            3
        }
        #[zbus(property, name = "MainPID")]
        fn main_pid(&self) -> u32 {
            self.1.lock().unwrap().units[&self.0].main
        }
        #[zbus(property)]
        fn memory_current(&self) -> u64 {
            u64::MAX
        }
    }

    /// What those of another kind have besides.
    macro_rules! kinds {
        ($($kind:ident $interface:literal)*) => {$(
            struct $kind;

            #[interface(name = $interface)]
            impl $kind {
                #[zbus(property)]
                fn result(&self) -> String {
                    "success".into()
                }
            }
        )*};
    }

    kinds! {
        Automount "org.freedesktop.systemd1.Automount"
        Mount "org.freedesktop.systemd1.Mount"
        Scope "org.freedesktop.systemd1.Scope"
        Slice "org.freedesktop.systemd1.Slice"
        Socket "org.freedesktop.systemd1.Socket"
    }

    /// The lines of a unit's file that count here.
    type Says = &'static [(&'static str, &'static str)];

    /// A computer that is none: this process is a display manager's, on a bus of its own.
    const UNITS: [(&str, bool, Says); 28] = [
        (
            "cups.service",
            true,
            &[("Requires", "sysinit.target"), ("Slice", "system.slice")],
        ),
        ("cups.socket", true, &[("Triggers", "cups.service")]),
        ("browsed.service", true, &[("BindsTo", "cups.service")]),
        ("tea.service", false, &[("Requires", "sysinit.target")]),
        ("sysinit.target", true, &[("Conflicts", "shutdown.target")]),
        ("system.slice", true, &[]),
        ("user.slice", true, &[]),
        ("user-1000.slice", true, &[("Slice", "user.slice")]),
        ("session-2.scope", true, &[("Slice", "user-1000.slice")]),
        ("dbus.socket", true, &[]),
        (
            "dbus.service",
            true,
            &[
                ("Requires", "dbus.socket"),
                ("Requires", "sysinit.target"),
                ("Conflicts", "shutdown.target"),
            ],
        ),
        ("home.mount", true, &[]),
        ("media-usb.mount", true, &[]),
        ("home.automount", true, &[("Triggers", "home.mount")]),
        // Our terminal was its, before somebody logged in.
        ("getty@tty1.service", true, &[("Slice", "getty.slice")]),
        ("getty.slice", true, &[]),
        (
            "greeter.service",
            false,
            &[("Conflicts", "getty@tty1.service")],
        ),
        (
            "backup.service",
            true,
            &[("OnSuccess", "poweroff.target"), ("PartOf", "jobs.target")],
        ),
        ("jobs.target", true, &[]),
        ("install.service", false, &[]),
        ("fragile.service", true, &[("OnFailure", "poweroff.target")]),
        ("shutdown.target", false, &[]),
        ("sleep.target", false, &[]),
        ("suspend.service", false, &[("Requires", "sleep.target")]),
        (
            "poweroff.target",
            false,
            &[("Requires", "poweroff.service")],
        ),
        ("poweroff.service", false, &[]),
        // As the console of a server might.
        ("getty.service", false, &[("Conflicts", "session-2.scope")]),
        (
            "dinner.target",
            false,
            &[
                ("Wants", "tea.service"),
                ("Wants", "cups.service"),
                ("Wants", "cake.service"),
            ],
        ),
    ];

    struct Test {
        bus: Bus,
        computer: Shared,
        ours: Ours,
        _fake: Fake,
        _theirs: Connection,
        _mounts: tempfile::TempDir,
    }

    impl Test {
        fn new() -> Test {
            let fake = Fake::start();
            let own = std::process::id();
            let mut units: BTreeMap<String, One> = UNITS
                .map(|(name, on, says)| {
                    let says = says.to_vec();
                    let ends_all = name == "poweroff.service";
                    let one = One {
                        on,
                        says,
                        ends_all,
                        halts_if_it_fails: name == "install.service",
                        main: match name {
                            "getty@tty1.service" => parent_of(own).unwrap(),
                            _ => 1184,
                        },
                        result: "success",
                        ..One::default()
                    };
                    (name.to_owned(), one)
                })
                .into();
            units.insert("cake.service".into(), One::default());
            let parent = parent_of(own).unwrap();
            // The bus is this process, and its parent started the session.
            let processes = [
                (own, "dbus.service".to_owned()),
                (parent, "session-2.scope".into()),
            ];
            let computer = Arc::new(Mutex::new(Computer {
                units,
                mood: Mood::Fine,
                processes: processes.into(),
                told: Vec::new(),
                job: false,
            }));
            let mut builder = Builder::address(&*fake.address)
                .serve_at(SYSTEMD_PATH, Systemd(Arc::clone(&computer)));
            let names: Vec<String> = computer.lock().unwrap().units.keys().cloned().collect();
            for name in names {
                let path = path_of(&name);
                builder = builder.serve_at(path.clone(), Loaded(name.clone(), computer.clone()));
                builder = match Kind::of(&name) {
                    Some(Kind::Service) => builder.serve_at(path, Service(name, computer.clone())),
                    Some(Kind::Automount) => builder.serve_at(path, Automount),
                    Some(Kind::Mount) => builder.serve_at(path, Mount),
                    Some(Kind::Scope) => builder.serve_at(path, Scope),
                    Some(Kind::Slice) => builder.serve_at(path, Slice),
                    Some(Kind::Socket) => builder.serve_at(path, Socket),
                    _ => builder,
                };
            }
            let theirs = zbus::block_on(builder.name(SYSTEMD).build()).unwrap();
            let mounts = tempfile::tempdir().unwrap();
            let table = mounts.path().join("mountinfo");
            let line = |at: &str| format!("1 1 0:1 / {at} rw - ext4 /dev/x rw\n");
            fs::write(&table, ["/", "/home", "/media/usb"].map(line).concat()).unwrap();
            let address = fake.address.clone();
            Test {
                bus: Arc::new(move || Builder::address(&*address)),
                computer,
                ours: Ours {
                    process: own,
                    bus: None,
                    paths: vec!["/home/me".into()],
                    mounts: table,
                },
                _fake: fake,
                _theirs: theirs,
                _mounts: mounts,
            }
        }

        fn patience(&self) -> Patience {
            super::super::USUAL
        }

        fn feel(&self, mood: Mood) {
            self.computer.lock().unwrap().mood = mood;
        }

        fn details(&self, name: &str) -> Details {
            let id = id(name);
            zbus::block_on(async {
                let near = Near::open(id.side, &self.bus, &self.ours, self.patience());
                near.await.unwrap().details(&id).await.unwrap()
            })
        }

        fn ask(&self, act: Act, name: &str, lifted: bool) -> Outcome {
            let id = id(name);
            let wish = Wish { id, act, lifted };
            switch(&self.bus, &self.ours, self.patience(), &wish)
        }

        fn told(&self) -> Vec<String> {
            std::mem::take(&mut self.computer.lock().unwrap().told)
        }
    }

    fn id(name: &str) -> UnitId {
        UnitId {
            side: Side::System,
            name: name.into(),
        }
    }

    /// By what hangs on it, whatever it is called.
    #[test]
    fn what_the_session_hangs_on_has_a_cover() {
        use Ends::{Files, Session};
        let test = Test::new();
        for (name, guard, along) in [
            ("cups.service", Guard::Free, 1),
            ("media-usb.mount", Guard::Free, 0),
            ("dbus.service", Guard::Covered(Session), 0),
            ("dbus.socket", Guard::Covered(Session), 1),
            ("sysinit.target", Guard::Covered(Session), 3),
            ("session-2.scope", Guard::Covered(Session), 0),
            ("user.slice", Guard::Covered(Session), 2),
            ("system.slice", Guard::Free, 2),
            ("home.mount", Guard::Covered(Files), 0),
            ("home.automount", Guard::Covered(Files), 0),
            ("tea.service", Guard::Free, 0),
            ("getty@tty1.service", Guard::Covered(Session), 0),
            ("getty.slice", Guard::Covered(Session), 1),
            ("greeter.service", Guard::Sealed, 0),
            // By what comes after them, or if they fail.
            ("backup.service", Guard::Sealed, 0),
            ("jobs.target", Guard::Sealed, 1),
            ("install.service", Guard::Covered(Ends::Computer), 0),
            ("fragile.service", Guard::Covered(Ends::Computer), 0),
            // Those that would end it by starting.
            ("poweroff.target", Guard::Sealed, 0),
            ("poweroff.service", Guard::Sealed, 0),
            ("shutdown.target", Guard::Sealed, 0),
            ("suspend.service", Guard::Sealed, 0),
            ("getty.service", Guard::Sealed, 0),
            // Cups is there already.
            ("dinner.target", Guard::Free, 2),
        ] {
            let details = test.details(name);
            assert_eq!((details.guard, details.along), (guard, along), "{name}");
        }
        assert!(test.told().is_empty());
    }

    #[test]
    fn it_looks_closely() {
        let test = Test::new();
        let details = test.details("cups.service");
        assert_eq!(details.about, "The cups.service");
        assert_eq!(details.also, ["another.service"]);
        assert_eq!(details.started_by, ["cups.socket"]);
        assert_eq!(details.process, Some(1184));
        assert_eq!(details.memory, None, "nobody counts it");
        assert_eq!(details.starts, Some(Starts::WithComputer));
        assert_eq!(details.file.unwrap(), "/etc/systemd/system/cups.service");
        assert!(details.can_stop && details.can_start);
    }

    /// Nobody can tell what hangs on anything then.
    #[test]
    fn without_an_answer_the_cover_is_on() {
        let mut test = Test::new();
        test.ours.mounts = "/nowhere".into();
        let unknown = Guard::Covered(Ends::Unknown);
        assert_eq!(test.details("cups.service").guard, unknown);
        let covered = Outcome::Failed(Why::Covered(Ends::Unknown));
        assert_eq!(test.ask(Act::Stop, "cups.service", false), covered);
        assert!(test.told().is_empty());
        let stopped = test.ask(Act::Stop, "cups.service", true);
        assert_eq!(stopped, Outcome::ComesBack(vec!["cups.socket".into()]));
    }

    /// What counts is how things are as you press.
    #[test]
    fn a_cover_counts_even_if_you_have_not_seen_it() {
        let test = Test::new();
        let covered = Outcome::Failed(Why::Covered(Ends::Session));
        assert_eq!(test.ask(Act::Stop, "dbus.socket", false), covered);
        assert_eq!(test.ask(Act::Restart, "dbus.socket", false), covered);
        for lifted in [false, true] {
            let sealed = Outcome::Failed(Why::Sealed);
            assert_eq!(test.ask(Act::Start, "poweroff.target", lifted), sealed);
        }
        assert!(test.told().is_empty());
        assert_eq!(test.ask(Act::Stop, "dbus.socket", true), Outcome::Done);
        assert_eq!(test.told(), ["StopUnit dbus.socket"]);
    }

    #[test]
    fn it_says_what_came_of_it() {
        use Act::{Restart, Start, Stop};
        let test = Test::new();
        let failed = Outcome::Failed;
        for (mood, act, name, outcome) in [
            (Mood::Fine, Restart, "browsed.service", Outcome::Done),
            (Mood::Fine, Stop, "browsed.service", Outcome::Done),
            (Mood::Denies, Start, "tea.service", failed(Why::NotAllowed)),
            (
                Mood::NobodyAsks,
                Start,
                "tea.service",
                failed(Why::NobodyAsks),
            ),
            (
                Mood::Ends("dependency", "success"),
                Start,
                "tea.service",
                failed(Why::Needs),
            ),
            (
                Mood::Ends("canceled", "success"),
                Start,
                "tea.service",
                failed(Why::Overtaken),
            ),
            (
                Mood::Ends("failed", "exit-code"),
                Start,
                "tea.service",
                failed(Why::Program(3)),
            ),
            (
                Mood::Ends("failed", "signal"),
                Start,
                "tea.service",
                failed(Why::Crashed),
            ),
            (
                Mood::Ends("done", "start-limit-hit"),
                Start,
                "tea.service",
                failed(Why::TooOften),
            ),
            (
                Mood::Ends("done", "timeout"),
                Stop,
                "media-usb.mount",
                Outcome::Done,
            ),
            (
                Mood::Ends("done", "timeout"),
                Stop,
                "cups.service",
                Outcome::Killed,
            ),
        ] {
            test.feel(mood);
            assert_eq!(test.ask(act, name, false), outcome, "{mood:?} {name}");
        }
    }

    /// Your signature takes as long as you do, but whether anybody is there shows soon.
    #[test]
    fn it_waits_for_you_but_not_for_a_systemd_that_hangs() {
        let test = Test::new();
        let patience = Patience {
            answer: Duration::from_millis(500),
            ..test.patience()
        };
        let ask = |act, name| {
            let wish = Wish {
                id: id(name),
                act,
                lifted: false,
            };
            switch(&test.bus, &test.ours, patience, &wish)
        };
        test.feel(Mood::Thinks(Duration::from_millis(900)));
        assert_eq!(ask(Act::Start, "tea.service"), Outcome::Done);
        test.told();
        test.feel(Mood::Hangs);
        let began = Instant::now();
        assert_eq!(ask(Act::Stop, "tea.service"), Outcome::Failed(Why::Silent));
        assert!(began.elapsed() < LONG && test.told().is_empty());
    }

    #[test]
    fn it_notices_a_job_that_nobody_told_it_of() {
        let test = Test::new();
        test.feel(Mood::Mute);
        assert_eq!(test.ask(Act::Start, "tea.service", false), Outcome::Done);
    }

    #[test]
    fn it_has_the_names_that_systemd_has() {
        for (path, name) in [
            ("/", "-.mount"),
            ("/home", "home.mount"),
            ("/nix/store", "nix-store.mount"),
            ("/a b/.c-d", "a\\x20b-.c\\x2dd.mount"),
            ("/.hidden", "\\x2ehidden.mount"),
        ] {
            assert_eq!(mount_unit(Path::new(path)), name);
        }
        let path = "/org/freedesktop/systemd1/unit/";
        for (name, end) in [
            ("cups.service", "cups_2eservice"),
            ("user@1000.service", "user_401000_2eservice"),
            ("-.mount", "_2d_2emount"),
            ("3proxy.service", "_33proxy_2eservice"),
        ] {
            assert_eq!(path_of(name), format!("{path}{end}"));
        }
    }

    #[test]
    fn it_says_the_time_today_and_the_date_before() {
        let zone = jiff::tz::TimeZone::UTC;
        let now = jiff::civil::date(2026, 12, 31).at(10, 10, 0, 0);
        let now = now.to_zoned_datetime(zone.clone()).unwrap();
        for ((year, month, day), says) in [
            ((2026, 12, 31), "08:05"),
            ((2026, 12, 30), "30 December"),
            ((2025, 1, 2), "2 January 2025"),
        ] {
            let at = jiff::civil::date(year, month, day).at(8, 5, 0, 0);
            let at = at.to_zoned_datetime(zone.clone()).unwrap().timestamp();
            let at = at.as_microsecond() as u64;
            assert_eq!(since(at, &now).as_deref(), Some(says));
        }
    }
}
