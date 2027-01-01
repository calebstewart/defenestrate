//! Setting the computer's time, and whether it comes from the network, by way of
//! systemd's timedated on the system bus. Where that cannot stop what syncs the time, as on
//! NixOS, systemd itself does.
//!
//! This is the only code that does either. It takes the seat of a real terminal to make a
//! [`Timedate`], so nothing nested or headless can have one, nor can a test.
//!
//! Unlike `logind.rs` it lets polkit ask for a password, which takes as long as you do. So
//! wishes have a thread and a connection of their own, and no time limit.

use crate::timedate::{Keeper, News, Why, Wish};
use anyhow::Result;
use rustix::fs::{StatVfsMountFlags, statvfs};
use smithay::{backend::session::libseat::LibSeatSession, reexports::calloop::channel};
use std::{
    future::poll_fn,
    pin::Pin,
    sync::mpsc,
    thread::{self, sleep},
    time::{Duration, Instant},
};
use zbus::{
    Connection, DBusError as _, OwnedObjectPath, Proxy,
    connection::Builder,
    export::futures_core::Stream,
    proxy::{CacheProperties, MethodFlags},
};

const NAME: &str = "org.freedesktop.timedate1";
const PATH: &str = "/org/freedesktop/timedate1";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const SYSTEMD: &str = "org.freedesktop.systemd1";
const SYSTEMD_PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";

/// Where it says which services start with the computer.
const UNITS: &str = "/etc/systemd/system";
/// What may get the time from the network: all that NixOS tells timedated of.
const SERVICES: [&str; 4] = [
    "systemd-timesyncd.service",
    "chronyd.service",
    "ntpd.service",
    "ntpd-rs.service",
];

/// How long it has to say how things are.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long a service may take to stop or start after we were told that it would not.
const SETTLING: Duration = Duration::from_secs(5);
const NAP: Duration = Duration::from_millis(100);

pub struct Timedate {
    looks: mpsc::Sender<()>,
    wishes: mpsc::Sender<Wish>,
}

impl Timedate {
    /// The session is proof that this is one.
    pub fn new(_: &LibSeatSession, news: channel::Sender<News>) -> Result<Timedate> {
        Timedate::on(Builder::system, news, is_fixed(UNITS))
    }

    fn on(
        bus: impl Fn() -> Builder<'static> + Clone + Send + 'static,
        news: channel::Sender<News>,
        fixed: bool,
    ) -> Result<Timedate> {
        let (looks, to_look) = mpsc::channel();
        let (wishes, to_grant) = mpsc::channel();
        let (theirs, told) = (bus.clone(), news.clone());
        thread::Builder::new()
            .name("time-looks".into())
            .spawn(move || look(theirs, to_look, told))?;
        thread::Builder::new()
            .name("time-wishes".into())
            .spawn(move || grant(bus, to_grant, news, fixed))?;
        Ok(Timedate { looks, wishes })
    }
}

impl Keeper for Timedate {
    fn look(&self) {
        let _ = self.looks.send(());
    }

    fn ask(&self, wish: Wish) {
        let _ = self.wishes.send(wish);
    }
}

/// Whether nobody can change which services start with the computer, as on NixOS. Then
/// timedated does not stop one either.
fn is_fixed(units: &str) -> bool {
    statvfs(units).is_ok_and(|disk| disk.f_flag.contains(StatVfsMountFlags::RDONLY))
}

async fn timedated(connection: &Connection) -> zbus::Result<Proxy<'static>> {
    zbus::proxy::Builder::new(connection)
        .destination(NAME)
        .path(PATH)
        .interface(NAME)
        // Whether it could is never announced, nor what others do to the service.
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

/// Whether it gets the time from the network, if it could.
async fn synced(timedated: &Proxy<'_>) -> Option<bool> {
    let read = async |name| timedated.get_property::<bool>(name).await;
    match (read("CanNTP").await, read("NTP").await) {
        (Ok(true), Ok(on)) => Some(on),
        (Ok(false), _) => None,
        (Err(error), _) | (_, Err(error)) => {
            tracing::warn!("no word on network time: {error}");
            None
        }
    }
}

fn look(
    bus: impl Fn() -> Builder<'static>,
    inbox: mpsc::Receiver<()>,
    news: channel::Sender<News>,
) {
    let connect = async || {
        let connection = bus().method_timeout(PATIENCE).build().await?;
        timedated(&connection).await
    };
    let timedated = match zbus::block_on(connect()) {
        Ok(timedated) => timedated,
        Err(error) => {
            tracing::warn!("no timedated: {error}");
            return;
        }
    };
    let (theirs, told) = (timedated.clone(), news.clone());
    let watching = thread::Builder::new()
        .name("time-changes".into())
        .spawn(move || {
            if let Err(error) = zbus::block_on(watch(theirs, told)) {
                tracing::warn!("not told of changes to network time: {error}");
            }
        });
    if let Err(error) = watching {
        tracing::warn!("not told of changes to network time: {error}");
    }
    while let Ok(()) = inbox.recv() {
        // One look answers all who asked.
        while inbox.try_recv().is_ok() {}
        let found = zbus::block_on(synced(&timedated));
        if news.send(News::Synced(found)).is_err() {
            return;
        }
    }
}

async fn watch(timedated: Proxy<'_>, news: channel::Sender<News>) -> zbus::Result<()> {
    let properties = Proxy::new(timedated.connection(), NAME, PATH, PROPERTIES).await?;
    let mut changes = properties.receive_signal("PropertiesChanged").await?;
    while poll_fn(|cx| Pin::new(&mut changes).poll_next(cx))
        .await
        .is_some()
    {
        if news.send(News::Synced(synced(&timedated).await)).is_err() {
            break;
        }
    }
    Ok(())
}

fn grant(
    bus: impl Fn() -> Builder<'static>,
    inbox: mpsc::Receiver<Wish>,
    news: channel::Sender<News>,
    fixed: bool,
) {
    let connect = async || {
        let connection = bus().build().await?;
        timedated(&connection).await
    };
    let mut timedated = None;
    while let Ok(wish) = inbox.recv() {
        if timedated.is_none() {
            timedated = zbus::block_on(connect())
                .inspect_err(|error| tracing::warn!("no timedated: {error}"))
                .ok();
        }
        tracing::info!("asking timedated: {wish:?}");
        let answer = match &timedated {
            None => News::Failed(wish, Why::Nothing),
            Some(timedated) => match wish {
                Wish::Move(by) => shift(timedated, by.as_micros() as i64, wish),
                Wish::Sync(on) => sync(timedated, on, fixed, &news),
            },
        };
        if news.send(answer).is_err() {
            return;
        }
    }
}

fn shift(timedated: &Proxy<'_>, by: i64, wish: Wish) -> News {
    // Relative, and polkit may ask for a password.
    let body = (by, true, true);
    match zbus::block_on(timedated.call::<_, _, ()>("SetTime", &body)) {
        Ok(()) => News::Done { wish, lasts: true },
        Err(error) => {
            tracing::warn!("timedated would not set the time: {error}");
            News::Failed(wish, why(&error))
        }
    }
}

/// Stop whatever gets the time from the network, until somebody or the next start of the
/// computer starts it again.
async fn stop(connection: &Connection) -> zbus::Result<()> {
    let systemd = Proxy::new(connection, SYSTEMD, SYSTEMD_PATH, MANAGER).await?;
    type Unit = (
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
    let all: Vec<Unit> = systemd.call("ListUnitsByNames", &(&SERVICES[..],)).await?;
    for (name, _, _, active, ..) in all {
        if matches!(active.as_str(), "active" | "activating" | "reloading") {
            tracing::info!("asking systemd to stop {name}");
            // polkit may ask for a password here, too.
            let ask = MethodFlags::ALLOW_INTERACTIVE_AUTH;
            let body = (&name, "replace");
            systemd
                .call_with_flags::<_, _, OwnedObjectPath>("StopUnit", ask, &body)
                .await?;
        }
    }
    Ok(())
}

/// What counts is how things are afterwards: timedated may say that it failed, and have
/// done it.
fn sync(timedated: &Proxy<'_>, on: bool, fixed: bool, news: &channel::Sender<News>) -> News {
    let wish = Wish::Sync(on);
    let stops = fixed && !on;
    let asked = if stops {
        zbus::block_on(stop(timedated.connection()))
    } else {
        zbus::block_on(timedated.call::<_, _, ()>("SetNTP", &(on, true)))
    };
    let refused = asked.err().map(|error| {
        tracing::warn!("could not change network time: {error}");
        why(&error)
    });
    // It may still be stopping. Who was not allowed need not wait for that.
    let wait = matches!(refused, None | Some(Why::Other));
    let end = Instant::now() + SETTLING;
    let found = loop {
        let found = zbus::block_on(synced(timedated));
        if found == Some(on) || !wait || Instant::now() >= end {
            break found;
        }
        sleep(NAP);
    };
    let _ = news.send(News::Synced(found));
    if found == Some(on) {
        News::Done {
            wish,
            lasts: refused.is_none() && !stops,
        }
    } else {
        News::Failed(wish, refused.unwrap_or(Why::Other))
    }
}

fn why(error: &zbus::Error) -> Why {
    let name = match error {
        zbus::Error::MethodError(name, ..) => name.as_str().to_owned(),
        // Those that everybody knows come as these.
        zbus::Error::FDO(error) => error.name().to_string(),
        _ => return Why::Other,
    };
    match &*name {
        "org.freedesktop.DBus.Error.AccessDenied" => Why::NotAllowed,
        "org.freedesktop.DBus.Error.InteractiveAuthorizationRequired" => Why::NobodyAsks,
        "org.freedesktop.timedate1.AutomaticTimeSyncEnabled" => Why::Synced,
        "org.freedesktop.DBus.Error.InvalidArgs" => Why::TooEarly,
        "org.freedesktop.timedate1.NoNTPSupport"
        | "org.freedesktop.DBus.Error.ServiceUnknown"
        | "org.freedesktop.DBus.Error.NameHasNoOwner" => Why::Nothing,
        _ => Why::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::fake::Fake as Bus;
    use jiff::SignedDuration;
    use smithay::reexports::calloop::EventLoop;
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
        task::{Poll, Waker},
    };
    use zbus::{DBusError, interface};

    #[derive(Debug, DBusError)]
    #[zbus(prefix = "org.freedesktop")]
    enum Refusal {
        #[zbus(error)]
        ZBus(zbus::Error),
        #[zbus(name = "timedate1.AutomaticTimeSyncEnabled")]
        Synced(String),
        #[zbus(name = "DBus.Error.InteractiveAuthorizationRequired")]
        Challenge(String),
        #[zbus(name = "DBus.Error.AccessDenied")]
        Denied(String),
        #[zbus(name = "DBus.Error.FileSystemReadOnly")]
        ReadOnly(String),
    }

    /// How a computer that is none answers.
    #[derive(Clone, Copy, PartialEq)]
    enum Mood {
        Fine,
        /// Once somebody has typed a password.
        Asks,
        NoAgent,
        Denies,
        /// It says that it failed, and has done it the next time you look but one.
        Half,
    }

    struct Fake {
        mood: Mood,
        can: bool,
        ntp: Arc<Mutex<bool>>,
        /// What that will be once somebody has looked.
        soon: Mutex<Option<bool>>,
        typed: Typed,
        told: Arc<Mutex<Vec<String>>>,
    }

    /// Whether somebody has typed a password, and who waits for that.
    type Typed = Arc<Mutex<(bool, Option<Waker>)>>;

    impl Fake {
        async fn asked(&self) -> Result<(), Refusal> {
            match self.mood {
                Mood::NoAgent => Err(Refusal::Challenge("Interactive".into())),
                Mood::Denies => Err(Refusal::Denied("no".into())),
                // It answers others meanwhile.
                Mood::Asks => {
                    poll_fn(|cx| {
                        let mut typed = self.typed.lock().unwrap();
                        if typed.0 {
                            return Poll::Ready(());
                        }
                        typed.1 = Some(cx.waker().clone());
                        Poll::Pending
                    })
                    .await;
                    Ok(())
                }
                Mood::Fine | Mood::Half => Ok(()),
            }
        }
    }

    #[interface(name = "org.freedesktop.timedate1")]
    impl Fake {
        async fn set_time(
            &self,
            usec: i64,
            relative: bool,
            interactive: bool,
        ) -> Result<(), Refusal> {
            let told = format!("time {usec} {relative} {interactive}");
            self.told.lock().unwrap().push(told);
            if *self.ntp.lock().unwrap() {
                return Err(Refusal::Synced("Automatic time synchronization".into()));
            }
            self.asked().await
        }

        #[zbus(name = "SetNTP")]
        async fn set_ntp(&self, on: bool, interactive: bool) -> Result<(), Refusal> {
            let told = format!("ntp {on} {interactive}");
            self.told.lock().unwrap().push(told);
            self.asked().await?;
            if self.mood == Mood::Half {
                *self.soon.lock().unwrap() = Some(on);
                return Err(Refusal::ReadOnly("Read-only file system".into()));
            }
            *self.ntp.lock().unwrap() = on;
            Ok(())
        }

        #[zbus(property, name = "CanNTP")]
        fn can_ntp(&self) -> bool {
            self.can
        }

        #[zbus(property, name = "NTP")]
        fn ntp(&self) -> bool {
            let mut ntp = self.ntp.lock().unwrap();
            let is = *ntp;
            *ntp = self.soon.lock().unwrap().take().unwrap_or(is);
            is
        }
    }

    /// systemd, with something that gets the time from the network.
    struct Systemd(Arc<Mutex<bool>>, Arc<Mutex<Vec<String>>>);

    #[interface(name = "org.freedesktop.systemd1.Manager")]
    impl Systemd {
        #[allow(clippy::type_complexity)]
        fn list_units_by_names(
            &self,
            names: Vec<String>,
        ) -> Vec<(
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
        )> {
            let path = || OwnedObjectPath::try_from("/").unwrap();
            let on = *self.0.lock().unwrap();
            let unit = |name: String| {
                let active = if on && name == "chronyd.service" {
                    "active"
                } else {
                    "inactive"
                };
                let none = String::new;
                let active = active.to_owned();
                (
                    name,
                    none(),
                    none(),
                    active,
                    none(),
                    none(),
                    path(),
                    0,
                    none(),
                    path(),
                )
            };
            names.into_iter().map(unit).collect()
        }

        fn stop_unit(
            &self,
            #[zbus(header)] header: zbus::message::Header<'_>,
            name: String,
            mode: String,
        ) -> OwnedObjectPath {
            let flags = header.primary().flags();
            let asks = flags.contains(zbus::message::Flags::ALLOW_INTERACTIVE_AUTH);
            let told = format!("stop {name} {mode} {asks}");
            self.1.lock().unwrap().push(told);
            *self.0.lock().unwrap() = false;
            OwnedObjectPath::try_from("/job").unwrap()
        }
    }

    struct Test {
        _bus: Bus,
        theirs: Option<Connection>,
        ntp: Arc<Mutex<bool>>,
        typed: Typed,
        told: Arc<Mutex<Vec<String>>>,
        timedate: Timedate,
        events: EventLoop<'static, VecDeque<News>>,
        news: VecDeque<News>,
    }

    impl Test {
        /// None for a computer without any such service.
        fn new(mood: Option<Mood>, can: bool, ntp: bool) -> Test {
            Test::with(mood, can, ntp, false)
        }

        /// On one whose services are `fixed`.
        fn with(mood: Option<Mood>, can: bool, ntp: bool, fixed: bool) -> Test {
            let bus = Bus::start();
            let (ntp, told) = (Arc::new(Mutex::new(ntp)), Arc::default());
            let typed = Typed::default();
            let address = bus.address.clone();
            let theirs = mood.map(|mood| {
                let fake = Fake {
                    mood,
                    can,
                    ntp: Arc::clone(&ntp),
                    soon: Mutex::default(),
                    typed: Arc::clone(&typed),
                    told: Arc::clone(&told),
                };
                zbus::block_on(async {
                    let systemd = Systemd(Arc::clone(&ntp), Arc::clone(&told));
                    let builder = Builder::address(&*address).serve_at(PATH, fake);
                    let builder = builder.serve_at(SYSTEMD_PATH, systemd).name(SYSTEMD);
                    builder.name(NAME).build().await
                })
                .unwrap()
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
            Test {
                _bus: bus,
                theirs,
                ntp,
                typed,
                told,
                timedate: Timedate::on(move || Builder::address(&*address), news, fixed).unwrap(),
                events,
                news: VecDeque::new(),
            }
        }

        /// Say that network time changed until somebody hears it. zbus listens only a moment after
        /// the bus says that it does, and what comes in between is lost.
        fn announce(&mut self) -> News {
            let end = Instant::now() + LONG;
            while self.news.is_empty() {
                assert!(Instant::now() < end, "nobody listens");
                zbus::block_on(async {
                    let server = self.theirs.as_ref().unwrap().object_server();
                    let fake = server.interface::<_, Fake>(PATH).await.unwrap();
                    let changed = fake.get().await;
                    changed.n_t_p_changed(fake.signal_emitter()).await.unwrap();
                });
                let nap = Duration::from_millis(50);
                self.events.dispatch(nap, &mut self.news).unwrap();
            }
            self.news.pop_front().unwrap()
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

        fn told(&self) -> Vec<String> {
            self.told.lock().unwrap().clone()
        }
    }

    /// How long something may take, if nothing is broken.
    const LONG: Duration = Duration::from_secs(30);
    const QUARTER: Wish = Wish::Move(SignedDuration::from_mins(-15));

    #[test]
    fn it_moves_the_time_and_lets_polkit_ask() {
        let mut test = Test::new(Some(Mood::Asks), true, false);
        test.timedate.ask(QUARTER);
        // Somebody is typing, and it still answers.
        test.timedate.look();
        assert_eq!(test.next(), News::Synced(Some(false)));
        let waker = {
            let mut typed = test.typed.lock().unwrap();
            typed.0 = true;
            typed.1.take()
        };
        waker.into_iter().for_each(Waker::wake);
        let done = News::Done {
            wish: QUARTER,
            lasts: true,
        };
        assert_eq!(test.next(), done);
        assert_eq!(test.told(), ["time -900000000 true true"]);
    }

    #[test]
    fn it_says_why_not() {
        for (mood, ntp, why) in [
            (Some(Mood::Denies), false, Why::NotAllowed),
            (Some(Mood::NoAgent), false, Why::NobodyAsks),
            (Some(Mood::Fine), true, Why::Synced),
            (None, false, Why::Nothing),
        ] {
            let mut test = Test::new(mood, true, ntp);
            test.timedate.ask(QUARTER);
            assert_eq!(test.next(), News::Failed(QUARTER, why));
        }
    }

    #[test]
    fn the_plug_goes_by_how_things_are() {
        let (pull, plug) = (Wish::Sync(false), Wish::Sync(true));
        let done = |wish, lasts| News::Done { wish, lasts };
        for (mood, was, wish, is, answer) in [
            (Mood::Fine, true, pull, false, done(pull, true)),
            (Mood::Fine, false, plug, true, done(plug, true)),
            // It says no, and does it.
            (Mood::Half, true, pull, false, done(pull, false)),
            (
                Mood::Denies,
                true,
                pull,
                true,
                News::Failed(pull, Why::NotAllowed),
            ),
            (
                Mood::NoAgent,
                false,
                plug,
                false,
                News::Failed(plug, Why::NobodyAsks),
            ),
        ] {
            let mut test = Test::new(Some(mood), true, was);
            test.timedate.ask(wish);
            assert_eq!(test.next(), News::Synced(Some(is)));
            assert_eq!(test.next(), answer);
        }
    }

    #[test]
    fn where_services_are_fixed_it_only_stops_one() {
        let mut test = Test::with(Some(Mood::Fine), true, true, true);
        for (on, lasts) in [(false, false), (true, true)] {
            let wish = Wish::Sync(on);
            test.timedate.ask(wish);
            assert_eq!(test.next(), News::Synced(Some(on)));
            assert_eq!(test.next(), News::Done { wish, lasts });
        }
        assert_eq!(
            test.told(),
            ["stop chronyd.service replace true", "ntp true true"]
        );
        let tmp = tempfile::tempdir().unwrap();
        assert!(!is_fixed(tmp.path().to_str().unwrap()) && !is_fixed("/nowhere"));
    }

    #[test]
    fn it_hears_of_what_others_do() {
        let mut test = Test::new(Some(Mood::Fine), true, true);
        test.timedate.look();
        assert_eq!(test.next(), News::Synced(Some(true)));
        *test.ntp.lock().unwrap() = false;
        assert_eq!(test.announce(), News::Synced(Some(false)));
    }

    #[test]
    fn without_such_a_service_there_is_no_plug() {
        for (mood, can) in [(Some(Mood::Fine), false), (None, true)] {
            let mut test = Test::new(mood, can, true);
            test.timedate.look();
            assert_eq!(test.next(), News::Synced(None));
        }
    }
}
