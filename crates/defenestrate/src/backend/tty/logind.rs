//! Turning the computer off and suspending it, by way of logind on the system bus, and
//! hearing from it when to lock.
//!
//! This is the only code that turns it off or suspends it. It takes the seat of a real
//! terminal to make a [`Logind`], so nothing nested or headless can have one, nor can a
//! test.
//!
//! It works on threads of its own, as logind and polkit take their time. It never
//! has polkit ask for a password, and never overrides a program that wants the
//! computer to stay on.

use super::suspended;
use crate::power::{Deed, Leave, Machine, News, nothing};
use anyhow::Result;
use smithay::{backend::session::libseat::LibSeatSession, reexports::calloop::channel};
use std::{
    env,
    future::poll_fn,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::Duration,
};
use zbus::{
    Connection, OwnedFd, OwnedObjectPath, Proxy, connection::Builder, export::futures_core::Stream,
    proxy::CacheProperties,
};

const NAME: &str = "org.freedesktop.login1";
const PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";

/// How long it has to answer. The world does not wait as long.
const PATIENCE: Duration = Duration::from_secs(10);
/// The clocks drift apart by this much at least if the computer slept.
const SLEPT: Duration = Duration::from_millis(50);

enum Order {
    Ask(Deed),
    Tell(Deed),
}

/// What makes logind wait for us before it suspends. It goes on once this is
/// dropped, or after five seconds.
type Hold = Arc<Mutex<Option<OwnedFd>>>;

pub struct Logind {
    orders: mpsc::Sender<Order>,
    hold: Hold,
}

impl Logind {
    /// The session is proof that this is one.
    pub fn new(_: &LibSeatSession, news: channel::Sender<News>) -> Result<Logind> {
        Logind::on(Builder::system, news)
    }

    fn on(
        bus: impl Fn() -> Builder<'static> + Send + 'static,
        news: channel::Sender<News>,
    ) -> Result<Logind> {
        let (orders, inbox) = mpsc::channel();
        let hold = Hold::default();
        let theirs = hold.clone();
        thread::Builder::new()
            .name("logind".into())
            .spawn(move || serve(bus, inbox, theirs, news))?;
        Ok(Logind { orders, hold })
    }
}

impl Machine for Logind {
    fn ask(&self, deed: Deed) {
        let _ = self.orders.send(Order::Ask(deed));
    }

    fn tell(&self, deed: Deed) {
        let _ = self.orders.send(Order::Tell(deed));
    }

    fn ready(&self) {
        lock(&self.hold).take();
    }
}

fn lock(hold: &Hold) -> MutexGuard<'_, Option<OwnedFd>> {
    hold.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn manager(connection: &Connection) -> zbus::Result<Proxy<'static>> {
    zbus::proxy::Builder::new(connection)
        .destination(NAME)
        .path(PATH)
        .interface(MANAGER)
        // Whether it is on battery changes without a signal.
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

/// Orders are waited for outside of `block_on`: within it, this thread would hold up
/// the connection as well, and with it the news of a suspend.
fn serve(
    bus: impl Fn() -> Builder<'static>,
    inbox: mpsc::Receiver<Order>,
    hold: Hold,
    news: channel::Sender<News>,
) {
    let connect = async || {
        let connection = bus().method_timeout(PATIENCE).build().await?;
        manager(&connection).await
    };
    let logind = match zbus::block_on(connect()) {
        Ok(logind) => logind,
        Err(error) => {
            tracing::warn!("no logind: {error}");
            while let Ok(order) = inbox.recv() {
                let _ = news.send(match order {
                    Order::Ask(deed) => News::May(deed, Leave::No(nothing(deed).into())),
                    Order::Tell(deed) => News::Refused(deed, nothing(deed).into()),
                });
            }
            return;
        }
    };
    let (theirs, told) = (logind.clone(), news.clone());
    let locks = thread::Builder::new()
        .name("locks".into())
        .spawn(move || zbus::block_on(watch_locks(theirs, told)));
    match locks {
        Ok(_) => {}
        Err(error) => tracing::warn!("logind cannot lock this: {error}"),
    }
    let (theirs, told) = (logind.clone(), news.clone());
    let watching = thread::Builder::new()
        .name("suspends".into())
        .spawn(move || {
            if let Err(error) = zbus::block_on(watch(theirs, hold, told)) {
                tracing::warn!("not told before a suspend: {error}");
            }
        });
    if let Err(error) = watching {
        tracing::warn!("not told before a suspend: {error}");
    }
    while let Ok(order) = inbox.recv() {
        let answer = match order {
            Order::Ask(deed) => News::May(deed, zbus::block_on(leave(&logind, deed))),
            Order::Tell(deed) => {
                let method = match deed {
                    Deed::Off => "PowerOff",
                    Deed::Sleep => "Suspend",
                };
                tracing::info!("telling logind: {method}");
                // Not to ask for a password.
                match zbus::block_on(logind.call::<_, _, ()>(method, &(false,))) {
                    Ok(()) => continue,
                    Err(error) => {
                        tracing::warn!("logind would not {method}: {error}");
                        let why = match zbus::block_on(leave(&logind, deed)) {
                            Leave::No(why) => why,
                            Leave::Yes { .. } => "The computer would not say why".into(),
                        };
                        News::Refused(deed, why)
                    }
                }
            }
        };
        if news.send(answer).is_err() {
            return;
        }
    }
}

async fn leave(logind: &Proxy<'_>, deed: Deed) -> Leave {
    let method = match deed {
        Deed::Off => "CanPowerOff",
        Deed::Sleep => "CanSuspend",
    };
    let can: String = match logind.call(method, &()).await {
        Ok(can) => can,
        Err(error) => {
            tracing::warn!("logind does not say whether it may: {error}");
            return Leave::No(nothing(deed).into());
        }
    };
    if can == "na" {
        return Leave::No(nothing(deed).into());
    }
    let what = match deed {
        Deed::Off => "shutdown",
        Deed::Sleep => "sleep",
    };
    let locks: Vec<Lock> = match logind.call("ListInhibitors", &()).await {
        Ok(locks) => locks,
        Err(error) => {
            tracing::warn!("logind does not say what holds it up: {error}");
            Vec::new()
        }
    };
    // It also says yes to whoever may override a program. We never do. A weak lock does
    // not bind you, so there its yes counts.
    let sure = can == "yes";
    let held = blocker(&locks, what, !sure);
    if !sure || held.is_some() {
        // A program is something you can do something about, so it goes first.
        return Leave::No(match held {
            Some((who, why)) => format!("The computer has to stay on. {who}: {why}"),
            None => match deed {
                Deed::Off => "You are not allowed to turn this computer off".into(),
                Deed::Sleep => "You are not allowed to put this computer to sleep".into(),
            },
        });
    }
    // Without an answer it is plugged in, and stays on.
    let plugged = logind.get_property::<bool>("OnExternalPower").await;
    let others = others(logind).await.unwrap_or_else(|error| {
        tracing::warn!("logind does not say who is here: {error}");
        None
    });
    Leave::Yes {
        others,
        unasked: !plugged.unwrap_or(true) && blocker(&locks, "idle", true).is_none(),
    }
}

/// What it keeps from happening, who does, why, how, their user and process.
type Lock = (String, String, String, String, u32, u32);

/// Who keeps this from happening, and why. That may be a `weak` lock, too.
fn blocker<'a>(locks: &'a [Lock], what: &str, weak: bool) -> Option<(&'a str, &'a str)> {
    let mut locks = locks.iter();
    let lock = locks.find(|(whats, _, _, how, ..)| {
        (how == "block" || (weak && how == "block-weak"))
            && whats.split(':').any(|other| other == what)
    });
    lock.map(|(_, who, why, ..)| (who.as_str(), why.as_str()))
}

/// Whoever else is logged in, or you yourself from elsewhere.
async fn others(logind: &Proxy<'_>) -> zbus::Result<Option<String>> {
    type Listed = (String, u32, String, String, OwnedObjectPath);
    let own = env::var("XDG_SESSION_ID").unwrap_or_default();
    let you = rustix::process::getuid().as_raw();
    let all: Vec<Listed> = logind.call("ListSessions", &()).await?;
    let mut names = Vec::new();
    let mut remote = false;
    for (id, uid, name, _, path) in all {
        if id == own {
            continue;
        }
        let session = Proxy::new(logind.connection(), NAME, path, SESSION).await?;
        // One that has just gone is no reason to give up.
        let Ok(class) = session.get_property::<String>("Class").await else {
            continue;
        };
        // Not the login screen, nor what runs without anybody.
        if !class.starts_with("user") {
            continue;
        }
        if uid != you {
            if !names.contains(&name) {
                names.push(name);
            }
        } else if session.get_property("Remote").await.unwrap_or(false) {
            remote = true;
        }
    }
    Ok(who_else(&names, remote))
}

fn who_else(names: &[String], remote: bool) -> Option<String> {
    match names {
        [] if remote => Some("You are logged in over SSH too".into()),
        [] => None,
        [one] => Some(format!("{one} is logged in too")),
        [all @ .., last] => Some(format!("{} and {last} are logged in too", all.join(", "))),
    }
}

/// Say when the computer is about to be suspended, and when that is over.
async fn watch(logind: Proxy<'_>, hold: Hold, news: channel::Sender<News>) -> zbus::Result<()> {
    let mut changes = logind.receive_signal("PrepareForSleep").await?;
    wait_for_us(&logind, &hold).await;
    let mut before = suspended();
    while let Some(change) = poll_fn(|cx| Pin::new(&mut changes).poll_next(cx)).await {
        let starts: bool = change.body().deserialize()?;
        let sent = if starts {
            before = suspended();
            news.send(News::Sleeping)
        } else {
            let slept = suspended().saturating_sub(before) >= SLEPT;
            wait_for_us(&logind, &hold).await;
            news.send(News::Woken { slept })
        };
        if sent.is_err() {
            break;
        }
    }
    Ok(())
}

/// Say when somebody wants the session locked, as `loginctl lock-session` does. That it
/// can also ask to unlock it is ignored: any program of yours could.
async fn watch_locks(logind: Proxy<'_>, news: channel::Sender<News>) {
    let watch = async || -> zbus::Result<()> {
        let path: OwnedObjectPath = match env::var("XDG_SESSION_ID") {
            Ok(id) => logind.call("GetSession", &(id,)).await?,
            Err(_) => {
                logind
                    .call("GetSessionByPID", &(std::process::id(),))
                    .await?
            }
        };
        let session = Proxy::new(logind.connection(), NAME, path, SESSION).await?;
        let mut locks = session.receive_signal("Lock").await?;
        while poll_fn(|cx| Pin::new(&mut locks).poll_next(cx))
            .await
            .is_some()
        {
            if news.send(News::Lock).is_err() {
                break;
            }
        }
        Ok(())
    };
    if let Err(error) = watch().await {
        tracing::warn!("logind cannot lock this: {error}");
    }
}

async fn wait_for_us(logind: &Proxy<'_>, hold: &Hold) {
    let why = "The world has to go dark first";
    let body = ("sleep", "Defenestrate", why, "delay");
    match logind.call::<_, _, OwnedFd>("Inhibit", &body).await {
        Ok(fd) => *lock(hold) = Some(fd),
        Err(error) => tracing::warn!("logind will not wait for us: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::fake::Fake as Bus;
    use smithay::reexports::calloop::EventLoop;
    use std::{cell::Cell, collections::VecDeque, rc::Rc, time::Instant};
    use zbus::{fdo, interface};

    /// How long something may take, if nothing is broken.
    const LONG: Duration = Duration::from_secs(30);

    const OURS: &str = "/org/freedesktop/login1/session/_1";

    /// What a computer was asked to do, that is none, and how it answers.
    struct Fake {
        can: &'static str,
        locks: Vec<Lock>,
        told: Arc<Mutex<Vec<String>>>,
    }

    impl Fake {
        fn tell(&self, what: String) -> fdo::Result<()> {
            self.told.lock().unwrap().push(what);
            if self.can == "yes" {
                Ok(())
            } else {
                Err(fdo::Error::AccessDenied("no".into()))
            }
        }
    }

    #[interface(name = "org.freedesktop.login1.Manager")]
    impl Fake {
        fn can_power_off(&self) -> &str {
            self.can
        }

        fn can_suspend(&self) -> &str {
            self.can
        }

        fn power_off(&self, interactive: bool) -> fdo::Result<()> {
            self.tell(format!("off {interactive}"))
        }

        fn suspend(&self, interactive: bool) -> fdo::Result<()> {
            self.tell(format!("suspend {interactive}"))
        }

        fn list_inhibitors(&self) -> Vec<Lock> {
            self.locks.clone()
        }

        fn list_sessions(&self) -> Vec<(String, u32, String, String, OwnedObjectPath)> {
            Vec::new()
        }

        #[zbus(name = "GetSessionByPID")]
        fn get_session_by_pid(&self, _pid: u32) -> OwnedObjectPath {
            self.told.lock().unwrap().push("session".into());
            OwnedObjectPath::try_from(OURS).unwrap()
        }

        fn get_session(&self, _id: &str) -> OwnedObjectPath {
            self.get_session_by_pid(0)
        }

        fn inhibit(&self, what: &str, _who: &str, _why: &str, mode: &str) -> OwnedFd {
            self.told
                .lock()
                .unwrap()
                .push(format!("inhibit {what} {mode}"));
            let file = tempfile::tempfile().unwrap();
            std::os::fd::OwnedFd::from(file).into()
        }

        #[zbus(property)]
        fn on_external_power(&self) -> bool {
            false
        }

        #[zbus(signal)]
        async fn prepare_for_sleep(
            emitter: &zbus::object_server::SignalEmitter<'_>,
            start: bool,
        ) -> zbus::Result<()>;
    }

    /// A logind on a bus of its own, and what talks to it.
    struct Test {
        bus: Bus,
        theirs: Connection,
        told: Arc<Mutex<Vec<String>>>,
        logind: Logind,
        events: EventLoop<'static, VecDeque<News>>,
        news: VecDeque<News>,
        /// Nobody is left to say anything.
        over: Rc<Cell<bool>>,
    }

    impl Test {
        fn new(can: &'static str, locks: &[(&str, &str, &str, &str)]) -> Test {
            let bus = Bus::start();
            let told = Arc::default();
            let own = |text: &str| text.to_owned();
            let locks = locks.iter().map(|(what, who, why, how)| {
                let (what, who) = (own(what), own(who));
                (what, who, own(why), own(how), 1000, 1)
            });
            let fake = Fake {
                can,
                locks: locks.collect(),
                told: Arc::clone(&told),
            };
            let address = bus.address.clone();
            let theirs = zbus::block_on(async {
                let builder = Builder::address(&*address).serve_at(PATH, fake);
                builder.name(NAME).build().await
            });
            let over = Rc::new(Cell::new(false));
            let closed = Rc::clone(&over);
            let (news, inbox) = channel::channel();
            let events = EventLoop::try_new().unwrap();
            let handle: smithay::reexports::calloop::LoopHandle<VecDeque<News>> = events.handle();
            handle
                .insert_source(inbox, move |event, _, all| match event {
                    channel::Event::Msg(news) => all.push_back(news),
                    channel::Event::Closed => closed.set(true),
                })
                .unwrap();
            Test {
                theirs: theirs.unwrap(),
                bus,
                told,
                logind: Logind::on(move || Builder::address(&*address), news).unwrap(),
                events,
                news: VecDeque::new(),
                over,
            }
        }

        fn next(&mut self) -> News {
            let end = Instant::now() + LONG;
            while self.news.is_empty() {
                assert!(Instant::now() < end, "it never answers");
                let nap = Duration::from_millis(50);
                self.events.dispatch(nap, &mut self.news).unwrap();
            }
            self.news.pop_front().unwrap()
        }

        /// What else it had to say, once the bus is gone.
        fn rest(mut self) -> Vec<News> {
            drop((self.bus, self.theirs, self.logind));
            let end = Instant::now() + LONG;
            while !self.over.get() {
                assert!(Instant::now() < end, "it never ends");
                let nap = Duration::from_millis(50);
                self.events.dispatch(nap, &mut self.news).unwrap();
            }
            self.news.into()
        }

        fn wait_for(&self, what: &str, times: usize) {
            let end = Instant::now() + LONG;
            let count = || {
                let told = self.told.lock().unwrap();
                told.iter().filter(|told| *told == what).count()
            };
            while count() < times {
                assert!(Instant::now() < end, "never told: {what}");
                thread::sleep(Duration::from_millis(10));
            }
        }

        fn prepare(&self, start: bool) {
            let (bus, body) = (&self.theirs, (start,));
            let sent = bus.emit_signal(None::<&str>, PATH, MANAGER, "PrepareForSleep", &body);
            zbus::block_on(sent).unwrap();
        }
    }

    #[test]
    fn it_asks_first_and_then_does_it() {
        let mut test = Test::new("yes", &[]);
        let leave = Leave::Yes {
            others: None,
            unasked: true,
        };
        test.logind.ask(Deed::Off);
        assert_eq!(test.next(), News::May(Deed::Off, leave));
        test.logind.tell(Deed::Off);
        test.logind.tell(Deed::Sleep);
        // It is never to ask for a password.
        test.wait_for("off false", 1);
        test.wait_for("suspend false", 1);
    }

    #[test]
    fn it_says_who_wants_the_computer_on() {
        let locks = [
            ("sleep", "NetworkManager", "Networks", "delay"),
            ("shutdown:sleep", "strata", "Agents working", "block"),
        ];
        let mut test = Test::new("inhibited", &locks);
        let why = "The computer has to stay on. strata: Agents working".to_owned();
        test.logind.ask(Deed::Off);
        assert_eq!(test.next(), News::May(Deed::Off, Leave::No(why.clone())));
        test.logind.tell(Deed::Sleep);
        assert_eq!(test.next(), News::Refused(Deed::Sleep, why));
    }

    /// logind may say yes all the same, to those who may override it.
    #[test]
    fn it_overrides_nobody() {
        for (how, may) in [("block", false), ("block-weak", true), ("delay", true)] {
            let mut test = Test::new("yes", &[("shutdown", "Cook", "A cake", how)]);
            test.logind.ask(Deed::Off);
            let News::May(Deed::Off, leave) = test.next() else {
                panic!("not an answer");
            };
            assert_eq!(matches!(leave, Leave::Yes { .. }), may, "{how}");
        }
    }

    #[test]
    fn without_leave_or_logind_it_says_so() {
        for (can, why) in [
            ("challenge", "You are not allowed to turn this computer off"),
            ("na", nothing(Deed::Off)),
        ] {
            let mut test = Test::new(can, &[]);
            test.logind.ask(Deed::Off);
            assert_eq!(test.next(), News::May(Deed::Off, Leave::No(why.into())));
        }
    }

    #[test]
    fn a_suspend_waits_for_us() {
        let mut test = Test::new("yes", &[]);
        let held = |test: &Test| lock(&test.logind.hold).is_some();
        test.wait_for("inhibit sleep delay", 1);
        test.prepare(true);
        assert_eq!(test.next(), News::Sleeping);
        assert!(held(&test));
        test.logind.ready();
        assert!(!held(&test));
        test.prepare(false);
        // This computer never slept.
        assert_eq!(test.next(), News::Woken { slept: false });
        // For the next time.
        test.wait_for("inhibit sleep delay", 2);
        assert!(held(&test));
    }

    /// Only ours, and only to lock.
    #[test]
    fn it_says_when_to_lock() {
        let mut test = Test::new("yes", &[]);
        let send = |test: &Test, path: &str, signal: &str| {
            let sent = (test.theirs).emit_signal(None::<&str>, path, SESSION, signal, &());
            zbus::block_on(sent).unwrap();
        };
        // zbus listens only a moment after the bus says that it does. What comes in between is
        // lost, so say it until somebody hears.
        let (end, mut asked) = (Instant::now() + LONG, 0);
        while test.news.is_empty() {
            assert!(Instant::now() < end, "nobody listens");
            send(&test, OURS, "Lock");
            asked += 1;
            let nap = Duration::from_millis(50);
            test.events.dispatch(nap, &mut test.news).unwrap();
        }
        // More often than any of those can have been lost.
        for _ in 0..=asked {
            send(&test, "/org/freedesktop/login1/session/_2", "Lock");
            send(&test, OURS, "Unlock");
        }
        send(&test, OURS, "Lock");
        // Once the bus answers this, it has passed on all of that.
        let asked_bus = zbus::block_on(async {
            let bus = fdo::DBusProxy::new(&test.theirs).await?;
            bus.name_has_owner(NAME.try_into()?).await
        });
        assert!(asked_bus.unwrap());
        let heard = test.rest();
        assert!(heard.iter().all(|news| *news == News::Lock), "{heard:?}");
        assert!(
            (2..=asked + 1).contains(&heard.len()),
            "{heard:?} of {asked}"
        );
    }

    #[test]
    fn others_are_named() {
        let names = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(who_else(&[], false), None);
        for (all, remote, wanted) in [
            (names(&[]), true, "You are logged in over SSH too"),
            (names(&["alice"]), true, "alice is logged in too"),
            (
                names(&["a", "b", "c"]),
                false,
                "a, b and c are logged in too",
            ),
        ] {
            assert_eq!(who_else(&all, remote).as_deref(), Some(wanted));
        }
    }
}
