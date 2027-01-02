//! A NetworkManager of our own, on a bus of its own. It does what the published interface
//! says, one step at a time as the tests have it.

use super::*;
use crate::bus::fake::Fake as Bus;
use smithay::reexports::calloop::EventLoop;
use std::{collections::BTreeMap, time::Instant};

/// How long something may take, if nothing is broken.
const LONG: Duration = Duration::from_secs(30);
const RADIO: &str = "/org/freedesktop/NetworkManager/Devices/3";
const WORD: &str = "balloons!";

type Settings = HashMap<String, Props>;

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.freedesktop.NetworkManager")]
enum No {
    #[zbus(error)]
    ZBus(zbus::Error),
    PermissionDenied(String),
    #[zbus(name = "Device.NotActive")]
    NotActive(String),
}

/// What it has.
#[derive(Default)]
struct Model {
    off: bool,
    blocked: bool,
    missing: bool,
    denies: bool,
    /// Its disk is full.
    full: bool,
    /// Whether you may change what is for everybody.
    for_all: bool,
    /// Name, strength, `Flags`, `RsnFlags` and `Mode`.
    points: Vec<(&'static str, u8, u32, u32, u32)>,
    profiles: BTreeMap<u32, Settings>,
    state: u32,
    connectivity: u32,
    /// Its number, its profile and its state.
    active: Option<(u32, u32, u32)>,
    begun: u32,
    agent: Option<String>,
    told: Vec<String>,
}

type Shared = Arc<Mutex<Model>>;

fn owned<'a>(value: impl Into<Variant<'a>>) -> OwnedVariant {
    OwnedVariant::try_from(value.into()).unwrap()
}

fn object_path(path: String) -> OwnedObjectPath {
    OwnedObjectPath::try_from(path).unwrap()
}

fn profile_path(number: u32) -> String {
    format!("{PATH}/Settings/{number}")
}

fn active_path(number: u32) -> String {
    format!("{PATH}/ActiveConnection/{number}")
}

fn saved(name: &str, management: Option<&str>) -> Settings {
    let mut all = Settings::new();
    let about = [
        ("type", owned(WIFI_SETTINGS)),
        ("uuid", owned(format!("uuid of {name}"))),
        ("timestamp", owned(7u64)),
    ];
    let named = |(name, value): (&str, OwnedVariant)| (name.to_owned(), value);
    all.insert("connection".into(), about.into_iter().map(named).collect());
    let wifi = [
        ("ssid", owned(name.as_bytes())),
        ("mode", owned("infrastructure")),
    ];
    all.insert(WIFI_SETTINGS.into(), wifi.into_iter().map(named).collect());
    if let Some(management) = management {
        let security = [("key-mgmt", owned(management))];
        all.insert(SECURITY.into(), security.into_iter().map(named).collect());
    }
    all
}

impl Model {
    fn allows(&self) -> Result<(), No> {
        if self.denies {
            return Err(No::PermissionDenied("Not authorized".into()));
        }
        Ok(())
    }

    fn begin(&mut self, profile: u32) -> OwnedObjectPath {
        self.begun += 1;
        (self.active, self.state) = (Some((self.begun, profile, 1)), PREPARE);
        object_path(active_path(self.begun))
    }

    fn objects(&self) -> ManagedObjects {
        let mut all = ManagedObjects::new();
        let mut add = |path: String, interface: &str, props: Vec<(&str, OwnedVariant)>| {
            let props = props
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value));
            all.entry(object_path(path))
                .or_default()
                .insert(interface.to_owned().try_into().unwrap(), props.collect());
        };
        let path = |path: String| owned(zbus::ObjectPath::try_from(path).unwrap());
        add(
            PATH.into(),
            NAME,
            vec![
                ("WirelessEnabled", owned(!self.off)),
                ("WirelessHardwareEnabled", owned(!self.blocked)),
                ("ConnectivityCheckUri", owned("http://check.it/")),
            ],
        );
        // A cable, which is none of our business.
        let cable = vec![("DeviceType", owned(1u32)), ("State", owned(ACTIVATED))];
        add(format!("{PATH}/Devices/1"), DEVICE, cable);
        for number in self.profiles.keys() {
            add(profile_path(*number), PROFILE, vec![]);
        }
        if let Some((number, profile, state)) = self.active {
            let has = vec![
                ("State", owned(state)),
                ("Connection", path(profile_path(profile))),
            ];
            add(active_path(number), ACTIVE, has);
        }
        if self.missing {
            return all;
        }
        let on = self
            .active
            .map_or("/".into(), |(number, ..)| active_path(number));
        let has = vec![
            ("DeviceType", owned(WIFI)),
            ("State", owned(self.state)),
            ("ActiveConnection", path(on)),
            ("Ip4Connectivity", owned(self.connectivity)),
            // Every computer has this one, and it is the first.
            ("Interface", owned("lo")),
        ];
        add(RADIO.into(), DEVICE, has);
        let mut paths = Vec::new();
        for (i, (name, strength, flags, takes, mode)) in self.points.iter().enumerate() {
            let point = format!("{PATH}/AccessPoint/{i}");
            paths.push(zbus::ObjectPath::try_from(point.clone()).unwrap());
            let has = vec![
                ("Ssid", owned(name.as_bytes())),
                ("Strength", owned(*strength)),
                ("Flags", owned(*flags)),
                ("WpaFlags", owned(0u32)),
                ("RsnFlags", owned(*takes)),
                ("Mode", owned(*mode)),
                ("HwAddress", owned(format!("02:00:00:00:0a:{i:02X}"))),
            ];
            add(point, ACCESS_POINT, has);
        }
        add(RADIO.into(), WIRELESS, vec![("AccessPoints", owned(paths))]);
        all
    }
}

struct Root(Shared);

#[interface(name = "org.freedesktop.DBus.ObjectManager")]
impl Root {
    fn get_managed_objects(&self) -> ManagedObjects {
        lock(&self.0).objects()
    }
}

/// The last part of a path.
fn last(path: &OwnedObjectPath) -> String {
    path.as_str().rsplit('/').next().unwrap().to_owned()
}

/// Every setting but the password, in order.
fn told_of(settings: &Settings) -> String {
    let mut all: Vec<String> = settings
        .values()
        .flat_map(|has| has.iter())
        .filter(|(name, _)| *name != "uuid")
        .map(|(name, value)| match &**value {
            Variant::Str(text) => format!("{name}={text}"),
            Variant::I32(number) => format!("{name}={number}"),
            Variant::Array(_) if name == "ssid" => {
                format!(
                    "ssid={}",
                    String::from_utf8(bytes(&settings[WIFI_SETTINGS], "ssid")).unwrap()
                )
            }
            other => {
                let words = Vec::<String>::try_from(other.try_clone().unwrap()).unwrap();
                format!("{name}={}", words.join(","))
            }
        })
        .collect();
    all.sort();
    all.join(" ")
}

struct Manager(Shared);

#[interface(name = "org.freedesktop.NetworkManager")]
impl Manager {
    fn get_permissions(&self) -> HashMap<String, String> {
        let may = if lock(&self.0).for_all { "yes" } else { "auth" };
        HashMap::from([(FOR_ALL.to_owned(), may.to_owned())])
    }

    fn activate_connection(
        &self,
        connection: OwnedObjectPath,
        device: OwnedObjectPath,
        _specific: OwnedObjectPath,
    ) -> Result<OwnedObjectPath, No> {
        let mut model = lock(&self.0);
        let told = format!("activate {} on {}", last(&connection), last(&device));
        model.told.push(told);
        model.allows()?;
        Ok(model.begin(last(&connection).parse().unwrap()))
    }

    fn add_and_activate_connection2(
        &self,
        connection: Settings,
        device: OwnedObjectPath,
        specific: OwnedObjectPath,
        options: Props,
    ) -> Result<(OwnedObjectPath, OwnedObjectPath, Props), No> {
        let mut model = lock(&self.0);
        let keeps = text(&options, "persist").unwrap();
        let (device, point) = (last(&device), last(&specific));
        let told = format!(
            "add {} on {device} at {point} in {keeps}",
            told_of(&connection)
        );
        model.told.push(told);
        model.allows()?;
        let number = model.profiles.keys().max().map_or(1, |last| last + 1);
        model.profiles.insert(number, connection);
        let active = model.begin(number);
        Ok((object_path(profile_path(number)), active, Props::new()))
    }

    fn deactivate_connection(&self, active: OwnedObjectPath) {
        let mut model = lock(&self.0);
        model.told.push(format!("stop {}", last(&active)));
        (model.active, model.state) = (None, 30);
    }

    #[zbus(property)]
    fn wireless_enabled(&self) -> bool {
        !lock(&self.0).off
    }

    #[zbus(property)]
    fn set_wireless_enabled(&self, on: bool) -> zbus::Result<()> {
        let mut model = lock(&self.0);
        model.told.push(format!("radio {on}"));
        if model.denies {
            return Err(fdo::Error::AccessDenied("no".into()).into());
        }
        model.off = !on;
        Ok(())
    }
}

struct Agents(Shared);

#[interface(name = "org.freedesktop.NetworkManager.AgentManager")]
impl Agents {
    fn register(&self, #[zbus(header)] header: Header<'_>, identifier: String) {
        let mut model = lock(&self.0);
        model.told.push(format!("register {identifier}"));
        model.agent = header.sender().map(ToString::to_string);
    }

    fn unregister(&self) {
        let mut model = lock(&self.0);
        model.told.push("unregister".into());
        model.agent = None;
    }
}

struct Device(Shared);

#[interface(name = "org.freedesktop.NetworkManager.Device")]
impl Device {
    fn disconnect(&self) -> Result<(), No> {
        let mut model = lock(&self.0);
        model.told.push("disconnect".into());
        model.allows()?;
        if model.active.take().is_none() {
            return Err(No::NotActive("This device is not active".into()));
        }
        model.state = 30;
        Ok(())
    }
}

struct Wireless(Shared);

#[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl Wireless {
    fn request_scan(&self, _options: Props) {
        lock(&self.0).told.push("scan".into());
    }
}

struct Connected(Shared, u32);

#[interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
impl Connected {
    fn get_settings(&self) -> Result<Settings, No> {
        let model = lock(&self.0);
        let Some(settings) = model.profiles.get(&self.1) else {
            return Err(No::PermissionDenied("not yours".into()));
        };
        let copy = |has: &Props| -> Props {
            // It never tells a password.
            let all = has.iter().filter(|(name, _)| *name != "psk");
            all.map(|(name, value)| (name.clone(), value.try_clone().unwrap()))
                .collect()
        };
        Ok(settings
            .iter()
            .map(|(name, has)| (name.clone(), copy(has)))
            .collect())
    }

    fn update2(&self, settings: Settings, flags: u32, args: Props) -> Result<Props, No> {
        assert!(args.is_empty());
        let mut model = lock(&self.0);
        let mut told = format!("update {} {flags}", self.1);
        if !settings.is_empty() {
            // All of it, as what is left out would be gone.
            let has = |settings: &Settings| -> Vec<String> {
                let all = settings.values().flat_map(HashMap::keys);
                let mut all: Vec<_> = all.filter(|name| *name != "psk").cloned().collect();
                all.sort();
                all
            };
            assert_eq!(has(&settings), has(&model.profiles[&self.1]));
            let has = &settings[SECURITY];
            let [key, how] = ["psk", "key-mgmt"].map(|name| text(has, name).unwrap());
            told += &format!(" {key} by {how}");
            model.profiles.insert(self.1, settings);
        }
        model.told.push(told);
        if model.full {
            return Err(No::PermissionDenied("no room".into()));
        }
        Ok(Props::new())
    }

    fn delete(&self) {
        let mut model = lock(&self.0);
        model.told.push(format!("delete {}", self.1));
        model.profiles.remove(&self.1);
        if model
            .active
            .is_some_and(|(_, profile, _)| profile == self.1)
        {
            (model.active, model.state) = (None, 30);
        }
    }
}

struct Test {
    _bus: Bus,
    address: String,
    theirs: Option<Connection>,
    model: Shared,
    network: Network,
    events: EventLoop<'static, Vec<News>>,
    news: Vec<News>,
}

fn home() -> Model {
    Model {
        points: vec![
            ("Home", 40, PRIVACY, PSK | SAE, INFRASTRUCTURE),
            ("Home", 80, PRIVACY, PSK, INFRASTRUCTURE),
            ("Theirs", 70, PRIVACY, PSK, INFRASTRUCTURE),
            ("Newest", 60, PRIVACY, SAE, INFRASTRUCTURE),
            ("Café", 50, 0, 0, INFRASTRUCTURE),
            ("Work", 30, PRIVACY, ACCOUNTS, INFRASTRUCTURE),
            ("", 30, PRIVACY, PSK, INFRASTRUCTURE),
            ("A printer", 90, 0, 0, 1),
        ],
        profiles: BTreeMap::from([(1, saved("Home", Some("wpa-psk")))]),
        state: 30,
        ..Model::default()
    }
}

fn net(name: &str, kind: Kind) -> Net {
    Net {
        ssid: name.into(),
        kind,
    }
}

/// The access point with this number refuses a password.
fn refuses(point: u8) -> Event {
    Event::Denied(refusals::Refusal {
        by: [2, 0, 0, 0, 10, point],
        index: 1,
    })
}

fn theirs() -> Net {
    net("Theirs", Kind::Password)
}

fn our_home() -> Net {
    net("Home", Kind::Password)
}

fn secret(words: &str) -> Option<Secret> {
    let fill = |room: &mut [u8]| {
        room.copy_from_slice(words.as_bytes());
        Some(words.len())
    };
    Secret::filled(words.len(), fill).unwrap()
}

async fn serve(address: &str, model: &Shared) -> Connection {
    let share = || Arc::clone(model);
    let mut builder = Builder::address(address)
        .serve_at(ROOT, Root(share()))
        .serve_at(PATH, Manager(share()))
        .serve_at(AGENTS_PATH, Agents(share()))
        .serve_at(RADIO, Device(share()))
        .serve_at(RADIO, Wireless(share()));
    for number in 1..9 {
        builder = builder.serve_at(profile_path(number), Connected(share(), number));
    }
    builder.name(NAME).build().await.unwrap()
}

impl Test {
    fn with(model: Option<Model>) -> Test {
        let bus = Bus::start();
        let address = bus.address.clone();
        let there = model.is_some();
        let model = Arc::new(Mutex::new(model.unwrap_or_default()));
        let theirs = there.then(|| zbus::block_on(serve(&address, &model)));
        let (news, inbox) = channel::channel();
        let events = EventLoop::try_new().unwrap();
        let handle: smithay::reexports::calloop::LoopHandle<Vec<News>> = events.handle();
        handle
            .insert_source(inbox, |event, _, all| {
                if let channel::Event::Msg(news) = event {
                    all.push(news);
                }
            })
            .unwrap();
        let at = address.clone();
        let bus_of = move || Builder::address(&*at);
        let network = Network::on(bus_of, news, Some("pam".into())).unwrap();
        Test {
            _bus: bus,
            address,
            theirs,
            model,
            network,
            events,
            news: Vec::new(),
        }
    }

    fn new() -> Test {
        Test::with(Some(home()))
    }

    /// Holding the antenna, with everything heard.
    fn held() -> Test {
        let mut test = Test::new();
        test.network.hold(true);
        test.until_told("register defenestrate");
        test.until("what there is", |news| matches!(news, News::Heard(..)));
        test
    }

    /// Wait for news like that, and take it with what came before.
    fn until(&mut self, what: &str, is: impl Fn(&News) -> bool) -> Vec<News> {
        let end = Instant::now() + LONG;
        loop {
            if let Some(at) = self.news.iter().position(&is) {
                return self.news.drain(..=at).collect();
            }
            assert!(Instant::now() < end, "no {what} in {:?}", self.news);
            let nap = Duration::from_millis(50);
            self.events.dispatch(nap, &mut self.news).unwrap();
        }
    }

    fn until_link(&mut self, link: Link) -> Vec<News> {
        self.until(&format!("{link:?}"), |news| {
            *news == News::Link(link.clone())
        })
    }

    /// What became of it, which has to be the next news of that kind.
    fn fails(&mut self) -> (Net, Why) {
        let news = self.until("failure", |news| matches!(news, News::Failed(..)));
        match news.into_iter().last() {
            Some(News::Failed(net, why)) => (net, why),
            _ => unreachable!(),
        }
    }

    fn told(&self) -> Vec<String> {
        lock(&self.model).told.clone()
    }

    fn until_told(&self, what: &str) {
        let end = Instant::now() + LONG;
        while !self.told().iter().any(|told| told == what) {
            assert!(Instant::now() < end, "no {what:?} in {:?}", self.told());
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn change(&self, change: impl FnOnce(&mut Model)) {
        change(&mut lock(&self.model));
        let none = (DEVICE, Props::new(), Vec::<String>::new());
        self.signal(RADIO, PROPERTIES, "PropertiesChanged", &none);
    }

    fn signal(
        &self,
        path: &str,
        interface: &str,
        name: &str,
        body: &(impl Serialize + zbus::Type),
    ) {
        let connection = self.theirs.as_ref().unwrap();
        let sent = connection.emit_signal(None::<&str>, path, interface, name, body);
        zbus::block_on(sent).unwrap();
    }

    /// The device gets to this state.
    fn gets_to(&self, state: u32, reason: u32) {
        let was = std::mem::replace(&mut lock(&self.model).state, state);
        self.signal(RADIO, DEVICE, "StateChanged", &(state, was, reason));
    }

    fn works(&self) {
        lock(&self.model).active.as_mut().unwrap().2 = ACTIVE_ON;
        self.gets_to(ACTIVATED, 0);
    }

    /// The device gives up, and its connection with it, in the order of the real one.
    fn gives_up(&self, reason: u32) {
        let active = lock(&self.model).active.unwrap().0;
        self.gets_to(DEVICE_FAILED, reason);
        lock(&self.model).active = None;
        self.signal(
            &active_path(active),
            ACTIVE,
            "StateChanged",
            &(ACTIVE_OVER, 3u32),
        );
        self.gets_to(30, 0);
    }

    /// Ask the agent for the password of a network.
    fn asks_by(&self, asker: &Connection, name: &str, flags: u32) -> Result<String, String> {
        let agent = lock(&self.model).agent.clone().expect("nobody to ask");
        let body = (
            saved(name, Some("wpa-psk")),
            object_path(profile_path(1)),
            SECURITY,
            Vec::<String>::new(),
            flags,
        );
        let interface = "org.freedesktop.NetworkManager.SecretAgent";
        let call = asker.call_method(
            Some(&*agent),
            AGENT_PATH,
            Some(interface),
            "GetSecrets",
            &body,
        );
        match zbus::block_on(call) {
            Ok(reply) => {
                let all: Settings = reply.body().deserialize().unwrap();
                assert_eq!(all.len(), 1);
                Ok(text(&all[SECURITY], "psk").unwrap())
            }
            Err(error) => Err(super::name(&error).rsplit('.').next().unwrap().to_owned()),
        }
    }

    fn asks(&self, name: &str, flags: u32) -> Result<String, String> {
        self.asks_by(self.theirs.as_ref().unwrap(), name, flags)
    }
}

#[test]
fn it_says_what_there_is() {
    let mut test = Test::new();
    let news = test.until("what there is", |news| matches!(news, News::Heard(..)));
    assert_eq!(news[..2], [News::Radio(Radio::On), News::Link(Link::None)]);
    let Some(News::Heard(heard, saved)) = news.last() else {
        unreachable!();
    };
    let heard: Vec<_> = heard
        .iter()
        .map(|one| (one.net.name(), one.net.kind, one.strength, one.known))
        .collect();
    let all = [
        ("Home".into(), Kind::Password, 40, true),
        ("Home".into(), Kind::Password, 80, true),
        ("Theirs".into(), Kind::Password, 70, false),
        ("Newest".into(), Kind::Password, 60, false),
        ("Café".into(), Kind::Open, 50, false),
        ("Work".into(), Kind::Account, 30, false),
    ];
    assert_eq!(heard, all);
    assert_eq!(*saved, [our_home()]);
    assert!(test.told().is_empty(), "looking changes nothing");
    // Once more for whoever asks, and otherwise only what is new.
    test.network.look();
    let again = test.until("the same", |news| matches!(news, News::Heard(..)));
    assert_eq!(again, news);
    test.change(|model| model.points.truncate(1));
    let less = test.until("less", |news| matches!(news, News::Heard(..)));
    assert_eq!(less.len(), 1);
}

#[test]
fn it_says_why_there_is_nothing_to_hear() {
    type Change = fn(&mut Model);
    let cases: [(Change, Radio); 4] = [
        (|model| model.off = true, Radio::Off),
        (
            |model| (model.off, model.blocked) = (true, true),
            Radio::Blocked,
        ),
        (|model| model.missing = true, Radio::Missing),
        (|model| model.state = UNMANAGED, Radio::Missing),
    ];
    for (change, radio) in cases {
        let mut test = Test::new();
        test.until("the radio", |news| *news == News::Radio(Radio::On));
        test.change(change);
        test.until("the other", |news| *news == News::Radio(radio));
        test.change(|model| *model = home());
        test.until("the radio again", |news| *news == News::Radio(Radio::On));
    }
}

/// It may start after us, and again.
#[test]
fn it_comes_and_goes() {
    let mut test = Test::with(None);
    test.until("silence", |news| *news == News::Radio(Radio::Silent));
    test.network.hold(true);
    *lock(&test.model) = home();
    for _ in 0..2 {
        let connection = zbus::block_on(serve(&test.address, &test.model));
        test.until("the radio", |news| *news == News::Radio(Radio::On));
        // It knows nothing of the agent that it had.
        test.until_told("register defenestrate");
        zbus::block_on(connection.close()).unwrap();
        test.until("silence", |news| *news == News::Radio(Radio::Silent));
        lock(&test.model).told.clear();
    }
}

#[test]
fn it_gets_on_a_network_that_it_knows() {
    let mut test = Test::held();
    test.network.ask(Wish::Join(our_home(), None));
    test.until_told("activate 1 on 3");
    test.gets_to(50, 0);
    test.until_link(Link::Joining(our_home(), Stage::Knocking));
    test.gets_to(IP_CONFIG, 0);
    test.until_link(Link::Joining(our_home(), Stage::Waiting));
    test.works();
    let on = |page: Option<&str>| Link::On {
        net: our_home(),
        page: page.map(Into::into),
    };
    test.until_link(on(None));
    // That takes it a moment to find out.
    test.change(|model| model.connectivity = PORTAL);
    test.until_link(on(Some("http://check.it/")));
    test.change(|model| model.connectivity = FULL);
    test.until_link(on(None));
    test.network.ask(Wish::Leave);
    test.until_told("disconnect");
    test.change(|_| {});
    test.until_link(Link::None);
    test.network.hold(false);
    test.until_told("unregister");
    let told = [
        "register defenestrate",
        "activate 1 on 3",
        "disconnect",
        "unregister",
    ];
    assert_eq!(test.told(), told);
}

/// Its profile is nobody's business but ours until it works.
#[test]
fn a_new_network_is_kept_once_it_works() {
    for (for_all, net, word, added) in [
        (
            false,
            theirs(),
            Some(WORD),
            "add key-mgmt=wpa-psk permissions=user:pam: psk=balloons! security=802-11-wireless-security \
             ssid=Theirs type=802-11-wireless on 3 at 2 in memory",
        ),
        (
            true,
            self::net("Newest", Kind::Password),
            Some(WORD),
            "add key-mgmt=sae psk=balloons! security=802-11-wireless-security ssid=Newest \
             type=802-11-wireless on 3 at 3 in memory",
        ),
        (
            true,
            self::net("Café", Kind::Open),
            None,
            "add ssid=Café type=802-11-wireless on 3 at 4 in memory",
        ),
    ] {
        let mut test = Test::held();
        lock(&test.model).for_all = for_all;
        test.network
            .ask(Wish::Join(net.clone(), word.and_then(secret)));
        test.until_told(added);
        test.gets_to(50, 0);
        let news = test.until_link(Link::Joining(net.clone(), Stage::Knocking));
        assert!(!news.iter().any(|news| matches!(news, News::Heard(..))));
        test.works();
        let news = test.until("one more", |news| matches!(news, News::Heard(..)));
        let Some(News::Heard(_, saved)) = news.last() else {
            unreachable!();
        };
        assert!(saved.contains(&net));
        test.until_told("update 2 1");
        assert!(!test.told().contains(&"delete 2".to_owned()));
    }
}

#[test]
fn a_wrong_password_leaves_nothing_behind() {
    let mut test = Test::held();
    test.network.ask(Wish::Join(theirs(), secret("wrong one")));
    test.gets_going();
    test.gets_to(60, 8);
    assert_eq!(
        test.asks("Theirs", 1 | REQUEST_NEW),
        Err("NoSecrets".into())
    );
    test.gives_up(7);
    assert_eq!(test.fails(), (theirs(), Why::WrongPassword));
    test.until_told("delete 2");
    // The next one is as new as that was.
    test.network.ask(Wish::Join(theirs(), secret(WORD)));
    test.gets_going();
    test.works();
    test.until("being on it", |news| {
        matches!(news, News::Link(Link::On { .. }))
    });
}

/// WPA3: the access point says so at once, and NetworkManager never does.
#[test]
fn a_refused_password_is_wrong_at_once() {
    let mut test = Test::held();
    let newest = net("Newest", Kind::Password);
    test.network
        .ask(Wish::Join(newest.clone(), secret("wrong one")));
    test.gets_going();
    test.gets_to(50, 0);
    test.until_link(Link::Joining(newest.clone(), Stage::Knocking));
    // Somebody else's.
    test.network.tell(refuses(2));
    test.network.tell(refuses(3));
    assert_eq!(test.fails(), (newest.clone(), Why::WrongPassword));
    test.until_told("delete 2");
    // Its connection goes with it.
    test.change(|model| (model.active, model.state) = (None, 30));
    test.until_link(Link::None);
    // It tried once more before it heard that.
    test.network.tell(refuses(3));
    test.network.ask(Wish::Join(newest, secret(WORD)));
    test.until("the next", |news| {
        matches!(news, News::Link(Link::Joining(..)))
    });
    test.works();
    test.until("being on it", |news| {
        matches!(news, News::Link(Link::On { .. }))
    });
}

/// It may still be at the one before, with a password that is old.
#[test]
fn a_refusal_of_something_else_does_not_count() {
    let mut test = Test::held();
    test.change(|model| _ = model.begin(1));
    test.until_link(Link::Joining(our_home(), Stage::Knocking));
    // While it is at this, all the others come together.
    test.network.scan();
    test.network.ask(Wish::Join(our_home(), secret(WORD)));
    test.network.tell(refuses(0));
    test.network.tell(refuses(1));
    test.until_told("activate 1 on 3");
    test.works();
    let news = test.until("being on it", |news| {
        matches!(news, News::Link(Link::On { .. }))
    });
    assert!(!news.iter().any(|news| matches!(news, News::Failed(..))));
}

/// There are two of that name. The other may take it.
#[test]
fn each_access_point_has_its_turn() {
    for (first, then, both) in [(0, 1, true), (0, 0, true), (1, 1, false)] {
        let mut test = Test::held();
        test.network.ask(Wish::Join(our_home(), None));
        test.gets_going();
        test.gets_to(50, 0);
        test.until_link(Link::Joining(our_home(), Stage::Knocking));
        test.network.tell(refuses(first));
        // It has heard that once it has done this.
        test.network.scan();
        test.until("all of it", |news| matches!(news, News::Heard(..)));
        assert!(!test.told().contains(&"stop 1".to_owned()));
        if both {
            test.network.tell(refuses(then));
            assert_eq!(test.fails(), (our_home(), Why::WrongPassword));
            test.until_told("stop 1");
        } else {
            // The other one says nothing, and NetworkManager not why.
            test.gives_up(53);
            assert_eq!(test.fails(), (our_home(), Why::WrongPassword));
        }
    }
}

/// It has changed since it was saved. What you type is used, and kept only if it works.
#[test]
fn a_saved_password_that_is_refused_can_be_replaced() {
    let mut test = Test::held();
    // Other things that it has are none of our business, and stay.
    let about = ("autoconnect-priority", owned(5i32));
    let mut model = lock(&test.model);
    let has = model.profiles.get_mut(&1).unwrap();
    let has = has.get_mut("connection").unwrap();
    has.insert(about.0.into(), about.1);
    drop(model);
    test.network.ask(Wish::Join(our_home(), None));
    test.is_refused();
    test.until_told("stop 1");
    test.network
        .ask(Wish::Join(our_home(), secret("wrong one")));
    test.is_refused();
    test.until_told("delete 2");
    assert!(!test.told().iter().any(|told| told.starts_with("update")));
    test.network.ask(Wish::Join(our_home(), secret(WORD)));
    test.gets_going();
    test.works();
    test.until_told(&format!("update 1 1 {WORD} by wpa-psk"));
    // It is like the saved one, or you might be without its address or its firewall.
    let added = "add autoconnect-priority=5 key-mgmt=wpa-psk mode=infrastructure \
                 permissions=user:pam: psk=balloons! security=802-11-wireless-security ssid=Home \
                 type=802-11-wireless on 3 at  in volatile";
    assert!(
        test.told().iter().any(|told| told == added),
        "{:?}",
        test.told()
    );
    // From now on that one is used again.
    test.network.ask(Wish::Leave);
    test.until_told("disconnect");
    test.network.ask(Wish::Join(our_home(), None));
    test.until("the saved one", |news| matches!(news, News::Link(..)));
    let count = |test: &Test| {
        let told = test.told();
        told.iter()
            .filter(|told| *told == "activate 1 on 3")
            .count()
    };
    let end = Instant::now() + LONG;
    while count(&test) < 2 {
        assert!(Instant::now() < end, "{:?}", test.told());
        thread::sleep(Duration::from_millis(5));
    }
}

/// It got in with that, so that is the password, whatever one access point thought.
#[test]
fn no_address_is_no_wrong_password() {
    let mut test = Test::held();
    test.network.ask(Wish::Join(our_home(), None));
    test.is_refused();
    test.network.ask(Wish::Join(our_home(), secret(WORD)));
    test.gets_going();
    test.gets_to(50, 0);
    test.until_link(Link::Joining(our_home(), Stage::Knocking));
    test.network.tell(refuses(1));
    test.gets_to(IP_CONFIG, 0);
    test.until_link(Link::Joining(our_home(), Stage::Waiting));
    test.gives_up(17);
    assert_eq!(test.fails(), (our_home(), Why::NoAddress));
    test.until_told(&format!("update 1 1 {WORD} by wpa-psk"));
}

/// That may have been another connection, which gave up just then.
#[test]
fn what_failed_before_proves_no_password() {
    let mut test = Test::held();
    test.network.ask(Wish::Join(our_home(), None));
    test.is_refused();
    test.network
        .ask(Wish::Join(our_home(), secret("wrong one")));
    test.signal(
        RADIO,
        DEVICE,
        "StateChanged",
        &(DEVICE_FAILED, 70u32, 17u32),
    );
    test.is_refused();
    assert!(!test.told().iter().any(|told| told.starts_with("update")));
}

/// Another device may be at the same access point.
#[test]
fn only_our_device_counts() {
    let mut test = Test::held();
    test.network.ask(Wish::Join(theirs(), secret(WORD)));
    test.gets_going();
    test.gets_to(50, 0);
    test.until_link(Link::Joining(theirs(), Stage::Knocking));
    let by = [2, 0, 0, 0, 10, 2];
    test.network
        .tell(Event::Denied(refusals::Refusal { by, index: 2 }));
    test.works();
    let news = test.until("being on it", |news| {
        matches!(news, News::Link(Link::On { .. }))
    });
    assert!(!news.iter().any(|news| matches!(news, News::Failed(..))));
}

/// It is heard before we have looked at what the device does now.
#[test]
fn a_refusal_may_come_before_we_look() {
    let mut test = Test::held();
    test.network.ask(Wish::Join(theirs(), secret("wrong one")));
    test.gets_going();
    test.network.tell(refuses(2));
    assert_eq!(test.fails(), (theirs(), Why::WrongPassword));
}

/// The password may be in somebody's keyring.
#[test]
fn a_new_password_goes_where_the_old_one_was() {
    for (management, flags) in [("wpa-psk", 0u32), ("sae", 0), ("wpa-psk", 1)] {
        let mut test = Test::held();
        let mut model = lock(&test.model);
        let mut old = saved("Home", Some(management));
        let security = old.get_mut(SECURITY).unwrap();
        security.insert("psk-flags".into(), owned(flags));
        model.profiles.insert(1, old);
        drop(model);
        test.signal(&profile_path(1), PROFILE, "Updated", &());
        test.network.ask(Wish::Join(our_home(), None));
        test.is_refused();
        test.network.ask(Wish::Join(our_home(), secret(WORD)));
        test.gets_going();
        test.works();
        if flags == 0 {
            // One that insists on WPA3 never settles for less.
            test.until_told(&format!("update 1 1 {WORD} by {management}"));
            let told = test.told();
            let mut added = told.iter().filter(|told| told.starts_with("add"));
            assert!(added.all(|told| told.contains(&format!("key-mgmt={management} "))));
        } else {
            test.until("that", |news| *news == News::Unsaved(our_home()));
            assert!(!test.told().iter().any(|told| told.starts_with("update")));
        }
    }
}

/// It has more keys than one, and the agent still has what you type.
#[test]
fn wep_is_asked_for_as_ever() {
    let mut test = Test::held();
    test.change(|model| {
        model.points = vec![("Old", 50, PRIVACY, 0, INFRASTRUCTURE)];
        model.profiles = BTreeMap::from([(1, saved("Old", Some("none")))]);
    });
    let old = net("Old", Kind::Password);
    test.signal(&profile_path(1), PROFILE, "Updated", &());
    test.until(
        "that one",
        |news| matches!(news, News::Heard(_, saved) if saved.contains(&net("Old", Kind::Password))),
    );
    test.network.ask(Wish::Join(old.clone(), None));
    test.gets_going();
    test.gives_up(53);
    assert_eq!(test.fails(), (old.clone(), Why::Unmoved));
    test.network.ask(Wish::Join(old, secret("12345")));
    test.gets_going();
    assert!(!test.told().iter().any(|told| told.starts_with("add")));
}

/// It is as it was unless the new one got us in.
#[test]
fn a_saved_password_outlives_a_change_of_mind() {
    let mut test = Test::held();
    test.network.ask(Wish::Join(our_home(), None));
    test.is_refused();
    test.network.ask(Wish::Join(our_home(), secret(WORD)));
    let Test {
        network,
        model,
        _bus,
        theirs: _connection,
        ..
    } = test;
    drop(network);
    let told = lock(&model).told.clone();
    assert_eq!(told.last().unwrap(), "delete 2");
    assert!(!told.iter().any(|told| told.starts_with("update")));
}

impl Test {
    /// Both of ours refuse the password.
    fn is_refused(&mut self) {
        self.gets_going();
        self.gets_to(50, 0);
        self.until_link(Link::Joining(our_home(), Stage::Knocking));
        for point in [0, 1] {
            self.network.tell(refuses(point));
        }
        assert_eq!(self.fails(), (our_home(), Why::WrongPassword));
        // It stops, and says so.
        let end = Instant::now() + LONG;
        while lock(&self.model).active.is_some() {
            assert!(Instant::now() < end, "it goes on");
            thread::sleep(Duration::from_millis(5));
        }
        self.change(|_| {});
        self.until_link(Link::None);
    }
}

impl Test {
    /// Wait until a connection is under way.
    fn gets_going(&self) {
        let end = Instant::now() + LONG;
        while lock(&self.model).active.is_none() {
            assert!(Instant::now() < end, "nobody asked");
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// It had one that is no good any more, and asks us for another.
#[test]
fn the_agent_has_what_you_typed_and_only_for_that_network() {
    let mut test = Test::held();
    assert_eq!(
        test.asks("Home", 1),
        Err("NoSecrets".into()),
        "nobody asked for it"
    );
    test.network.ask(Wish::Join(our_home(), secret(WORD)));
    test.gets_going();
    assert_eq!(test.asks("Theirs", 1), Err("NoSecrets".into()));
    let somebody = zbus::block_on(Builder::address(&*test.address).build()).unwrap();
    let theirs = test.asks_by(&somebody, "Home", 1 | REQUEST_NEW);
    assert_eq!(theirs, Err("NotAuthorized".into()));
    assert_eq!(test.asks("Home", 1 | REQUEST_NEW), Ok(WORD.into()));
    // It tries twice before it says that this one is wrong, too.
    assert_eq!(test.asks("Home", 1), Ok(WORD.into()));
    // You need not hold the antenna for as long as that takes.
    test.network.hold(false);
    test.network.scan();
    test.until_told("scan");
    assert!(lock(&test.model).agent.is_some());
    assert_eq!(test.asks("Home", 1 | REQUEST_NEW), Err("NoSecrets".into()));
    test.gives_up(7);
    assert_eq!(test.fails(), (our_home(), Why::WrongPassword));
    test.until_told("unregister");
    assert!(!test.told().iter().any(|told| told.starts_with("delete")));
}

#[test]
fn it_says_why_it_did_not_work() {
    for (reason, why) in [
        (7, Why::WrongPassword),
        (17, Why::NoAddress),
        (5, Why::NoAddress),
        // It says that it is not there, but we hear it.
        (53, Why::Unmoved),
        (11, Why::Other),
    ] {
        let mut test = Test::held();
        test.network.ask(Wish::Join(our_home(), None));
        test.gets_going();
        test.gives_up(reason);
        assert_eq!(test.fails(), (our_home(), why), "{reason}");
    }
    let mut test = Test::held();
    test.network.ask(Wish::Join(our_home(), None));
    test.gets_going();
    test.change(|model| model.points.clear());
    test.until(
        "nothing",
        |news| matches!(news, News::Heard(heard, _) if heard.is_empty()),
    );
    test.gives_up(53);
    assert_eq!(test.fails(), (our_home(), Why::OutOfReach));
    let gone = net("Gone", Kind::Password);
    test.network.ask(Wish::Join(gone.clone(), secret(WORD)));
    assert_eq!(test.fails(), (gone, Why::OutOfReach));
    assert_eq!(why_not(Kind::Account, true, Some(7)), Why::Other);
}

#[test]
fn it_says_if_you_may_not() {
    let mut test = Test::held();
    lock(&test.model).denies = true;
    for net in [our_home(), theirs()] {
        test.network.ask(Wish::Join(net.clone(), secret(WORD)));
        assert_eq!(test.fails(), (net, Why::NotAllowed));
    }
    for (wish, deed) in [
        (Wish::Leave, Deed::Leave),
        (Wish::Radio(false), Deed::Radio),
    ] {
        test.network.ask(wish);
        test.until("no", |news| *news == News::Refused(deed, Why::NotAllowed));
    }
    lock(&test.model).denies = false;
    test.network.ask(Wish::Radio(false));
    test.until("no radio", |news| *news == News::Radio(Radio::Off));
    test.network.ask(Wish::Radio(true));
    test.until("the radio", |news| *news == News::Radio(Radio::On));
}

/// Only the last thing that you asked for counts, whatever becomes of the one before.
#[test]
fn you_may_change_your_mind() {
    let mut test = Test::held();
    test.network.ask(Wish::Join(theirs(), secret(WORD)));
    test.network.ask(Wish::Join(our_home(), None));
    test.until_told("activate 1 on 3");
    test.until_told("delete 2");
    let over = (ACTIVE_OVER, 3u32);
    test.signal(&active_path(1), ACTIVE, "StateChanged", &over);
    test.works();
    let on = Link::On {
        net: our_home(),
        page: None,
    };
    let news = test.until_link(on);
    assert!(!news.iter().any(|news| matches!(news, News::Failed(..))));
}

/// Or the balloons would go, as nobody hears of them any more.
#[test]
fn it_says_what_it_hears_after_every_scan() {
    let mut test = Test::held();
    for _ in 0..3 {
        test.network.scan();
        test.until("all of it", |news| matches!(news, News::Heard(..)));
    }
}

/// There is always one that changes, where there are many.
#[test]
fn strengths_that_never_rest_still_show() {
    let mut test = Test::held();
    lock(&test.model).points[0].1 = 41;
    let end = Instant::now() + LONG;
    let drift = (ACCESS_POINT, Props::new(), Vec::<String>::new());
    while !test.news.iter().any(|news| matches!(news, News::Heard(..))) {
        assert!(Instant::now() < end, "it never looked");
        let path = format!("{PATH}/AccessPoint/0");
        test.signal(&path, PROPERTIES, "PropertiesChanged", &drift);
        let nap = Duration::from_millis(20);
        test.events.dispatch(nap, &mut test.news).unwrap();
    }
}

#[test]
fn you_may_let_go_before_you_are_refused() {
    let mut test = Test::held();
    lock(&test.model).denies = true;
    test.network.ask(Wish::Join(our_home(), None));
    test.network.hold(false);
    assert_eq!(test.fails(), (our_home(), Why::NotAllowed));
    test.until_told("unregister");
}

#[test]
fn a_lever_that_does_nothing_stops_nothing() {
    let mut test = Test::held();
    test.network.ask(Wish::Join(theirs(), secret(WORD)));
    test.gets_going();
    lock(&test.model).denies = true;
    test.network.ask(Wish::Radio(false));
    test.until("no", |news| {
        *news == News::Refused(Deed::Radio, Why::NotAllowed)
    });
    test.works();
    test.until_told("update 2 1");
    assert!(!test.told().contains(&"delete 2".to_owned()));
}

#[test]
fn what_has_not_worked_does_not_outlive_the_session() {
    for wait in [false, true] {
        let Test {
            network,
            model,
            _bus,
            theirs: _connection,
            ..
        } = Test::held_and_joining(wait);
        drop(network);
        let told = lock(&model).told.clone();
        assert_eq!(told.last().unwrap(), "delete 2", "waited: {wait}");
    }
}

impl Test {
    fn held_and_joining(wait: bool) -> Test {
        let test = Test::held();
        test.network.ask(Wish::Join(theirs(), secret(WORD)));
        if wait {
            test.gets_going();
        }
        test
    }
}

/// WPA wants eight characters, and nobody else does.
#[test]
fn short_passwords_are_for_those_that_take_them() {
    let mut test = Test::held();
    test.network.ask(Wish::Join(theirs(), secret("short")));
    assert_eq!(test.fails(), (theirs(), Why::TooShort(8)));
    let newest = net("Newest", Kind::Password);
    test.network.ask(Wish::Join(newest, secret("short")));
    test.gets_going();
}

#[test]
fn it_says_if_it_could_not_save_it() {
    let mut test = Test::held();
    lock(&test.model).full = true;
    test.network.ask(Wish::Join(theirs(), secret(WORD)));
    test.gets_going();
    test.works();
    test.until("that", |news| *news == News::Unsaved(theirs()));
}

#[test]
fn only_networkmanager_is_believed() {
    let mut test = Test::held();
    test.network.ask(Wish::Join(theirs(), secret(WORD)));
    test.gets_going();
    let agent = lock(&test.model).agent.clone().unwrap();
    let somebody = zbus::block_on(Builder::address(&*test.address).build()).unwrap();
    let over = (ACTIVE_OVER, 3u32);
    let path = active_path(1);
    let sent = somebody.emit_signal(Some(&*agent), &*path, ACTIVE, "StateChanged", &over);
    zbus::block_on(sent).unwrap();
    // It has read that by the time it answers.
    let answer = test.asks_by(&somebody, "Theirs", 1);
    assert_eq!(answer, Err("NotAuthorized".into()));
    test.works();
    let news = test.until("being on it", |news| {
        matches!(news, News::Link(Link::On { .. }))
    });
    assert!(!news.iter().any(|news| matches!(news, News::Failed(..))));
}

/// The bus may go, and another come.
#[test]
fn it_finds_another_bus() {
    let (first, second) = (Bus::start(), Bus::start());
    let model = Arc::new(Mutex::new(home()));
    let _theirs = zbus::block_on(serve(&first.address, &model));
    let address = Arc::new(Mutex::new(first.address.clone()));
    let (news, inbox) = mpsc::channel();
    let (tell, heard) = channel::channel();
    let at = Arc::clone(&address);
    let bus = move || Builder::address(&*lock(&at).clone());
    let network = Network::on(bus, tell, None).unwrap();
    thread::spawn(move || {
        while let Ok(one) = heard.recv() {
            let _ = news.send(one);
        }
    });
    let until = |wanted: Radio| {
        let end = Instant::now() + LONG;
        while inbox.recv_timeout(end - Instant::now()).unwrap() != News::Radio(wanted) {}
    };
    until(Radio::On);
    network.hold(true);
    let _others = zbus::block_on(serve(&second.address, &model));
    *lock(&address) = second.address.clone();
    drop(first);
    until(Radio::Silent);
    until(Radio::On);
    // And you still hold it.
    lock(&model).agent = None;
    network.ask(Wish::Join(our_home(), None));
    let end = Instant::now() + LONG;
    while lock(&model).active.is_none() {
        assert!(Instant::now() < end, "nobody asked");
        thread::sleep(Duration::from_millis(5));
    }
}
