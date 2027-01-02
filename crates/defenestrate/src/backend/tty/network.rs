//! The computer's Wi-Fi, by way of NetworkManager on the system bus.
//!
//! This is the only code that changes it. It takes the seat of a real terminal to make a
//! [`Network`], so nothing nested or headless can have one, nor can a test.
//!
//! All it says comes from one look at everything NetworkManager has, taken again whenever
//! that says that something changed. Wishes have a thread and a connection of their own
//! without a time limit, as polkit may ask for a password.
//!
//! While you hold the antenna, or wait for what came of it, this is a secret agent too:
//! NetworkManager asks that for the password of a network it knows when the one it has is no
//! good. It answers only for the network that you asked for, and with what you typed. Being
//! asked for another is how we learn that a password was wrong.
//!
//! With WPA3 it never asks, whatever the password. There the access point refuses it, which the
//! kernel tells us ([`refusals`]).
//!
//! A password stays in its [`Secret`] but for the message that takes it to NetworkManager.
//! It is never logged.

mod refusals;

use super::polkit::login_name;
use crate::{
    guard::Secret,
    tuner::{Deed, Link, News, Radio, Stage, Tuner, Why, Wish},
};
use anyhow::Result;
use defenestrate_world::sky::{Heard, Kind, Net};
use smithay::{backend::session::libseat::LibSeatSession, reexports::calloop::channel};
use std::{
    collections::{HashMap, HashSet},
    fs,
    future::poll_fn,
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{self, RecvTimeoutError},
    },
    task::Poll,
    thread,
    time::{Duration, Instant},
};
use zbus::{
    Connection, DBusError, MatchRule, Message, MessageStream, OwnedObjectPath, OwnedVariant, Proxy,
    Variant,
    connection::Builder,
    export::{
        futures_core::Stream,
        serde::{Serialize, Serializer},
    },
    fdo::{self, DBusProxy, ManagedObjects},
    interface,
    message::{Header, Type},
    proxy::CacheProperties,
};

const NAME: &str = "org.freedesktop.NetworkManager";
const PATH: &str = "/org/freedesktop/NetworkManager";
/// Where it lists all that it has.
const ROOT: &str = "/org/freedesktop";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const ACCESS_POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const PROFILE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const AGENTS: &str = "org.freedesktop.NetworkManager.AgentManager";
const AGENTS_PATH: &str = "/org/freedesktop/NetworkManager/AgentManager";
/// NetworkManager looks for an agent here and nowhere else.
const AGENT_PATH: &str = "/org/freedesktop/NetworkManager/SecretAgent";
const OBJECTS: &str = "org.freedesktop.DBus.ObjectManager";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// May a user change what is for everybody?
const FOR_ALL: &str = "org.freedesktop.NetworkManager.settings.modify.system";

/// `NMDeviceType`, `NM80211Mode`, `NM80211ApFlags` and `NM80211ApSecurityFlags`.
const WIFI: u32 = 2;
const INFRASTRUCTURE: u32 = 2;
const PRIVACY: u32 = 0x1;
const PSK: u32 = 0x100;
const ACCOUNTS: u32 = 0x200 | 0x2000;
const SAE: u32 = 0x400;
const OWE: u32 = 0x800;
/// `NMDeviceState`.
const UNMANAGED: u32 = 10;
const PREPARE: u32 = 40;
const IP_CONFIG: u32 = 70;
const ACTIVATED: u32 = 100;
const DEVICE_FAILED: u32 = 120;
/// `NMActiveConnectionState`.
const ACTIVE_ON: u32 = 2;
const ACTIVE_OVER: u32 = 4;
/// `NMConnectivityState`.
const PORTAL: u32 = 2;
const FULL: u32 = 4;
/// `NMSecretAgentGetSecretsFlags`: those that there were are wrong.
const REQUEST_NEW: u32 = 0x2;
/// `NMSettingsUpdate2Flags`.
const TO_DISK: u32 = 0x1;

const WIFI_SETTINGS: &str = "802-11-wireless";
const SECURITY: &str = "802-11-wireless-security";

/// How long it has to say how things are.
const PATIENCE: Duration = Duration::from_secs(10);
/// How strong each access point is changes all the time.
const DRIFT: Duration = Duration::from_secs(1);
/// How long to wait before we look for the bus again.
const RETRY: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 5000 });
/// How long what you asked for last may take to be undone as the session ends.
const PARTING: Duration = Duration::from_secs(2);
/// What WPA takes at least. Others take whatever their access point does.
const SHORTEST: usize = 8;

type Props = HashMap<String, OwnedVariant>;

pub struct Network {
    events: mpsc::Sender<Event>,
    /// Nothing comes of it but its end, once all is done.
    over: mpsc::Receiver<()>,
}

impl Network {
    /// The session is proof that this is one.
    pub fn new(_: &LibSeatSession, news: channel::Sender<News>) -> Result<Network> {
        let user = login_name(rustix::process::getuid().as_raw());
        let network = Network::on(Builder::system, news, user)?;
        let events = network.events.clone();
        // It ends with the program, or with the first refusal after us.
        thread::Builder::new()
            .name("network-refusals".into())
            .spawn(move || {
                let tell = |who| events.send(Event::Denied(who)).is_ok();
                if let Err(error) = refusals::listen(tell) {
                    tracing::warn!("wrong passwords may take a while to show: {error}");
                }
            })?;
        Ok(network)
    }

    fn on(
        bus: impl Fn() -> Builder<'static> + Clone + Send + 'static,
        news: channel::Sender<News>,
        user: Option<String>,
    ) -> Result<Network> {
        let (events, inbox) = mpsc::channel();
        let (jobs, to_do) = mpsc::channel();
        let (end, over) = mpsc::channel::<()>();
        let (theirs, told) = (bus.clone(), events.clone());
        thread::Builder::new()
            .name("network-wishes".into())
            .spawn(move || {
                let _end = end;
                work(theirs, to_do, told, user);
            })?;
        let ours = events.clone();
        thread::Builder::new()
            .name("network-looks".into())
            .spawn(move || listen(bus, &inbox, &ours, &jobs, &news))?;
        Ok(Network { events, over })
    }

    fn tell(&self, event: Event) {
        let _ = self.events.send(event);
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        self.tell(Event::Gone);
        // A network that has not worked yet must not stay behind.
        let _ = self.over.recv_timeout(PARTING);
    }
}

impl Tuner for Network {
    fn look(&self) {
        self.tell(Event::Look);
    }

    fn scan(&self) {
        self.tell(Event::Scan);
    }

    fn hold(&self, held: bool) {
        self.tell(Event::Hold(held));
    }

    fn ask(&self, wish: Wish) {
        self.tell(Event::Ask(wish));
    }
}

/// Not `Debug`, as there may be a password in it.
enum Event {
    Look,
    Scan,
    Hold(bool),
    Ask(Wish),
    /// NetworkManager came or went.
    Owner(Option<String>),
    /// Something is not as it was when we looked.
    Changed,
    /// Nothing but how strong access points are.
    Drifted,
    /// Somebody changed this profile.
    Edited(String),
    /// The device gave up, for this reason.
    DeviceFailed(u32),
    /// This connection is no more.
    Over(String),
    /// The agent was asked for a password that it does not have, for the try with this number.
    Lacking(u64),
    /// This access point says that the password is wrong.
    Denied(refusals::Refusal),
    /// What came of the try with this number.
    Began(u64, Result<Begun, Why>),
    Refused(Deed, Why),
    /// It works, but is not on the disk.
    Unsaved(Net),
    /// The bus is gone.
    Lost,
    /// We are.
    Gone,
}

/// A connection that is under way, and its profile if that is new.
struct Begun {
    active: String,
    profile: Option<String>,
}

/// A saved network whose password is no good any more, and the one that may be.
struct Renewal {
    saved: Saved,
    security: &'static str,
    secret: Secret,
}

/// Where a saved network is, and which it is.
#[derive(Clone)]
struct Saved {
    profile: String,
    uuid: String,
}

/// What may take as long as somebody takes to type a password.
enum Job {
    /// Use what it has saved.
    Join {
        number: u64,
        device: String,
        profile: String,
    },
    JoinNew(u64, String, Box<New>),
    Leave(String),
    Radio(bool),
    /// It works, so it goes on the disk.
    Keep(String, Net),
    Forget(String),
    /// Do not try any longer.
    Stop(String),
    /// Give what is saved the password that got us in.
    Renew(Box<Renewal>, Net),
}

struct New {
    ap: String,
    ssid: Vec<u8>,
    uuid: String,
    security: Option<&'static str>,
    secret: Option<Secret>,
    /// Only to try a password for this one. It is like that but for the password, and is gone
    /// once we leave it.
    like: Option<Saved>,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reading what it says.
fn number(props: &Props, name: &str) -> u32 {
    match props.get(name).map(|value| &**value) {
        Some(Variant::U32(value)) => *value,
        Some(Variant::U8(value)) => (*value).into(),
        _ => 0,
    }
}

fn is(props: &Props, name: &str) -> Option<bool> {
    match props.get(name).map(|value| &**value) {
        Some(Variant::Bool(value)) => Some(*value),
        _ => None,
    }
}

fn text(props: &Props, name: &str) -> Option<String> {
    match props.get(name).map(|value| &**value) {
        Some(Variant::Str(value)) => Some(value.to_string()),
        _ => None,
    }
}

/// An object, unless it is none.
fn object(props: &Props, name: &str) -> Option<String> {
    match props.get(name).map(|value| &**value) {
        Some(Variant::ObjectPath(path)) if path.as_str() != "/" => Some(path.to_string()),
        _ => None,
    }
}

fn objects(props: &Props, name: &str) -> Vec<String> {
    let Some(Variant::Array(all)) = props.get(name).map(|value| &**value) else {
        return Vec::new();
    };
    let path = |one: &Variant<'_>| match one {
        Variant::ObjectPath(path) => Some(path.to_string()),
        _ => None,
    };
    all.iter().filter_map(path).collect()
}

fn bytes(props: &Props, name: &str) -> Vec<u8> {
    let Some(Variant::Array(all)) = props.get(name).map(|value| &**value) else {
        return Vec::new();
    };
    let byte = |one: &Variant<'_>| match one {
        Variant::U8(byte) => Some(*byte),
        _ => None,
    };
    all.iter().filter_map(byte).collect()
}

/// A network that it has been told of.
#[derive(Debug, Clone, PartialEq)]
struct Profile {
    net: Net,
    uuid: String,
    /// When it was last on it.
    used: u64,
}

impl Profile {
    /// Nothing if it is for something else, such as a hotspot of our own.
    fn read(settings: &HashMap<String, Props>) -> Option<Profile> {
        let about = settings.get("connection")?;
        let wifi = settings.get(WIFI_SETTINGS)?;
        let mode = text(wifi, "mode");
        if text(about, "type")? != WIFI_SETTINGS || mode.is_some_and(|m| m != "infrastructure") {
            return None;
        }
        let management = settings.get(SECURITY).map(|security| {
            // Without a word on it there would be no such setting.
            text(security, "key-mgmt").unwrap_or_default()
        });
        let kind = match management.as_deref() {
            None | Some("owe") => Kind::Open,
            // `none` is WEP.
            Some("none" | "wpa-psk" | "sae") => Kind::Password,
            Some(_) => Kind::Account,
        };
        let used = match about.get("timestamp").map(|value| &**value) {
            Some(Variant::U64(when)) => *when,
            _ => 0,
        };
        Some(Profile {
            net: Net {
                ssid: bytes(wifi, "ssid"),
                kind,
            },
            uuid: text(about, "uuid").unwrap_or_default(),
            used,
        })
    }
}

/// An access point.
struct Point {
    path: String,
    /// Its hardware address, in capitals.
    address: String,
    net: Net,
    strength: u8,
    /// How to get in with a new profile, as `key-mgmt` has it.
    security: Option<&'static str>,
}

impl Point {
    fn read(path: &str, props: &Props) -> Option<Point> {
        let ssid = bytes(props, "Ssid");
        // A hidden one has no name.
        if ssid.iter().all(|byte| *byte == 0) || number(props, "Mode") != INFRASTRUCTURE {
            return None;
        }
        let takes = number(props, "WpaFlags") | number(props, "RsnFlags");
        let (kind, security) = if takes & PSK != 0 {
            (Kind::Password, Some("wpa-psk"))
        } else if takes & SAE != 0 {
            (Kind::Password, Some("sae"))
        } else if takes & ACCOUNTS != 0 {
            (Kind::Account, None)
        } else if takes & OWE != 0 {
            (Kind::Open, Some("owe"))
        } else if takes == 0 && number(props, "Flags") & PRIVACY != 0 {
            (Kind::Password, Some("none"))
        } else {
            (Kind::Open, None)
        };
        Some(Point {
            path: path.to_owned(),
            address: text(props, "HwAddress").unwrap_or_default().to_uppercase(),
            net: Net { ssid, kind },
            strength: number(props, "Strength").min(100) as u8,
            security,
        })
    }
}

/// What NetworkManager had when we last looked.
struct Seen {
    radio: Radio,
    device: Option<String>,
    /// What the kernel calls that device.
    index: Option<u32>,
    points: Vec<Point>,
    link: Link,
    /// The connection of that device, and its state.
    active: Option<(String, u32)>,
}

impl Seen {
    fn nothing(radio: Radio) -> Seen {
        Seen {
            radio,
            device: None,
            index: None,
            points: Vec::new(),
            link: Link::None,
            active: None,
        }
    }

    fn read(all: &ManagedObjects, profiles: &HashMap<String, Option<Profile>>) -> Seen {
        let all: HashMap<&str, _> = all.iter().map(|(path, has)| (path.as_str(), has)).collect();
        let props =
            |path: &str, interface: &str| -> Option<&Props> { all.get(path)?.get(interface) };
        let Some(manager) = props(PATH, NAME) else {
            return Seen::nothing(Radio::Silent);
        };
        let mut devices: Vec<(&str, &Props)> = all
            .keys()
            .filter_map(|path| Some((*path, props(path, DEVICE)?)))
            .filter(|(_, device)| number(device, "DeviceType") == WIFI)
            .filter(|(_, device)| number(device, "State") != UNMANAGED)
            .collect();
        // The one that is on a network, and otherwise always the same.
        devices.sort_by_key(|(path, device)| (object(device, "ActiveConnection").is_none(), *path));
        let device = devices.first().copied();
        let radio = if is(manager, "WirelessHardwareEnabled") == Some(false) {
            Radio::Blocked
        } else if device.is_none() {
            Radio::Missing
        } else if is(manager, "WirelessEnabled") == Some(false) {
            Radio::Off
        } else {
            Radio::On
        };
        let Some((path, device)) = device.filter(|_| radio == Radio::On) else {
            return Seen::nothing(radio).with(device);
        };
        let point = |path: &String| Point::read(path, props(path, ACCESS_POINT)?);
        let wireless = props(path, WIRELESS);
        let points = wireless.map_or_else(Vec::new, |has| objects(has, "AccessPoints"));
        let points: Vec<Point> = points.iter().filter_map(point).collect();

        let connection = object(device, "ActiveConnection");
        let active = connection.and_then(|path| {
            let state = number(props(&path, ACTIVE)?, "State");
            Some((path, state))
        });
        let net = active.as_ref().and_then(|(path, _)| {
            let of = object(props(path, ACTIVE)?, "Connection")?;
            match profiles.get(&of) {
                Some(Some(profile)) => Some(profile.net.clone()),
                // Somebody else's, which we may not read.
                _ => Some(point(&object(wireless?, "ActiveAccessPoint")?)?.net),
            }
        });
        let link = match (net, number(device, "State")) {
            (Some(net), PREPARE..IP_CONFIG) => Link::Joining(net, Stage::Knocking),
            (Some(net), IP_CONFIG..ACTIVATED) => Link::Joining(net, Stage::Waiting),
            (Some(net), ACTIVATED) => {
                let found = ["Ip4Connectivity", "Ip6Connectivity"].map(|name| number(device, name));
                let asks = found.contains(&PORTAL) && !found.contains(&FULL);
                // Whatever page we open there, we are sent to theirs.
                let page = asks.then(|| text(manager, "ConnectivityCheckUri").unwrap_or_default());
                Link::On { net, page }
            }
            _ => Link::None,
        };
        Seen {
            radio,
            device: Some(path.to_owned()),
            index: text(device, "Interface").and_then(|name| refusals::index(&name)),
            points,
            link,
            active,
        }
    }

    fn with(mut self, device: Option<(&str, &Props)>) -> Seen {
        self.device = device.map(|(path, _)| path.to_owned());
        self
    }
}

/// What you asked for, until it is over.
struct Try {
    number: u64,
    net: Net,
    /// Its profile, if that is new: what it is called, and where it is once we know.
    uuid: Option<String>,
    profile: Option<String>,
    active: Option<String>,
    /// What to save if that was the password, when its network is saved already.
    renews: Option<Renewal>,
    /// Somebody wanted to know another password.
    wrong: bool,
    /// Which access points refused a password, and at which connection the device was then, or
    /// was next.
    refused: Vec<(String, Option<String>)>,
    /// The last connection since then that was let in, and waited for an address.
    let_in: Option<String>,
}

struct Ear {
    connection: Connection,
    jobs: mpsc::Sender<Job>,
    /// Who NetworkManager is on the bus.
    owner: Option<String>,
    desk: Arc<Mutex<Desk>>,
    registered: bool,
    held: bool,
    seen: Seen,
    /// By their paths. None is for those that are no Wi-Fi networks, or not for us to read.
    profiles: HashMap<String, Option<Profile>>,
    /// Those that are not like that any more. Until we look again that is the best we know.
    edited: HashSet<String>,
    /// New ones that do not count, as they have not worked.
    unproven: HashSet<String>,
    /// Those whose saved password did not get us in. NetworkManager would use it again.
    outdated: HashSet<Net>,
    tries: u64,
    trying: Option<Try>,
    /// Since the last try: why the device gave up, and which connections are over.
    reason: Option<u32>,
    over: HashSet<String>,
    /// What we said last.
    said: Said,
}

#[derive(Default)]
struct Said {
    radio: Option<Radio>,
    heard: Option<(Vec<Heard>, Vec<Net>)>,
    link: Option<Link>,
}

/// Connect, and have another thread tell of changes.
async fn connect(
    bus: &impl Fn() -> Builder<'static>,
    events: mpsc::Sender<Event>,
    jobs: mpsc::Sender<Job>,
) -> zbus::Result<Ear> {
    let desk = Arc::<Mutex<Desk>>::default();
    let agent = Agent {
        desk: Arc::clone(&desk),
        events: events.clone(),
    };
    let connection = bus()
        .method_timeout(PATIENCE)
        .serve_at(AGENT_PATH, agent)
        .build()
        .await?;
    let dbus = DBusProxy::new(&connection).await?;
    // First, so that we miss nothing.
    let owners = dbus
        .receive_name_owner_changed_with_args(&[(0, NAME)])
        .await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(NAME)
        .build()?;
    let signals = MessageStream::for_match_rule(rule, &connection, None).await?;
    let owner = match dbus.get_name_owner(NAME.try_into()?).await {
        Ok(owner) => Some(owner.to_string()),
        Err(_) => None,
    };
    let (told, from) = (events.clone(), owner.clone());
    thread::Builder::new()
        .name("network-changes".into())
        .spawn(move || zbus::block_on(watch(from, owners, signals, &told)))
        .map_err(|error| zbus::Error::InputOutput(error.into()))?;
    let mut ear = Ear {
        connection,
        jobs,
        owner: None,
        desk,
        registered: false,
        held: false,
        seen: Seen::nothing(Radio::Silent),
        profiles: HashMap::new(),
        edited: HashSet::new(),
        unproven: HashSet::new(),
        outdated: HashSet::new(),
        tries: 0,
        trying: None,
        reason: None,
        over: HashSet::new(),
        said: Said::default(),
    };
    ear.found(owner);
    Ok(ear)
}

/// Keep looking for as long as there is somebody to tell, whatever becomes of the bus.
fn listen(
    bus: impl Fn() -> Builder<'static>,
    inbox: &mpsc::Receiver<Event>,
    events: &mpsc::Sender<Event>,
    jobs: &mpsc::Sender<Job>,
    news: &channel::Sender<News>,
) {
    let mut held = false;
    loop {
        match zbus::block_on(connect(&bus, events.clone(), jobs.clone())) {
            Ok(mut ear) => {
                ear.held = held;
                if ear.serve(inbox, news) {
                    return;
                }
                held = ear.held;
                tracing::warn!("the system bus is gone, and NetworkManager with it");
            }
            Err(error) => tracing::warn!("no word from NetworkManager: {error}"),
        }
        let _ = news.send(News::Radio(Radio::Silent));
        let until = Instant::now() + RETRY;
        while let Ok(event) = inbox.recv_timeout(until.saturating_duration_since(Instant::now())) {
            match event {
                Event::Gone => return,
                Event::Hold(now) => held = now,
                Event::Ask(Wish::Join(net, _)) => {
                    let _ = news.send(News::Failed(net, Why::Other));
                }
                Event::Ask(Wish::Leave) => {
                    let _ = news.send(News::Refused(Deed::Leave, Why::Other));
                }
                Event::Ask(Wish::Radio(_)) => {
                    let _ = news.send(News::Refused(Deed::Radio, Why::Other));
                }
                _ => {}
            }
        }
    }
}

/// Tell of what changed, in the order in which it did.
async fn watch(
    mut owner: Option<String>,
    mut owners: fdo::NameOwnerChangedStream,
    mut signals: MessageStream,
    events: &mpsc::Sender<Event>,
) {
    loop {
        let event = poll_fn(|cx| {
            if let Poll::Ready(change) = Pin::new(&mut owners).poll_next(cx) {
                return Poll::Ready(change.map(|change| {
                    let args = change.args().ok();
                    let new =
                        args.and_then(|args| args.new_owner().as_ref().map(|n| n.to_string()));
                    Some(Event::Owner(new))
                }));
            }
            Pin::new(&mut signals).poll_next(cx).map(|signal| {
                signal.map(|signal| {
                    // Anybody may send us one, whatever we have the bus send.
                    let signal = signal.ok()?;
                    let sender = signal.header().sender().map(ToString::to_string);
                    event(&signal).filter(|_| sender.is_some() && sender == owner)
                })
            })
        })
        .await;
        let event = match event {
            None => Event::Lost,
            Some(None) => continue,
            Some(Some(event)) => event,
        };
        if let Event::Owner(new) = &event {
            owner.clone_from(new);
        }
        let last = matches!(event, Event::Lost);
        if events.send(event).is_err() || last {
            return;
        }
    }
}

/// What a signal means to us, if anything.
fn event(signal: &Message) -> Option<Event> {
    let header = signal.header();
    let path = header.path()?.to_string();
    let (interface, member) = (header.interface()?.as_str(), header.member()?.as_str());
    let body = signal.body();
    match (interface, member) {
        (DEVICE, "StateChanged") => {
            let (new, _, reason) = body.deserialize::<(u32, u32, u32)>().ok()?;
            Some(if new == DEVICE_FAILED {
                Event::DeviceFailed(reason)
            } else {
                Event::Changed
            })
        }
        (ACTIVE, "StateChanged") => {
            let (state, _) = body.deserialize::<(u32, u32)>().ok()?;
            Some(if state >= ACTIVE_OVER {
                Event::Over(path)
            } else {
                Event::Changed
            })
        }
        (PROFILE, "Updated") => Some(Event::Edited(path)),
        (OBJECTS, _) => Some(Event::Changed),
        (PROPERTIES, "PropertiesChanged") => {
            let (of, changed, _) = body.deserialize::<(String, Props, Vec<String>)>().ok()?;
            match &*of {
                ACCESS_POINT => Some(Event::Drifted),
                // How fast it is, and when it last listened, change all the time.
                WIRELESS
                    if !changed
                        .keys()
                        .any(|name| name.ends_with("AccessPoint") || name == "AccessPoints") =>
                {
                    None
                }
                NAME | DEVICE | WIRELESS | ACTIVE | PROFILE | SETTINGS => Some(Event::Changed),
                _ => None,
            }
        }
        _ => None,
    }
}

impl Ear {
    /// Until the bus is gone, or we are, which is true.
    ///
    /// Events are waited for outside of `block_on`: within it, this thread would hold up its
    /// own connection, and the agent with it.
    fn serve(&mut self, inbox: &mpsc::Receiver<Event>, news: &channel::Sender<News>) -> bool {
        // Nobody hears it before the first `look`.
        let mut stale = true;
        // Since when something drifts.
        let mut drifts: Option<Instant> = None;
        loop {
            let first = match drifts {
                _ if stale => None,
                None => match inbox.recv() {
                    Ok(event) => Some(event),
                    Err(_) => return true,
                },
                Some(since) => match inbox.recv_timeout(DRIFT.saturating_sub(since.elapsed())) {
                    Ok(event) => Some(event),
                    Err(RecvTimeoutError::Timeout) => {
                        stale = true;
                        None
                    }
                    Err(RecvTimeoutError::Disconnected) => return true,
                },
            };
            // One look is enough for all that there is.
            for event in first.into_iter().chain(inbox.try_iter()) {
                match event {
                    Event::Gone => {
                        self.part(inbox, news);
                        return true;
                    }
                    Event::Lost => {
                        let lost = self.trying.take();
                        self.give_up();
                        let lost = lost.map(|one| News::Failed(one.net, Why::Other));
                        let _ = lost.map(|lost| news.send(lost));
                        return false;
                    }
                    Event::Drifted if self.held => {
                        drifts.get_or_insert_with(Instant::now);
                    }
                    Event::Drifted => {}
                    event => stale |= zbus::block_on(self.hear(event, news)),
                }
            }
            if stale || drifts.is_some_and(|since| since.elapsed() >= DRIFT) {
                (stale, drifts) = (false, None);
                zbus::block_on(self.look());
                self.say(news);
            }
            zbus::block_on(self.mind_agent());
        }
    }

    /// The session ends, and whatever has not worked with it.
    fn part(&mut self, inbox: &mpsc::Receiver<Event>, news: &channel::Sender<News>) {
        let new = self.trying.as_ref().filter(|one| one.uuid.is_some());
        let begins = new.filter(|one| one.active.is_none()).map(|one| one.number);
        self.give_up();
        let until = Instant::now() + PARTING;
        while let Some(number) = begins
            && let Ok(event) = inbox.recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            if let Event::Began(began, result) = event {
                self.began(began, result, news);
                if began == number {
                    return;
                }
            }
        }
    }

    async fn proxy(&self, path: &str, interface: &str) -> zbus::Result<Proxy<'static>> {
        proxy(&self.connection, path, interface).await
    }

    /// NetworkManager is this one from now on, or none.
    fn found(&mut self, owner: Option<String>) {
        self.registered = false;
        self.profiles.clear();
        lock(&self.desk).owner = owner.clone();
        self.owner = owner;
    }

    /// Whether there is reason to look again.
    async fn hear(&mut self, event: Event, news: &channel::Sender<News>) -> bool {
        match event {
            Event::Look => self.said = Said::default(),
            Event::Scan => {
                self.scan().await;
                // It forgets by itself what it does not hear any more, so what it has is
                // what there is, also if nothing has changed.
                self.said.heard = None;
            }
            Event::Hold(held) => {
                self.held = held;
                // How strong they are may have changed meanwhile.
                return held;
            }
            Event::Ask(wish) => self.ask(wish, news).await,
            Event::Owner(owner) => {
                self.found(owner);
                // Its connections went with it.
                self.over
                    .extend(self.trying.iter().filter_map(|one| one.active.clone()));
            }
            Event::Edited(path) => {
                self.edited.insert(path);
            }
            Event::DeviceFailed(reason) => {
                tracing::info!("the Wi-Fi device gave up, for reason {reason}");
                self.reason = Some(reason);
            }
            Event::Over(path) => {
                self.over.insert(path);
            }
            Event::Lacking(number) => {
                let trying = self.trying.as_mut().filter(|one| one.number == number);
                if let Some(trying) = trying {
                    trying.wrong = true;
                }
            }
            Event::Denied(who) => return self.denied(who),
            Event::Began(number, result) => self.began(number, result, news),
            Event::Refused(deed, why) => {
                let _ = news.send(News::Refused(deed, why));
            }
            Event::Unsaved(net) => {
                if self.saved(&net) {
                    // What is saved is the old one.
                    self.outdated.insert(net.clone());
                }
                let _ = news.send(News::Unsaved(net));
            }
            Event::Changed | Event::Drifted | Event::Lost | Event::Gone => {}
        }
        true
    }

    /// Be the agent for as long as somebody could be asked.
    async fn mind_agent(&mut self) {
        let wanted = self.owner.is_some() && (self.held || self.trying.is_some());
        if wanted == self.registered {
            return;
        }
        // Also if that fails: it would again.
        self.registered = wanted;
        let asked = async {
            let agents = self.proxy(AGENTS_PATH, AGENTS).await?;
            if wanted {
                agents
                    .call::<_, _, ()>("Register", &("defenestrate",))
                    .await
            } else {
                agents.call::<_, _, ()>("Unregister", &()).await
            }
        };
        match asked.await {
            Ok(()) => {}
            Err(error) => tracing::warn!("NetworkManager cannot ask us for passwords: {error}"),
        }
    }

    async fn scan(&self) {
        let Some(device) = self
            .seen
            .device
            .as_ref()
            .filter(|_| self.seen.radio == Radio::On)
        else {
            return;
        };
        let asked = async {
            let wireless = self.proxy(device, WIRELESS).await?;
            let options = HashMap::<&str, Variant<'_>>::new();
            wireless.call::<_, _, ()>("RequestScan", &(options,)).await
        };
        if let Err(error) = asked.await {
            // It did so a moment ago, or is busy connecting.
            tracing::debug!("NetworkManager does not listen again: {error}");
        }
    }

    /// An access point refused a password. Whether that may be news to us.
    fn denied(&mut self, heard: refusals::Refusal) -> bool {
        let Some(trying) = &mut self.trying else {
            return false;
        };
        if self.seen.index.is_some_and(|index| index != heard.index) {
            // Another device's.
            return false;
        }
        let who = heard.by.map(|byte| format!("{byte:02X}")).join(":");
        // It may be about what it did before. We know once we hear which connection is ours.
        let active = self.seen.active.as_ref().map(|(active, _)| active.clone());
        trying.refused.push((who, active));
        true
    }

    /// Whether any access point refused the password of what you asked for, and whether that
    /// settles it.
    fn refused(&self, trying: &Try) -> (bool, bool) {
        let points = self.seen.points.iter().filter(|one| one.net == trying.net);
        let all: HashSet<&str> = points.map(|one| &*one.address).collect();
        let ours = trying
            .refused
            .iter()
            .filter(|(who, active)| *active == trying.active && all.contains(&**who));
        let count = ours.clone().count();
        let by: HashSet<&str> = ours.map(|(who, _)| &**who).collect();
        if by.is_empty() || trying.net.kind != Kind::Password {
            return (false, false);
        }
        // Another of that name may take it, and has its turn before the first has another.
        (true, count > by.len() || by == all)
    }

    /// Whatever you asked for before does not count any more.
    fn give_up(&mut self) {
        if let Some(old) = self.trying.take() {
            let forget = old.profile.map(Job::Forget);
            let _ = forget.map(|job| self.jobs.send(job));
        }
        lock(&self.desk).clear();
        (self.reason, self.over) = (None, HashSet::new());
    }

    async fn ask(&mut self, wish: Wish, news: &channel::Sender<News>) {
        if let Wish::Radio(on) = wish {
            // That may be refused. Only if it is not, what is under way ends by itself.
            let _ = self.jobs.send(Job::Radio(on));
            return;
        }
        self.give_up();
        let device = self.seen.device.clone();
        let (job, trying) = match (wish, device) {
            (Wish::Radio(_), _) => return,
            (Wish::Leave, Some(device)) => (Job::Leave(device), None),
            (Wish::Leave, None) => return,
            (Wish::Join(net, _), None) => {
                let _ = news.send(News::Failed(net, Why::OutOfReach));
                return;
            }
            (Wish::Join(net, secret), Some(device)) => {
                self.tries += 1;
                match self.plan(net.clone(), secret, device) {
                    Ok((job, uuid, renews)) => {
                        let trying = Try {
                            number: self.tries,
                            net,
                            uuid,
                            profile: None,
                            active: None,
                            renews,
                            wrong: false,
                            refused: Vec::new(),
                            let_in: None,
                        };
                        (job, Some(trying))
                    }
                    Err(why) => {
                        let _ = news.send(News::Failed(net, why));
                        return;
                    }
                }
            }
        };
        self.trying = trying;
        // Before it could ask.
        self.mind_agent().await;
        let _ = self.jobs.send(job);
    }

    /// How to get on that network, what its profile is called if that is new, and what to save
    /// if that works although the network is saved already.
    fn plan(
        &mut self,
        net: Net,
        secret: Option<Secret>,
        device: String,
    ) -> Result<(Job, Option<String>, Option<Renewal>), Why> {
        let number = self.tries;
        let points = self.seen.points.iter().filter(|point| point.net == net);
        let point = points.max_by_key(|point| point.strength);
        let short = secret.as_ref().and_then(Secret::bytes);
        if short.is_some_and(|typed| typed.len() < SHORTEST)
            && point.is_some_and(|point| point.security == Some("wpa-psk"))
        {
            return Err(Why::TooShort(SHORTEST));
        }
        let profiles = self.profiles.iter().filter_map(|(path, profile)| {
            let profile = profile.as_ref()?;
            (profile.net == net && !self.unproven.contains(&profile.uuid))
                .then_some((path, profile))
        });
        // The one it was on last, if there are two.
        let known = profiles.max_by_key(|(path, profile)| (profile.used, *path));
        let known = known.map(|(path, profile)| (path.clone(), profile.uuid.clone()));
        let old = match (known, &secret) {
            // NetworkManager would try the one it has again, and never ask for another. So this
            // is tried beside it, and what is saved stays as it is until that works.
            (Some((profile, uuid)), Some(typed)) if self.outdated.contains(&net) => {
                let security = point.and_then(|point| point.security);
                let saved = Saved { profile, uuid };
                copy(typed).zip(security).map(|(secret, security)| Renewal {
                    saved,
                    security,
                    secret,
                })
            }
            (Some((profile, _)), _) => {
                // It asks the agent, once it knows that the one it has is wrong.
                lock(&self.desk).serve(number, net.ssid, secret);
                let job = Job::Join {
                    number,
                    device,
                    profile,
                };
                return Ok((job, None, None));
            }
            (None, _) => None,
        };
        let Some(point) = point else {
            return Err(Why::OutOfReach);
        };
        if net.kind == Kind::Account || (net.kind == Kind::Password && secret.is_none()) {
            return Err(match net.kind {
                Kind::Password => Why::WrongPassword,
                _ => Why::Other,
            });
        }
        let uuid = fs::read_to_string("/proc/sys/kernel/random/uuid").map_err(|error| {
            tracing::warn!("no name for a new network: {error}");
            Why::Other
        })?;
        let uuid = uuid.trim().to_owned();
        self.unproven.insert(uuid.clone());
        lock(&self.desk).serve(number, net.ssid.clone(), None);
        let new = New {
            ap: point.path.clone(),
            ssid: net.ssid,
            uuid: uuid.clone(),
            security: point.security,
            secret,
            like: old.as_ref().map(|old| old.saved.clone()),
        };
        Ok((Job::JoinNew(number, device, Box::new(new)), Some(uuid), old))
    }

    fn began(&mut self, number: u64, result: Result<Begun, Why>, news: &channel::Sender<News>) {
        let current = self.trying.as_mut().filter(|one| one.number == number);
        match (current, result) {
            (Some(trying), Ok(begun)) => {
                trying.active = Some(begun.active);
                trying.profile = begun.profile;
            }
            (Some(_), Err(why)) => {
                let net = self.trying.take().map(|one| one.net);
                self.give_up();
                let _ = net.map(|net| news.send(News::Failed(net, why)));
            }
            // You thought of something else before it was there.
            (None, Ok(begun)) => {
                let forget = begun.profile.map(Job::Forget);
                let _ = forget.map(|job| self.jobs.send(job));
            }
            (None, Err(_)) => {}
        }
    }

    /// See how everything is.
    async fn look(&mut self) {
        self.seen = if self.owner.is_none() {
            Seen::nothing(Radio::Silent)
        } else {
            match self.read().await {
                Ok(seen) => seen,
                Err(error) => {
                    tracing::warn!("NetworkManager does not say how things are: {error}");
                    Seen::nothing(Radio::Silent)
                }
            }
        };
    }

    async fn read(&mut self) -> zbus::Result<Seen> {
        let root = self.proxy(ROOT, OBJECTS).await?;
        let all: ManagedObjects = root.call("GetManagedObjects", &()).await?;
        let there = |path: &str| {
            let of = all.iter().find(|(one, _)| one.as_str() == path);
            of.is_some_and(|(_, has)| has.keys().any(|name| name.as_str() == PROFILE))
        };
        let edited = std::mem::take(&mut self.edited);
        self.profiles
            .retain(|path, _| there(path) && !edited.contains(path));
        for (path, has) in &all {
            let path = path.as_str();
            if self.profiles.contains_key(path) || !has.keys().any(|name| name.as_str() == PROFILE)
            {
                continue;
            }
            let profile = self.proxy(path, PROFILE).await?;
            let settings = profile.call::<_, _, HashMap<String, Props>>("GetSettings", &());
            // Some are only for other users, and one may have gone just now.
            let settings = match settings.await {
                Ok(settings) => Some(settings),
                // It did not answer at all.
                Err(error) if name(&error).is_empty() => return Err(error),
                Err(_) => None,
            };
            let profile = settings.as_ref().and_then(Profile::read);
            self.profiles.insert(path.to_owned(), profile);
        }
        Ok(Seen::read(&all, &self.profiles))
    }

    /// Say what is new, and what came of what you asked for.
    fn say(&mut self, news: &channel::Sender<News>) {
        let came = self.settle();
        let radio = self.seen.radio;
        if self.said.radio != Some(radio) {
            self.said.radio = Some(radio);
            let _ = news.send(News::Radio(radio));
        }
        if self.said.link.as_ref() != Some(&self.seen.link) {
            self.said.link = Some(self.seen.link.clone());
            let _ = news.send(News::Link(self.seen.link.clone()));
        }
        let heard = self.heard();
        if self.said.heard.as_ref() != Some(&heard) {
            self.said.heard = Some(heard.clone());
            let _ = news.send(News::Heard(heard.0, heard.1));
        }
        if let Some((net, why)) = came {
            let _ = news.send(News::Failed(net, why));
        }
    }

    /// Whether it has a profile that does not count as new any more.
    fn saved(&self, net: &Net) -> bool {
        let mut profiles = self.profiles.values().flatten();
        profiles.any(|one| one.net == *net && !self.unproven.contains(&one.uuid))
    }

    fn heard(&self) -> (Vec<Heard>, Vec<Net>) {
        let profiles = self.profiles.values().flatten();
        let proven = profiles.filter(|one| !self.unproven.contains(&one.uuid));
        let mut saved: Vec<Net> = proven.map(|one| one.net.clone()).collect();
        saved.sort();
        saved.dedup();
        let heard = self.seen.points.iter().map(|point| Heard {
            net: point.net.clone(),
            strength: point.strength,
            known: saved.contains(&point.net),
        });
        (heard.collect(), saved)
    }

    /// Whether the try is over. What went wrong, if it did not work.
    fn settle(&mut self) -> Option<(Net, Why)> {
        let trying = self.trying.as_mut()?;
        let now = self.seen.active.as_ref().map(|(active, _)| active);
        for (_, active) in &mut trying.refused {
            // It did nothing before, so that was about this.
            *active = active.take().or(now.cloned());
        }
        if matches!(self.seen.link, Link::Joining(_, Stage::Waiting)) {
            trying.let_in = now.cloned();
        }
        let active = trying.active.clone()?;
        if self.seen.active == Some((active.clone(), ACTIVE_ON)) {
            let done = self.trying.take()?;
            self.outdated.remove(&done.net);
            // What is saved stands for one that is only passing.
            if let Some(renews) = done.renews {
                let _ = self.jobs.send(Job::Renew(Box::new(renews), done.net));
            } else if let Some(uuid) = done.uuid {
                self.unproven.remove(&uuid);
                let keep = done.profile.map(|profile| Job::Keep(profile, done.net));
                let _ = keep.map(|job| self.jobs.send(job));
            }
            lock(&self.desk).clear();
            return None;
        }
        let (refused, denied) = self.refused(self.trying.as_ref()?);
        let trying = self.trying.as_mut()?;
        let let_in = trying.let_in.as_ref() == Some(&active);
        if !denied && !self.over.contains(&active) {
            return None;
        }
        let (net, known) = (trying.net.clone(), trying.uuid.is_none());
        let there = self.seen.points.iter().any(|one| one.net == net);
        let why = match why_not(net.kind, trying.wrong, self.reason) {
            // Another access point let it in, so that was the password.
            Why::NoAddress if let_in || !refused => Why::NoAddress,
            _ if refused => Why::WrongPassword,
            // NetworkManager says so, but there it is.
            Why::OutOfReach if net.kind == Kind::Password && there => Why::Unmoved,
            why => why,
        };
        if why == Why::NoAddress
            && let_in
            && let Some(renews) = trying.renews.take()
        {
            self.outdated.remove(&net);
            let _ = self.jobs.send(Job::Renew(Box::new(renews), net.clone()));
        }
        // WEP says nothing of what is wrong, and has more than one key. It is asked for as ever.
        let mut points = self.seen.points.iter().filter(|one| one.net == net);
        let wep = points.any(|one| one.security == Some("none"));
        if known && !wep && (refused || why == Why::Unmoved) {
            self.outdated.insert(net.clone());
        }
        if known && denied {
            // A new one goes with its profile.
            let _ = self.jobs.send(Job::Stop(active));
        }
        tracing::info!("no connection: {why:?}, for reason {:?}", self.reason);
        self.give_up();
        Some((net, why))
    }
}

/// What a `NMDeviceStateReason` means to you.
fn why_not(kind: Kind, wrong: bool, reason: Option<u32>) -> Why {
    const NO_SECRETS: u32 = 7;
    match reason {
        _ if wrong && kind == Kind::Password => Why::WrongPassword,
        Some(NO_SECRETS) if kind == Kind::Password => Why::WrongPassword,
        // The address did not come, or ran out, or DHCP failed.
        Some(5 | 6 | 15..=17 | 20..=22) => Why::NoAddress,
        Some(53) => Why::OutOfReach,
        _ => Why::Other,
    }
}

async fn proxy(
    connection: &Connection,
    path: &str,
    interface: &str,
) -> zbus::Result<Proxy<'static>> {
    zbus::proxy::Builder::new(connection)
        .destination(NAME)
        .path(path.to_owned())
        .interface(interface.to_owned())
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

/// What the agent may say, and to whom.
#[derive(Default)]
struct Desk {
    owner: Option<String>,
    /// The try that this is for.
    number: u64,
    ssid: Option<Vec<u8>>,
    secret: Option<Secret>,
    given: bool,
}

impl Desk {
    fn serve(&mut self, number: u64, ssid: Vec<u8>, secret: Option<Secret>) {
        self.number = number;
        (self.ssid, self.secret, self.given) = (Some(ssid), secret, false);
    }

    fn clear(&mut self) {
        (self.ssid, self.secret, self.given) = (None, None, false);
    }
}

struct Agent {
    desk: Arc<Mutex<Desk>>,
    events: mpsc::Sender<Event>,
}

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.freedesktop.NetworkManager.SecretAgent")]
enum Refusal {
    #[zbus(error)]
    ZBus(zbus::Error),
    NoSecrets(String),
    NotAuthorized(String),
    Failed(String),
}

/// The answer with a password: a dictionary of settings with the one there is. It is
/// written into the message from where it is kept, so that there is no other copy.
struct Given {
    key: &'static str,
    secret: Secret,
}

impl zbus::Type for Given {
    const SIGNATURE: &'static zbus::Signature =
        <HashMap<&str, HashMap<&str, Variant<'_>>> as zbus::Type>::SIGNATURE;
}

impl Serialize for Given {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let words = Variant::from(words(&self.secret).unwrap_or_default());
        let inner = HashMap::from([(self.key, words)]);
        HashMap::from([(SECURITY, inner)]).serialize(serializer)
    }
}

#[interface(name = "org.freedesktop.NetworkManager.SecretAgent")]
impl Agent {
    fn get_secrets(
        &self,
        #[zbus(header)] header: Header<'_>,
        connection: HashMap<String, Props>,
        _connection_path: OwnedObjectPath,
        setting_name: String,
        _hints: Vec<String>,
        flags: u32,
    ) -> Result<Given, Refusal> {
        let mut desk = lock(&self.desk);
        let sender = header.sender().map(ToString::to_string);
        if sender.is_none() || sender != desk.owner {
            tracing::warn!("somebody else than NetworkManager wants a password");
            return Err(Refusal::NotAuthorized("You are not NetworkManager".into()));
        }
        let none = || Err(Refusal::NoSecrets("Nobody has typed one".into()));
        let ssid = connection
            .get(WIFI_SETTINGS)
            .map(|wifi| bytes(wifi, "ssid"));
        if setting_name != SECURITY || ssid.is_none() || ssid != desk.ssid {
            return none();
        }
        let wrong = desk.given && flags & REQUEST_NEW != 0;
        let security = connection.get(SECURITY);
        let wep = security.and_then(|has| text(has, "key-mgmt")).as_deref() == Some("none");
        let given = desk.secret.as_ref().filter(|_| !wrong).and_then(copy);
        let Some(given) = given else {
            let _ = self.events.send(Event::Lacking(desk.number));
            return none();
        };
        desk.given = true;
        let key = if wep { "wep-key0" } else { "psk" };
        Ok(Given { key, secret: given })
    }

    fn cancel_get_secrets(&self, _connection_path: OwnedObjectPath, _setting_name: String) {}

    fn save_secrets(
        &self,
        _connection: HashMap<String, Props>,
        _connection_path: OwnedObjectPath,
    ) -> Result<(), Refusal> {
        Err(Refusal::Failed("Nothing is kept here".into()))
    }

    fn delete_secrets(
        &self,
        _connection: HashMap<String, Props>,
        _connection_path: OwnedObjectPath,
    ) -> Result<(), Refusal> {
        Ok(())
    }
}

/// Another just like it, if it is one that could be sent.
fn copy(secret: &Secret) -> Option<Secret> {
    let bytes = words(secret)?.as_bytes();
    let copied = Secret::filled(bytes.len(), |room| {
        room.copy_from_slice(bytes);
        Some(bytes.len())
    });
    copied.ok().flatten()
}

fn words(secret: &Secret) -> Option<&str> {
    std::str::from_utf8(secret.bytes()?).ok()
}

/// Do one after another, so that the last of them counts.
fn work(
    bus: impl Fn() -> Builder<'static>,
    inbox: mpsc::Receiver<Job>,
    events: mpsc::Sender<Event>,
    user: Option<String>,
) {
    let mut connection = None;
    while let Ok(job) = inbox.recv() {
        if connection.is_none() {
            connection = zbus::block_on(async { bus().build().await })
                .inspect_err(|error| tracing::warn!("no system bus: {error}"))
                .ok();
        }
        let did = match &connection {
            Some(connection) => zbus::block_on(perform(connection, &job, user.as_deref())),
            None => Err(zbus::Error::Failure("no system bus".into())),
        };
        let typed = matches!(&job, Job::JoinNew(_, _, new) if new.secret.is_some());
        let did = did.map_err(|error| {
            tracing::warn!("NetworkManager would not: {error}");
            if name(&error).is_empty() {
                // It did not even answer. The next one gets a new connection.
                connection = None;
            }
            refused(&error, typed)
        });
        let event = match (job, did) {
            (Job::Join { number, .. } | Job::JoinNew(number, ..), did) => {
                Event::Began(number, did.and_then(|begun| begun.ok_or(Why::Other)))
            }
            (Job::Leave(_), Err(why)) => Event::Refused(Deed::Leave, why),
            (Job::Radio(_), Err(why)) => Event::Refused(Deed::Radio, why),
            (Job::Keep(_, net) | Job::Renew(_, net), Err(_)) => Event::Unsaved(net),
            _ => continue,
        };
        if events.send(event).is_err() {
            return;
        }
    }
}

async fn perform(
    connection: &Connection,
    job: &Job,
    user: Option<&str>,
) -> zbus::Result<Option<Begun>> {
    let manager = proxy(connection, PATH, NAME).await?;
    let nowhere = zbus::ObjectPath::try_from("/")?;
    match job {
        Job::Join {
            device, profile, ..
        } => {
            tracing::info!("asking NetworkManager for a network that it knows");
            let (profile, device) = (path(profile)?, path(device)?);
            let body = (profile, device, nowhere);
            let active: OwnedObjectPath = manager.call("ActivateConnection", &body).await?;
            Ok(Some(Begun {
                active: active.to_string(),
                profile: None,
            }))
        }
        Job::JoinNew(_, device, new) => {
            tracing::info!("asking NetworkManager for a new network");
            // Everybody's if you may, or else yours.
            let permissions: HashMap<String, String> = manager.call("GetPermissions", &()).await?;
            let for_all = permissions.get(FOR_ALL).is_some_and(|may| may == "yes");
            let only_for = user.filter(|_| !for_all);
            let old = match &new.like {
                Some(saved) => settings_of(connection, saved).await?,
                None => HashMap::new(),
            };
            let how = Variant::from(management(&old, new.security.unwrap_or_default()));
            let mut settings = borrow(&old);
            let ours = new.settings(only_for);
            for (name, has) in &ours {
                let all = settings.entry(name).or_default();
                all.extend(has.iter().map(|(name, value)| (*name, value)));
            }
            if new.like.is_some() {
                // What is typed is here, wherever the old one is.
                let security = settings.entry(SECURITY).or_default();
                security.remove("psk-flags");
                security.insert("key-mgmt", &how);
                settings
                    .entry("connection")
                    .or_default()
                    .remove("timestamp");
            }
            // Only in memory until it works, or only until we leave it.
            let persist = if new.like.is_some() {
                "volatile"
            } else {
                "memory"
            };
            let options = HashMap::from([("persist", Variant::from(persist))]);
            // The saved one may want a certain access point, so that is NetworkManager's to find.
            let point = if new.like.is_some() { "/" } else { &new.ap };
            let body = (settings, path(device)?, path(point)?, options);
            let (profile, active, _): (OwnedObjectPath, OwnedObjectPath, Props) =
                manager.call("AddAndActivateConnection2", &body).await?;
            Ok(Some(Begun {
                active: active.to_string(),
                profile: Some(profile.to_string()),
            }))
        }
        Job::Leave(device) => {
            tracing::info!("asking NetworkManager to disconnect");
            let device = proxy(connection, device, DEVICE).await?;
            match device.call::<_, _, ()>("Disconnect", &()).await {
                // It is as you wanted it.
                Err(error) if name(&error).ends_with(".NotActive") => Ok(None),
                other => other.map(|()| None),
            }
        }
        Job::Radio(on) => {
            tracing::info!("asking NetworkManager to turn Wi-Fi on or off: {on}");
            let properties = proxy(connection, PATH, PROPERTIES).await?;
            let body = (NAME, "WirelessEnabled", Variant::from(*on));
            properties.call::<_, _, ()>("Set", &body).await?;
            Ok(None)
        }
        Job::Keep(profile, _) => {
            let profile = proxy(connection, profile, PROFILE).await?;
            // Without settings it keeps those that it has.
            let (settings, none) = (
                HashMap::<&str, HashMap<&str, Variant<'_>>>::new(),
                HashMap::<&str, Variant<'_>>::new(),
            );
            let _: Props = profile.call("Update2", &(settings, TO_DISK, none)).await?;
            Ok(None)
        }
        Job::Forget(profile) => {
            let profile = proxy(connection, profile, PROFILE).await?;
            profile.call::<_, _, ()>("Delete", &()).await?;
            Ok(None)
        }
        Job::Renew(renews, _) => renew(connection, renews).await.map(|()| None),
        Job::Stop(active) => {
            let body = (path(active)?,);
            manager
                .call::<_, _, ()>("DeactivateConnection", &body)
                .await?;
            Ok(None)
        }
    }
}

/// How to get on a network that was saved with these. One that insists on WPA3 goes on doing so:
/// somebody else's access point of that name may offer less, to get at the password.
fn management<'a>(old: &HashMap<String, Props>, offered: &'a str) -> &'a str {
    let saved = old.get(SECURITY).and_then(|has| text(has, "key-mgmt"));
    if saved.as_deref() == Some("sae") {
        "sae"
    } else {
        offered
    }
}

/// Everything about a saved network but its passwords.
async fn settings_of(
    connection: &Connection,
    saved: &Saved,
) -> zbus::Result<HashMap<String, Props>> {
    let profile = proxy(connection, &saved.profile, PROFILE).await?;
    let settings: HashMap<String, Props> = profile.call("GetSettings", &()).await?;
    let about = settings.get("connection");
    if about.and_then(|about| text(about, "uuid")).as_ref() != Some(&saved.uuid) {
        // NetworkManager is another by now, and counts anew.
        return Err(zbus::Error::Failure("that is another network now".into()));
    }
    Ok(settings)
}

fn borrow(settings: &HashMap<String, Props>) -> HashMap<&str, HashMap<&str, &Variant<'_>>> {
    let mut all = HashMap::new();
    for (name, has) in settings {
        let has = has.iter().map(|(name, value)| (&**name, &**value));
        all.insert(&**name, has.collect());
    }
    all
}

/// Save the password that got us in, and how. All else stays as it is.
async fn renew(connection: &Connection, renews: &Renewal) -> zbus::Result<()> {
    let settings = settings_of(connection, &renews.saved).await?;
    if settings
        .get(SECURITY)
        .is_some_and(|has| number(has, "psk-flags") != 0)
    {
        let why = "its password is kept elsewhere, as somebody wanted it";
        return Err(zbus::Error::Failure(why.into()));
    }
    let password = Variant::from(words(&renews.secret).unwrap_or_default());
    let security = Variant::from(management(&settings, renews.security));
    let mut all = borrow(&settings);
    all.entry(SECURITY)
        .or_default()
        .extend([("psk", &password), ("key-mgmt", &security)]);
    let none = HashMap::<&str, Variant<'_>>::new();
    let profile = proxy(connection, &renews.saved.profile, PROFILE).await?;
    // With that it may connect by itself again, too.
    let _: Props = profile.call("Update2", &(all, TO_DISK, none)).await?;
    Ok(())
}

fn path(path: &str) -> zbus::Result<zbus::ObjectPath<'_>> {
    zbus::ObjectPath::try_from(path)
}

impl New {
    /// Its profile. NetworkManager fills in the rest.
    fn settings(&self, only_for: Option<&str>) -> HashMap<&str, HashMap<&str, Variant<'_>>> {
        let mut about = HashMap::from([
            ("type", Variant::from(WIFI_SETTINGS)),
            ("uuid", Variant::from(&*self.uuid)),
        ]);
        if let Some(user) = only_for {
            about.insert("permissions", Variant::from(vec![format!("user:{user}:")]));
        }
        let mut wifi = HashMap::from([("ssid", Variant::from(&*self.ssid))]);
        let mut all = HashMap::new();
        if let Some(management) = self.security {
            wifi.insert("security", Variant::from(SECURITY));
            let mut security = HashMap::from([("key-mgmt", Variant::from(management))]);
            if let Some(words) = self.secret.as_ref().and_then(words) {
                let key = if management == "none" {
                    "wep-key0"
                } else {
                    "psk"
                };
                security.insert(key, Variant::from(words));
            }
            all.insert(SECURITY, security);
        }
        all.insert("connection", about);
        all.insert(WIFI_SETTINGS, wifi);
        all
    }
}

fn name(error: &zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(name, ..) => name.to_string(),
        // Those that everybody knows come as these.
        zbus::Error::FDO(error) => zbus::DBusError::name(&**error).to_string(),
        _ => String::new(),
    }
}

/// Why it did not even begin. It looks at a password that somebody has `typed` first.
fn refused(error: &zbus::Error, typed: bool) -> Why {
    let name = name(error);
    match name.rsplit('.').next().unwrap_or_default() {
        "PermissionDenied" | "AccessDenied" | "InteractiveAuthorizationRequired" => Why::NotAllowed,
        "InvalidProperty" if typed => Why::WrongPassword,
        _ => Why::Other,
    }
}

#[cfg(test)]
mod tests;
