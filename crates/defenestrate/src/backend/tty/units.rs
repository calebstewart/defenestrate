//! How the computer's units and yours are doing, by way of systemd on the system bus and on
//! yours, and having one started or stopped for you, in `units/closely.rs`. What they have
//! written is read in `units/journal.rs`.
//!
//! This is the only code that does any of it. It takes the seat of a real terminal to make [`Units`], so
//! nothing nested or headless can have them, nor can a test.
//!
//! Each of the two has a thread and a connection of its own, so that one that hangs holds up
//! neither the world nor the other. Once you have been away for a while they hang up, and then
//! systemd announces nothing for our sake.

mod closely;
mod journal;

use crate::servers::{News, Watcher, Wish};
use anyhow::Result;
use closely::Ours;
use defenestrate_world::{
    front::{Outcome, Why},
    units::{Kind, Side, State, Unit, UnitId},
};
use jiff::civil::DateTime;
use journal::Journal;
use smithay::{backend::session::libseat::LibSeatSession, reexports::calloop::channel};
use std::{
    collections::{BTreeMap, HashSet},
    future::poll_fn,
    pin::{Pin, pin},
    sync::{
        Arc,
        mpsc::{self, RecvTimeoutError},
    },
    task::Poll,
    thread,
    time::{Duration, Instant},
};
use zbus::{
    Connection, DBusError as _, MatchRule, MessageStream, OwnedObjectPath, Proxy,
    connection::Builder, export::futures_core::Stream, message::Type, proxy::CacheProperties,
};

const SYSTEMD: &str = "org.freedesktop.systemd1";
const SYSTEMD_PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";
const UNIT: &str = "org.freedesktop.systemd1.Unit";
const UNIT_PATHS: &str = "/org/freedesktop/systemd1/unit";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

/// What changes within this time is looked at together.
const GATHER: Duration = Duration::from_millis(100);
/// One more look after we began to listen: zbus may miss what comes in just then.
const SETTLED: Duration = Duration::from_secs(1);

/// How long we wait for what tests do not want to wait for.
#[derive(Debug, Clone, Copy)]
struct Patience {
    /// Until it has answered.
    answer: Duration,
    /// Until we hang up after you left. Coming back costs systemd a fifth of a second, in which
    /// it does nothing else, so not each time that you only look in next door.
    linger: Duration,
    /// Until we try again after it did not answer.
    again: Duration,
}

const USUAL: Patience = Patience {
    answer: Duration::from_secs(10),
    linger: Duration::from_secs(60),
    again: Duration::from_secs(10),
};

/// Connects to one of the two.
type Bus = Arc<dyn Fn() -> Builder<'static> + Send + Sync>;

/// What a thread is told.
enum Note {
    Watch(bool),
    /// Something has changed, heard on that connection. Also what is installed, if so.
    Changed(u32, bool),
    /// That connection is gone.
    Lost(u32),
    End,
}

pub struct Units {
    threads: Vec<(Side, mpsc::Sender<Note>)>,
    hands: BTreeMap<Side, Hand>,
    news: channel::Sender<News>,
    journal: Journal,
}

/// For one unit at a time of one side.
struct Hand {
    bus: Bus,
    ours: Arc<Ours>,
    patience: Patience,
    looks: mpsc::Sender<UnitId>,
}

impl Units {
    /// The session is proof that this is one. Yours are only there on your own bus.
    pub fn new(
        _: &LibSeatSession,
        yours: Option<String>,
        news: channel::Sender<News>,
    ) -> Result<Units> {
        let mut units = Units::none(news);
        let yours = yours.map(|address| -> Bus { Arc::new(move || Builder::address(&*address)) });
        let ours = Arc::new(Ours::new(yours.clone()));
        units.mind(Side::System, Arc::new(Builder::system), &ours, USUAL)?;
        if let Some(bus) = yours {
            units.mind(Side::Yours, bus, &ours, USUAL)?;
        }
        Ok(units)
    }

    fn none(news: channel::Sender<News>) -> Units {
        Units {
            threads: Vec::new(),
            hands: BTreeMap::new(),
            journal: Journal::new(news.clone()),
            news,
        }
    }

    /// Everything there is to do for one side.
    fn mind(&mut self, side: Side, bus: Bus, ours: &Arc<Ours>, patience: Patience) -> Result<()> {
        self.follow(side, bus.clone(), patience)?;
        let (looks, inbox) = mpsc::channel();
        let (theirs, needed, news) = (bus.clone(), ours.clone(), self.news.clone());
        thread::Builder::new()
            .name("units-looks".into())
            .spawn(move || closely::look(side, &theirs, &needed, patience, &inbox, &news))?;
        let hand = Hand {
            bus,
            ours: ours.clone(),
            patience,
            looks,
        };
        self.hands.insert(side, hand);
        Ok(())
    }

    fn follow(&mut self, side: Side, bus: Bus, patience: Patience) -> Result<()> {
        let (notes, inbox) = mpsc::channel();
        let news = self.news.clone();
        let follower = Follower {
            side,
            bus,
            patience,
            notes: notes.clone(),
            inbox,
            news,
            round: 0,
            away: true,
            told: None,
        };
        let name = match side {
            Side::System => "units-system",
            Side::Yours => "units-yours",
        };
        thread::Builder::new()
            .name(name.into())
            .spawn(move || follower.run())?;
        self.threads.push((side, notes));
        Ok(())
    }
}

impl Watcher for Units {
    fn sides(&self) -> Vec<Side> {
        self.threads.iter().map(|(side, _)| *side).collect()
    }

    fn watch(&self, on: bool) {
        for (_, notes) in &self.threads {
            let _ = notes.send(Note::Watch(on));
        }
    }

    fn look(&self, unit: &Unit) {
        let sent = match self.hands.get(&unit.id.side) {
            Some(hand) => hand.looks.send(unit.id.clone()).is_ok(),
            None => false,
        };
        if !sent {
            let _ = self.news.send(News::Unknown(unit.id.clone()));
        }
    }

    fn read(&self, unit: &Unit, round: u32, _: DateTime) {
        self.journal.read(&unit.id, round);
    }

    fn read_older(&self, before: &str) {
        self.journal.read_older(before);
    }

    fn read_no_more(&self) {
        self.journal.read_no_more();
    }

    /// Each has a thread of its own, as the one before may still wait for your signature.
    fn ask(&self, wish: Wish) {
        let (news, failed) = (self.news.clone(), wish.clone());
        let started = self.hands.get(&wish.id.side).map(|hand| {
            let (bus, ours) = (hand.bus.clone(), hand.ours.clone());
            let patience = hand.patience;
            thread::Builder::new()
                .name("units-wish".into())
                .spawn(move || {
                    let outcome = closely::switch(&bus, &ours, patience, &wish);
                    let _ = news.send(News::Ended(wish, outcome));
                })
        });
        if !matches!(started, Some(Ok(_))) {
            let outcome = Outcome::Failed(Why::Silent);
            let _ = self.news.send(News::Ended(failed, outcome));
        }
    }
}

impl Drop for Units {
    fn drop(&mut self) {
        for (_, notes) in &self.threads {
            let _ = notes.send(Note::End);
        }
    }
}

struct Follower {
    side: Side,
    bus: Bus,
    patience: Patience,
    /// For who listens to systemd.
    notes: mpsc::Sender<Note>,
    inbox: mpsc::Receiver<Note>,
    news: channel::Sender<News>,
    /// Which connection this is.
    round: u32,
    /// Nobody is near, though we may linger.
    away: bool,
    /// The last that the world has heard.
    told: Option<Vec<Unit>>,
}

/// Why it is over.
enum Over {
    /// You are somewhere else.
    Rest,
    /// The world is no longer there.
    End,
}

impl Follower {
    fn run(mut self) {
        loop {
            match self.inbox.recv() {
                Ok(Note::Watch(true)) => self.away = false,
                Ok(Note::End) | Err(_) => return,
                Ok(_) => continue,
            }
            loop {
                match self.stay() {
                    Ok(Over::Rest) => break,
                    Ok(Over::End) => return,
                    Err(error) => tracing::warn!("no word from systemd: {error}"),
                }
                self.told = None;
                if self.news.send(News::Silent(self.side)).is_err() {
                    return;
                }
                match self.wait_to_try() {
                    None => {}
                    Some(Over::Rest) => break,
                    Some(Over::End) => return,
                }
            }
        }
    }

    /// Until it is time to try again, unless you leave first.
    fn wait_to_try(&mut self) -> Option<Over> {
        if self.away {
            return Some(Over::Rest);
        }
        let end = Instant::now() + self.patience.again;
        loop {
            match self.inbox.recv_timeout(end - Instant::now().min(end)) {
                Ok(Note::Watch(false)) => {
                    self.away = true;
                    return Some(Over::Rest);
                }
                Ok(Note::End) | Err(RecvTimeoutError::Disconnected) => return Some(Over::End),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => return None,
            }
        }
    }

    /// Listen and look until you have been away for a while.
    fn stay(&mut self) -> zbus::Result<Over> {
        self.round = self.round.wrapping_add(1);
        let answer = self.patience.answer;
        let bus = (self.bus)().method_timeout(answer);
        let connection = zbus::block_on(within(answer, bus.build()))?;
        let over = self.stay_on(&connection);
        // Whoever listens on it ends with it.
        let _ = zbus::block_on(connection.close());
        over
    }

    fn stay_on(&mut self, connection: &Connection) -> zbus::Result<Over> {
        let systemd: Proxy<'_> = zbus::block_on(
            zbus::proxy::Builder::new(connection)
                .destination(SYSTEMD)
                .path(SYSTEMD_PATH)
                .interface(MANAGER)
                .cache_properties(CacheProperties::No)
                .build(),
        )?;
        let ears = zbus::block_on(Ears::open(connection))?;
        let (notes, round) = (self.notes.clone(), self.round);
        thread::Builder::new()
            .name("units-changes".into())
            .spawn(move || zbus::block_on(ears.listen(&notes, round)))?;
        zbus::block_on(systemd.call::<_, _, ()>("Subscribe", &()))?;
        let mut files = installed(&systemd)?;
        if self.tell(&systemd, &files)?.is_none() {
            return Ok(Over::End);
        }
        let mut look = Some(Instant::now() + SETTLED);
        let mut stale = false;
        let mut leave = None;
        loop {
            let until = [look, leave].into_iter().flatten().min();
            let note = match until {
                None => self
                    .inbox
                    .recv()
                    .map_err(|_| RecvTimeoutError::Disconnected),
                Some(until) => {
                    let left = until.saturating_duration_since(Instant::now());
                    self.inbox.recv_timeout(left)
                }
            };
            match note {
                Ok(Note::Watch(on)) => {
                    self.away = !on;
                    leave = (!on).then(|| Instant::now() + self.patience.linger);
                }
                Ok(Note::Changed(round, installs)) if round == self.round => {
                    stale |= installs;
                    let soon = Instant::now() + GATHER;
                    look = Some(look.map_or(soon, |at| at.min(soon)));
                }
                Ok(Note::Lost(round)) if round == self.round => {
                    return Err(zbus::Error::Failure("the connection is gone".into()));
                }
                // Of an earlier connection.
                Ok(Note::Changed(..) | Note::Lost(_)) => {}
                Ok(Note::End) | Err(RecvTimeoutError::Disconnected) => return Ok(Over::End),
                Err(RecvTimeoutError::Timeout) => {}
            }
            let now = Instant::now();
            if leave.is_some_and(|at| at <= now) {
                return Ok(Over::Rest);
            }
            if look.is_some_and(|at| at <= now) {
                look = None;
                if std::mem::take(&mut stale) {
                    files = installed(&systemd)?;
                }
                if self.tell(&systemd, &files)?.is_none() {
                    return Ok(Over::End);
                }
            }
        }
    }

    /// Say how they are now, if that is news. `None` if nobody hears it any more.
    fn tell(&mut self, systemd: &Proxy<'_>, files: &[File]) -> zbus::Result<Option<()>> {
        let loaded: Vec<Loaded> = zbus::block_on(systemd.call("ListUnits", &()))?;
        let units = all(self.side, &loaded, files);
        if self.told.as_ref() != Some(&units) {
            let news = News::Are(self.side, units.clone());
            self.told = Some(units);
            if self.news.send(news).is_err() {
                return Ok(None);
            }
        }
        Ok(Some(()))
    }
}

/// The same, or an error if it takes longer. zbus waits for the first word of a bus forever.
async fn within<T>(time: Duration, work: impl Future<Output = zbus::Result<T>>) -> zbus::Result<T> {
    let end = Instant::now() + time;
    let mut work = pin!(work);
    let mut alarm = false;
    poll_fn(|cx| {
        if let Poll::Ready(done) = work.as_mut().poll(cx) {
            return Poll::Ready(done);
        }
        if Instant::now() >= end {
            return Poll::Ready(Err(zbus::Error::Failure("the bus does not answer".into())));
        }
        if !alarm {
            alarm = true;
            let waker = cx.waker().clone();
            let set = thread::Builder::new().spawn(move || {
                thread::sleep(end.saturating_duration_since(Instant::now()));
                waker.wake();
            });
            if let Err(error) = set {
                return Poll::Ready(Err(error.into()));
            }
        }
        Poll::Pending
    })
    .await
}

/// What an error on the bus is called there.
fn by_name(error: &zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(name, ..) => name.as_str().to_owned(),
        // Those that everybody knows come as these.
        zbus::Error::FDO(error) => error.name().to_string(),
        _ => String::new(),
    }
}

/// What systemd announces.
struct Ears {
    /// Units that come and go, and that it has read its files again.
    manager: MessageStream,
    /// How each is doing.
    units: MessageStream,
}

impl Ears {
    async fn open(connection: &Connection) -> zbus::Result<Ears> {
        let signals = || MatchRule::builder().msg_type(Type::Signal).sender(SYSTEMD);
        let manager = signals().interface(MANAGER).build()?;
        let units = signals()
            .interface(PROPERTIES)
            .member("PropertiesChanged")
            .path_namespace(UNIT_PATHS)
            // And not what a service or a mount has besides.
            .arg(0, UNIT)
            .build()?;
        Ok(Ears {
            manager: MessageStream::for_match_rule(manager, connection, None).await?,
            units: MessageStream::for_match_rule(units, connection, None).await?,
        })
    }

    /// Until the connection ends, or nobody cares.
    async fn listen(mut self, notes: &mpsc::Sender<Note>, round: u32) {
        loop {
            let heard = poll_fn(|cx| {
                if let Poll::Ready(signal) = Pin::new(&mut self.manager).poll_next(cx) {
                    return Poll::Ready(signal);
                }
                Pin::new(&mut self.units).poll_next(cx)
            });
            let Some(Ok(signal)) = heard.await else {
                let _ = notes.send(Note::Lost(round));
                return;
            };
            let header = signal.header();
            let installs = match header.member().map(|member| member.as_str()) {
                Some("UnitFilesChanged") => true,
                // First that it begins, and then that it is done.
                Some("Reloading") => match signal.body().deserialize::<bool>() {
                    Ok(true) => continue,
                    _ => true,
                },
                Some("UnitNew" | "UnitRemoved" | "PropertiesChanged") => false,
                // Jobs show in how a unit is doing.
                _ => continue,
            };
            if notes.send(Note::Changed(round, installs)).is_err() {
                return;
            }
        }
    }
}

/// As `ListUnits` has it: its name, what it is, whether it is loaded, how it is doing in general
/// and in its own words, which one it follows, and then its path and its job.
type Loaded = (
    String,
    String,
    String,
    String,
    String,
    String,
    OwnedObjectPath,
    u32,
    String,
    OwnedObjectPath,
);

/// As `ListUnitFiles` has it: its path, and whether it starts by itself.
type File = (String, String);

fn installed(systemd: &Proxy<'_>) -> zbus::Result<Vec<File>> {
    zbus::block_on(systemd.call("ListUnitFiles", &()))
}

/// Those that are loaded, and those that are only installed.
fn all(side: Side, loaded: &[Loaded], files: &[File]) -> Vec<Unit> {
    let names: HashSet<&str> = loaded.iter().map(|unit| &*unit.0).collect();
    let there = loaded.iter().filter_map(|unit| {
        let (name, about, load, active, sub, follows, ..) = unit;
        // The same device by another name, and what others only speak of.
        if !follows.is_empty() || (load == "not-found" && active == "inactive") {
            return None;
        }
        let kind = Kind::of(name)?;
        let mut unit = Unit::new(side, name, doing(kind, load, active, sub))?;
        let about: String = about.chars().filter(|c| !c.is_control()).collect();
        let about = about.trim();
        if kind == Kind::Device && !about.is_empty() && about != name {
            unit.about = Some(about.to_owned());
        }
        Some(unit)
    });
    let rest = files.iter().filter_map(|(path, enabled)| {
        let name = path.rsplit('/').next()?;
        let state = match &**enabled {
            _ if names.contains(name) => return None,
            // The one that it stands for is there as well.
            "alias" => return None,
            // Of a program that somebody started, and it has ended since.
            "transient" => return None,
            "masked" | "masked-runtime" => State::Masked,
            _ if name.contains("@.") => State::Template,
            _ => State::Off,
        };
        Unit::new(side, name, state)
    });
    let mut units: Vec<Unit> = there.chain(rest).collect();
    units.sort_by(|a, b| a.id.cmp(&b.id));
    // It may be installed for the computer, and again by somebody for themselves.
    units.dedup_by(|a, b| a.id == b.id);
    units
}

fn doing(kind: Kind, load: &str, active: &str, sub: &str) -> State {
    match active {
        // Sockets and timers say so too while what they started does.
        "active" if sub == "running" && matches!(kind, Kind::Service | Kind::Scope) => {
            State::Running
        }
        "active" => State::There,
        "failed" => State::Failed,
        "inactive" if load == "masked" => State::Masked,
        "inactive" => State::Off,
        // Starting, stopping, reloading, and whatever they come up with.
        _ => State::Changing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::fake::Fake as Bus;
    use smithay::reexports::calloop::EventLoop;
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };
    use zbus::{export::serde::Serialize, interface};

    fn path(path: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(path).unwrap()
    }

    /// Loaded, and in this state.
    fn loaded(name: &str, load: &str, active: &str, sub: &str) -> Loaded {
        let (unit, none) = (path("/org/freedesktop/systemd1/unit/a"), String::new);
        let [name, load, active, sub] = [name, load, active, sub].map(ToOwned::to_owned);
        let about = format!("The {name}");
        (
            name,
            about,
            load,
            active,
            sub,
            none(),
            unit,
            0,
            none(),
            path("/"),
        )
    }

    fn file(path: &str, enabled: &str) -> File {
        (path.into(), enabled.into())
    }

    /// What a computer that is none has.
    #[derive(Default)]
    struct Computer {
        loaded: Vec<Loaded>,
        files: Vec<File>,
        /// It never answers again.
        hangs: bool,
        /// What it was asked.
        asked: Vec<&'static str>,
    }

    struct Systemd(Arc<Mutex<Computer>>);

    impl Systemd {
        async fn asked(&self, what: &'static str) {
            let hangs = {
                let mut computer = self.0.lock().unwrap();
                computer.asked.push(what);
                computer.hangs
            };
            if hangs {
                std::future::pending::<()>().await;
            }
        }
    }

    #[interface(name = "org.freedesktop.systemd1.Manager")]
    impl Systemd {
        async fn subscribe(&self) {
            self.asked("subscribe").await;
        }

        async fn list_units(&self) -> Vec<Loaded> {
            self.asked("units").await;
            self.0.lock().unwrap().loaded.clone()
        }

        async fn list_unit_files(&self) -> Vec<File> {
            self.asked("files").await;
            self.0.lock().unwrap().files.clone()
        }
    }

    /// How long something may take, if nothing is broken.
    const LONG: Duration = Duration::from_secs(30);

    struct Test {
        bus: Bus,
        computer: Arc<Mutex<Computer>>,
        theirs: Option<Connection>,
        units: Units,
        events: EventLoop<'static, VecDeque<News>>,
        news: VecDeque<News>,
    }

    impl Test {
        /// On a computer with or without systemd.
        fn new(runs: bool, patience: Patience) -> Test {
            let bus = Bus::start();
            let computer = Arc::new(Mutex::new(Computer {
                loaded: vec![loaded("cups.service", "loaded", "active", "running")],
                files: vec![file("/etc/systemd/system/sshd.service", "disabled")],
                ..Computer::default()
            }));
            let address = bus.address.clone();
            let theirs = runs.then(|| {
                let systemd = Systemd(Arc::clone(&computer));
                let builder = Builder::address(&*address).serve_at(SYSTEMD_PATH, systemd);
                zbus::block_on(builder.name(SYSTEMD).build()).unwrap()
            });
            let (news, inbox) = channel::channel();
            let events = EventLoop::try_new().unwrap();
            let handle: smithay::reexports::calloop::LoopHandle<VecDeque<News>> = events.handle();
            handle
                .insert_source(inbox, |event, _, all| {
                    if let channel::Event::Msg(news) = event {
                        all.push_back(news);
                    }
                })
                .unwrap();
            let mut units = Units::none(news);
            let bus_of: super::Bus = Arc::new(move || Builder::address(&*address));
            units.follow(Side::Yours, bus_of, patience).unwrap();
            Test {
                bus,
                computer,
                theirs,
                units,
                events,
                news: VecDeque::new(),
            }
        }

        fn change(&self, change: impl FnOnce(&mut Computer)) {
            change(&mut self.computer.lock().unwrap());
        }

        fn announce<B: Serialize + zbus::DynamicType>(&self, on: &str, what: [&str; 2], body: &B) {
            let to = None::<zbus::names::BusName<'_>>;
            let theirs = self.theirs.as_ref().unwrap();
            zbus::block_on(theirs.emit_signal(to, on, what[0], what[1], body)).unwrap();
        }

        /// As systemd says that a unit does something else now.
        fn announce_state(&self) {
            let none: [&str; 0] = [];
            let all = std::collections::HashMap::<&str, zbus::Variant<'_>>::new();
            let unit = "/org/freedesktop/systemd1/unit/cups_2eservice";
            self.announce(
                unit,
                [PROPERTIES, "PropertiesChanged"],
                &(UNIT, all, &none[..]),
            );
        }

        fn next(&mut self) -> News {
            let end = Instant::now() + LONG;
            while self.news.is_empty() {
                assert!(Instant::now() < end, "no news");
                let nap = Duration::from_millis(50);
                self.events.dispatch(nap, &mut self.news).unwrap();
            }
            self.news.pop_front().unwrap()
        }

        /// The names and states in the next news.
        fn states(&mut self) -> Vec<(String, State)> {
            match self.next() {
                News::Are(Side::Yours, units) => {
                    let units = units.into_iter().map(|unit| (unit.id.name, unit.state));
                    units.collect()
                }
                other => panic!("{other:?}"),
            }
        }

        fn until(&self, what: &str, is: impl Fn(&Test) -> bool) {
            let end = Instant::now() + LONG;
            while !is(self) {
                assert!(Instant::now() < end, "never {what}");
                thread::sleep(Duration::from_millis(10));
            }
        }

        fn count(&self, what: &str) -> usize {
            let computer = self.computer.lock().unwrap();
            computer
                .asked
                .iter()
                .filter(|asked| **asked == what)
                .count()
        }
    }

    fn named(all: &[(&str, State)]) -> Vec<(String, State)> {
        all.iter()
            .map(|(name, state)| ((*name).into(), *state))
            .collect()
    }

    #[test]
    fn it_tells_how_they_are_and_what_changes() {
        let mut test = Test::new(true, USUAL);
        assert!(
            test.computer.lock().unwrap().asked.is_empty(),
            "nobody is near"
        );
        test.units.watch(true);
        let (cups, sshd) = ("cups.service", "sshd.service");
        let states = test.states();
        assert_eq!(states, named(&[(cups, State::Running), (sshd, State::Off)]));

        test.change(|c| c.loaded[0] = loaded(cups, "loaded", "failed", "failed"));
        test.announce_state();
        let states = test.states();
        assert_eq!(states, named(&[(cups, State::Failed), (sshd, State::Off)]));
        // That takes systemd long, so only if need be.
        assert_eq!(test.count("files"), 1);

        test.change(|c| c.files = vec![file("/run/tea.timer", "enabled")]);
        // Nothing is ready until it is done.
        test.announce(SYSTEMD_PATH, [MANAGER, "Reloading"], &true);
        test.announce(SYSTEMD_PATH, [MANAGER, "Reloading"], &false);
        let states = test.states();
        assert_eq!(
            states,
            named(&[(cups, State::Failed), ("tea.timer", State::Off)])
        );
        test.change(|c| c.files.clear());
        test.announce(SYSTEMD_PATH, [MANAGER, "UnitFilesChanged"], &());
        assert_eq!(test.states(), named(&[(cups, State::Failed)]));
    }

    /// Nothing is announced for our sake while you are away, and what is the same as before is
    /// no news.
    #[test]
    fn it_hangs_up_once_you_are_away() {
        let mut test = Test::new(
            true,
            Patience {
                linger: Duration::ZERO,
                ..USUAL
            },
        );
        test.units.watch(true);
        test.states();
        test.units.watch(false);
        test.until("alone", |t| t.bus.connections() == 1);
        let asked = test.count("units");
        test.change(|c| c.loaded.clear());
        test.announce_state();
        test.units.watch(true);
        assert_eq!(test.states(), named(&[("sshd.service", State::Off)]));
        assert!(test.count("units") > asked);
        assert_eq!(test.count("subscribe"), 2);
    }

    #[test]
    fn it_tries_again_when_systemd_hangs() {
        let soon = Duration::from_millis(200);
        let patience = Patience {
            answer: soon,
            again: soon,
            ..USUAL
        };
        let mut test = Test::new(true, patience);
        test.change(|c| c.hangs = true);
        test.units.watch(true);
        assert_eq!(test.next(), News::Silent(Side::Yours));
        test.change(|c| c.hangs = false);
        // It may have tried more than once.
        loop {
            match test.next() {
                News::Are(_, units) => break assert_eq!(units.len(), 2),
                other => assert_eq!(other, News::Silent(Side::Yours)),
            }
        }
        // Or the whole bus goes.
        test.bus = Bus::start();
        assert_eq!(test.next(), News::Silent(Side::Yours));

        let mut none = Test::new(false, patience);
        none.units.watch(true);
        assert_eq!(none.next(), News::Silent(Side::Yours));
    }

    /// It lets us in, and then says nothing at all.
    #[test]
    fn a_bus_that_hangs_is_no_reason_to_wait_forever() {
        let soon = Duration::from_millis(100);
        let patience = Patience {
            answer: soon,
            again: soon,
            ..USUAL
        };
        let mut test = Test::new(false, USUAL);
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("bus");
        let _listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let address = format!("unix:path={}", crate::bus::escaped(&path));
        let (news, inbox) = channel::channel();
        test.units = Units::none(news);
        let bus: super::Bus = Arc::new(move || Builder::address(&*address));
        test.units.follow(Side::System, bus, patience).unwrap();
        test.units.watch(true);
        for _ in 0..2 {
            test.until("silent", |_| {
                matches!(inbox.try_recv(), Ok(News::Silent(Side::System)))
            });
        }
    }

    #[test]
    fn it_knows_what_systemd_means() {
        use State::{Changing, Failed, Masked, Off, Running, Template, There};
        for (name, load, active, sub, state) in [
            ("a.service", "loaded", "active", "running", Running),
            ("a.scope", "loaded", "active", "running", Running),
            ("a.service", "loaded", "active", "exited", There),
            // Only what it started runs.
            ("a.socket", "loaded", "active", "running", There),
            ("a.timer", "loaded", "active", "waiting", There),
            ("a.mount", "loaded", "active", "mounted", There),
            (
                "a.service",
                "loaded",
                "activating",
                "auto-restart",
                Changing,
            ),
            ("a.service", "loaded", "reloading", "reload", Changing),
            (
                "a.service",
                "loaded",
                "deactivating",
                "stop-sigterm",
                Changing,
            ),
            ("a.service", "loaded", "failed", "failed", Failed),
            ("a.service", "loaded", "inactive", "dead", Off),
            ("a.service", "masked", "inactive", "dead", Masked),
            // Still running, though its file is gone.
            ("a.service", "not-found", "active", "running", Running),
        ] {
            let units = all(Side::System, &[loaded(name, load, active, sub)], &[]);
            assert_eq!(units.len(), 1);
            assert_eq!(units[0].state, state, "{name} {load} {active} {sub}");
            assert_eq!(units[0].about, None);
        }
        for (enabled, name, state) in [
            ("enabled", "b.service", Some(Off)),
            ("static", "b.timer", Some(Off)),
            ("disabled", "b@.service", Some(Template)),
            ("masked", "b.service", Some(Masked)),
            ("masked-runtime", "b@.service", Some(Masked)),
            ("alias", "b.service", None),
            ("transient", "b.scope", None),
            // It is loaded, which says more.
            ("enabled", "a.service", None),
            ("enabled", "b.odd", None),
        ] {
            let a = loaded("a.service", "loaded", "active", "running");
            let units = all(Side::System, &[a], &[file(&format!("/x/{name}"), enabled)]);
            let found = units.iter().find(|unit| unit.id.name != "a.service");
            assert_eq!(found.map(|unit| unit.state), state, "{enabled} {name}");
        }
    }

    #[test]
    fn a_device_counts_once_and_says_what_it_is() {
        let mut disk = loaded("dev-sda.device", "loaded", "active", "plugged");
        disk.1 = "Fast\u{1b}[31m Disk 9000\n".into();
        let mut again = loaded(
            "dev-disk-by\\x2did-9000.device",
            "loaded",
            "active",
            "plugged",
        );
        again.5 = "dev-sda.device".into();
        let gone = loaded("gone.service", "not-found", "inactive", "dead");
        let units = all(Side::System, &[disk, again, gone], &[]);
        assert_eq!(units.len(), 1);
        // Whoever made it chose that, so nothing odd gets through.
        assert_eq!(units[0].label(), "Fast[31m Disk 9000");
        assert_eq!(units[0].state, State::There);
    }
}
