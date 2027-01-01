//! Notifications as apps send them: org.freedesktop.Notifications, version 1.3.
//!
//! It answers on threads of its own and tells the program what came. What
//! becomes of a message is up to `beeper.rs`.

use crate::files::parent_of;
use defenestrate_world::beeper::{Action, Message, Urgency};
use smithay::reexports::calloop::channel;
use std::{
    collections::HashMap,
    future::poll_fn,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::Duration,
};
use zbus::{
    Connection, OwnedVariant,
    connection::Builder,
    export::futures_core::Stream,
    fdo::{self, DBusProxy, RequestNameFlags, RequestNameReply},
    interface,
    message::Header,
};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// The key of what a click on a message does, where one can click on them.
pub const DEFAULT: &str = "default";
/// How long a passing message lasts if its app does not say.
const PASSING: Duration = Duration::from_secs(10);

/// Why a message is over, as apps are told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Expired = 1,
    Dismissed = 2,
    Withdrawn = 3,
    Dropped = 4,
}

/// Who sent a message, as far as finding their window goes.
#[derive(Debug, Clone, Default)]
pub struct Origin {
    /// Their process, then the one that started it, and so on.
    pub pids: Vec<u32>,
    /// The name of their desktop file.
    pub entry: Option<String>,
}

pub enum News {
    Message {
        message: Box<Message>,
        origin: Origin,
        /// How long it is good for.
        lasts: Option<Duration>,
        /// The app makes a sound itself, or wants none.
        quiet: bool,
    },
    /// The app takes this one back.
    Withdrawn(u32),
    /// The apps of these have gone, and wait for nothing any more.
    Left(Vec<u32>),
}

/// The apps that wait for something to happen to a message, by its number.
#[derive(Default)]
struct Waiting {
    last: u32,
    apps: HashMap<u32, String>,
}

type Shared = Arc<Mutex<Waiting>>;

fn lock(waiting: &Shared) -> MutexGuard<'_, Waiting> {
    waiting.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Waiting {
    fn number(&mut self, replaces: u32, app: &str) -> u32 {
        // The number may be from before us, and somebody else's by now.
        let taken = self.apps.get(&replaces).is_some_and(|other| other != app);
        if replaces != 0 && !taken {
            // Even if it is long gone, or never was: they ask for this one.
            self.last = self.last.max(replaces);
            return replaces;
        }
        loop {
            self.last = self.last.wrapping_add(1);
            if self.last != 0 && !self.apps.contains_key(&self.last) {
                return self.last;
            }
        }
    }
}

/// Something to tell an app.
struct Signal {
    app: String,
    id: u32,
    what: What,
}

enum What {
    Closed(Reason),
    Token(String),
    Invoked(String),
}

/// Our side of it.
pub struct Service {
    waiting: Shared,
    signals: mpsc::Sender<Signal>,
    /// Who shows notifications on this bus, if we do not. Once they leave, we do.
    pub rival: Option<String>,
}

impl Service {
    /// Answer on the bus with this address.
    pub fn start(address: &str, news: channel::Sender<News>) -> zbus::Result<Service> {
        let waiting = Shared::default();
        let desk = Desk {
            waiting: waiting.clone(),
            news: news.clone(),
        };
        let (connection, rival) = zbus::block_on(async {
            let connection = Builder::address(address)
                .serve_at(PATH, desk)
                // Or a message could overtake the one it replaces.
                .serve_calls_sequentially(true)
                .build()
                .await?;
            // Wait in line for the name, and let nobody take it from us.
            let flags = RequestNameFlags::empty();
            let rival = match connection.request_name_with_flags(NAME, flags).await? {
                RequestNameReply::InQueue => Some(owner(&connection).await),
                _ => None,
            };
            zbus::Result::Ok((connection, rival))
        })?;
        let (signals, inbox) = mpsc::channel();
        let (theirs, ours) = (connection.clone(), waiting.clone());
        thread::Builder::new()
            .name("notified".into())
            .spawn(move || zbus::block_on(tell(connection, inbox)))?;
        thread::Builder::new()
            .name("departures".into())
            .spawn(move || {
                if let Err(error) = zbus::block_on(watch(theirs, ours, news)) {
                    tracing::warn!("not watching who leaves the bus: {error}");
                }
            })?;
        Ok(Service {
            waiting,
            signals,
            rival,
        })
    }

    /// This message is over. Its app hears of it once.
    pub fn close(&self, id: u32, why: Reason) {
        let app = lock(&self.waiting).apps.remove(&id);
        if let Some(app) = app {
            self.send(app, id, What::Closed(why));
        }
    }

    /// Have the app do this. It may show the token for its window to be let
    /// forward.
    pub fn invoke(&self, id: u32, key: &str, token: &str) {
        let app = lock(&self.waiting).apps.get(&id).cloned();
        if let Some(app) = app {
            self.send(app.clone(), id, What::Token(token.into()));
            self.send(app, id, What::Invoked(key.into()));
        }
    }

    fn send(&self, app: String, id: u32, what: What) {
        // That only fails once the bus is gone, and the apps with it.
        let _ = self.signals.send(Signal { app, id, what });
    }
}

/// The program that has our name.
async fn owner(connection: &Connection) -> String {
    let find = async {
        let bus = DBusProxy::new(connection).await.ok()?;
        let name = NAME.try_into().ok()?;
        let pid = bus.get_connection_unix_process_id(name).await.ok()?;
        let line = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        let program = line.split(|byte| *byte == 0).next()?;
        program_name(&String::from_utf8_lossy(program))
    };
    let found = find.await;
    found.unwrap_or_else(|| "Another program".into())
}

/// What to call it. NixOS runs some as `.dunst-wrapped`.
fn program_name(path: &str) -> Option<String> {
    let name = path.rsplit('/').next()?.trim_start_matches('.');
    let name = name.strip_suffix("-wrapped").unwrap_or(name);
    (!name.is_empty()).then(|| name.to_owned())
}

async fn tell(connection: Connection, inbox: mpsc::Receiver<Signal>) {
    while let Ok(Signal { app, id, what }) = inbox.recv() {
        let app = Some(app.as_str());
        let sent = match what {
            What::Closed(why) => {
                let body = (id, why as u32);
                connection
                    .emit_signal(app, PATH, NAME, "NotificationClosed", &body)
                    .await
            }
            What::Token(token) => {
                let body = (id, token);
                connection
                    .emit_signal(app, PATH, NAME, "ActivationToken", &body)
                    .await
            }
            What::Invoked(key) => {
                let body = (id, key);
                connection
                    .emit_signal(app, PATH, NAME, "ActionInvoked", &body)
                    .await
            }
        };
        if let Err(error) = sent {
            tracing::warn!("could not tell an app about its notification: {error}");
        }
    }
}

/// Notice when apps that wait for an answer leave.
async fn watch(
    connection: Connection,
    waiting: Shared,
    news: channel::Sender<News>,
) -> zbus::Result<()> {
    let bus = DBusProxy::new(&connection).await?;
    let mut changes = bus.receive_name_owner_changed().await?;
    while let Some(change) = poll_fn(|cx| Pin::new(&mut changes).poll_next(cx)).await {
        let change = change.args()?;
        if change.new_owner.is_some() {
            continue;
        }
        let mut left = Vec::new();
        lock(&waiting).apps.retain(|id, app| {
            let gone = app.as_str() == change.name.as_str();
            if gone {
                left.push(*id);
            }
            !gone
        });
        if !left.is_empty() && news.send(News::Left(left)).is_err() {
            break;
        }
    }
    Ok(())
}

/// The side of it that apps see.
struct Desk {
    waiting: Shared,
    news: channel::Sender<News>,
}

type Hints = HashMap<String, OwnedVariant>;

fn flag(hints: &Hints, name: &str) -> bool {
    hints
        .get(name)
        .is_some_and(|hint| bool::try_from(hint).unwrap_or(false))
}

fn words(hints: &Hints, name: &str) -> Option<String> {
    let hint = <&str>::try_from(hints.get(name)?).ok()?;
    (!hint.is_empty()).then(|| hint.to_owned())
}

/// The numbers of a process and all above it, up to ours.
fn ancestry(pid: u32) -> Vec<u32> {
    let above = |pid: &u32| parent_of(*pid).filter(|parent| *parent > 1);
    let all = std::iter::successors(Some(pid), above).take(32);
    all.take_while(|pid| *pid != std::process::id()).collect()
}

#[interface(name = "org.freedesktop.Notifications")]
impl Desk {
    fn get_capabilities(&self) -> Vec<&'static str> {
        vec!["actions", "body", "persistence"]
    }

    fn get_server_information(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        (
            "Defenestrate",
            "Defenestrate",
            env!("CARGO_PKG_VERSION"),
            "1.3",
        )
    }

    // The protocol has this many.
    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        _app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: Hints,
        expire_timeout: i32,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> fdo::Result<u32> {
        let sender = header.sender().ok_or_else(|| {
            let why = "nobody to answer to";
            fdo::Error::Failed(why.into())
        })?;
        // Now, as programs like notify-send end as soon as we answer.
        let bus = DBusProxy::new(connection).await?;
        let pid = bus.get_connection_unix_process_id(sender.to_owned().into());
        let origin = Origin {
            pids: pid.await.map(ancestry).unwrap_or_default(),
            entry: words(&hints, "desktop-entry"),
        };
        let urgency = match hints.get("urgency").map(u8::try_from) {
            Some(Ok(0)) => Urgency::Low,
            Some(Ok(2)) => Urgency::Critical,
            _ => Urgency::Normal,
        };
        let transient = flag(&hints, "transient");
        let lasts = match expire_timeout {
            _ if urgency == Urgency::Critical => None,
            1.. => Some(Duration::from_millis(expire_timeout as u64)),
            0 => None,
            _ => transient.then_some(PASSING),
        };
        let pairs = actions.as_chunks::<2>().0.iter();
        let (default, others): (Vec<_>, Vec<_>) = pairs
            .map(|[key, label]| Action {
                key: key.clone(),
                label: label.clone(),
            })
            .partition(|action| action.key == DEFAULT);
        let app = if app_name.trim().is_empty() {
            origin.entry.clone().unwrap_or_default()
        } else {
            app_name
        };
        let id = {
            let mut waiting = lock(&self.waiting);
            let id = waiting.number(replaces_id, sender.as_str());
            waiting.apps.insert(id, sender.to_string());
            id
        };
        let message = Message {
            id,
            app,
            summary,
            body,
            urgency,
            actions: others,
            default: (!default.is_empty()).then(|| DEFAULT.to_owned()),
            resident: flag(&hints, "resident"),
            transient,
            ..Message::default()
        };
        let news = News::Message {
            message: Box::new(message),
            origin,
            lasts,
            quiet: flag(&hints, "suppress-sound"),
        };
        let closing = |_| fdo::Error::Failed("the beeper is off".into());
        self.news.send(news).map_err(closing)?;
        Ok(id)
    }

    async fn close_notification(
        &self,
        id: u32,
        #[zbus(connection)] connection: &Connection,
    ) -> fdo::Result<()> {
        let Some(app) = lock(&self.waiting).apps.remove(&id) else {
            // As the protocol has it: an error that says nothing.
            return Err(fdo::Error::Failed(String::new()));
        };
        let _ = self.news.send(News::Withdrawn(id));
        let body = (id, Reason::Withdrawn as u32);
        connection
            .emit_signal(Some(app), PATH, NAME, "NotificationClosed", &body)
            .await?;
        Ok(())
    }

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn activation_token(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        id: u32,
        activation_token: &str,
    ) -> zbus::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rival_has_a_name() {
        let name = |path| program_name(path);
        assert_eq!(name("/nix/store/x/bin/.dunst-wrapped").unwrap(), "dunst");
        assert_eq!(name("mako").unwrap(), "mako");
        assert_eq!(name(""), None);
    }

    /// We stop nobody who shows them already, and do it once they have left.
    #[test]
    fn what_a_rival_leaves_is_ours() {
        // Elsewhere than in `nix develop` there may be no dbus-daemon.
        let bus = match crate::bus::Bus::start() {
            Ok(bus) => bus,
            Err(_) if std::env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_none() => return,
            Err(error) => panic!("{error:#}"),
        };
        let connect = || zbus::block_on(Builder::address(&*bus.address).build()).unwrap();
        let (rival, app) = (connect(), connect());
        zbus::block_on(rival.request_name(NAME)).unwrap();
        let owner = || {
            let owner = zbus::block_on(async {
                let bus = DBusProxy::new(&app).await?;
                bus.get_name_owner(NAME.try_into()?).await
            });
            owner.map(|owner| owner.to_string()).ok()
        };
        let theirs = rival.unique_name().unwrap().to_string();

        let (news, _inbox) = channel::channel();
        let service = Service::start(&bus.address, news).unwrap();
        assert!(service.rival.is_some());
        assert_eq!(owner(), Some(theirs.clone()));

        zbus::block_on(rival.release_name(NAME)).unwrap();
        let ours = owner().expect("nobody has it");
        assert_ne!(ours, theirs);
        // And it is we who answer.
        let call = app.call_method(Some(NAME), PATH, Some(NAME), "GetServerInformation", &());
        let reply = zbus::block_on(call).unwrap();
        let (name, ..): (String, String, String, String) = reply.body().deserialize().unwrap();
        assert_eq!(name, "Defenestrate");
        // Nobody takes it from us.
        zbus::block_on(rival.request_name(NAME)).unwrap_err();
        assert_eq!(owner(), Some(ours));
    }

    #[test]
    fn numbers_are_never_nought_nor_taken() {
        let mut waiting = Waiting::default();
        assert_eq!(waiting.number(0, ":1.1"), 1);
        assert_eq!(waiting.number(7, ":1.1"), 7);
        assert_eq!(waiting.number(0, ":1.1"), 8, "7 may still be there to read");
        waiting.last = u32::MAX;
        waiting.apps.insert(1, ":1.1".into());
        assert_eq!(waiting.number(0, ":1.1"), 2);
        assert_eq!(waiting.number(1, ":1.1"), 1);
        assert_eq!(waiting.number(1, ":1.2"), 3, "that is another app's");
    }
}
