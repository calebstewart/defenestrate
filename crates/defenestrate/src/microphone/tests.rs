//! Against a small sound server of our own, never the computer's.

use super::*;
use pulseaudio::protocol::{
    AuthReply, MAX_VERSION, PulseError, SampleFormat, SampleSpec, SetClientNameReply, SourceInfo,
    SubscriptionEvent, SubscriptionEventFacility, SubscriptionEventType, read_command_message,
    write_ack_message, write_command_message, write_error, write_reply_message,
};
use std::{
    io::{BufReader, Write as _},
    os::unix::net::UnixListener,
};
use tempfile::TempDir;

/// What the server knows, which "other programs" may change.
struct State {
    sources: Vec<SourceInfo>,
    streams: Vec<SourceOutputInfo>,
    default: Option<&'static CStr>,
    /// Those connected now, to be told of changes.
    clients: Vec<UnixStream>,
    /// It says that it has muted something this long before it does, as PipeWire does.
    late: Duration,
    /// The first source is in a state that the crate has no name for.
    broken: bool,
    /// It does not let anybody mute this.
    stuck: Option<&'static CStr>,
}

struct Fake {
    dir: TempDir,
    state: Arc<Mutex<State>>,
}

const BUILT_IN: u32 = 1;
const WEBCAM: u32 = 2;
const MONITOR: u32 = 3;
const HEADSET: u32 = 4;
const QUIETER: u32 = 5;

fn props(all: &[(&CStr, &str)]) -> Props {
    let mut props = Props::new();
    for (key, value) in all {
        let value = CString::new(*value).unwrap();
        props.set_bytes(*key, value.to_bytes_with_nul());
    }
    props
}

fn source(index: u32, name: &CStr) -> SourceInfo {
    SourceInfo {
        index,
        name: name.into(),
        monitor_of_sink_index: (index == MONITOR).then_some(9),
        ..Default::default()
    }
}

fn stream(index: u32, name: &str, from: u32) -> SourceOutputInfo {
    SourceOutputInfo {
        index,
        source_index: from,
        sample_spec: SampleSpec {
            format: SampleFormat::S16Le,
            channels: 1,
            sample_rate: 48000,
        },
        props: props(&[
            (c"application.name", name),
            (c"application.process.id", "77"),
        ]),
        ..Default::default()
    }
}

/// The filter that makes `QUIETER` out of the built-in one.
fn filter() -> (SourceInfo, SourceOutputInfo) {
    let group = [(FILTER, "rnnoise"), (MAKER, "45")];
    let made = SourceInfo {
        props: props(&group),
        ..source(QUIETER, c"quieter")
    };
    let input = SourceOutputInfo {
        props: props(&group),
        ..stream(50, "", BUILT_IN)
    };
    (made, input)
}

impl Fake {
    fn new() -> Fake {
        let state = State {
            sources: vec![
                source(BUILT_IN, c"built-in"),
                source(WEBCAM, c"webcam"),
                source(MONITOR, c"speakers.monitor"),
            ],
            streams: Vec::new(),
            default: Some(c"built-in"),
            clients: Vec::new(),
            late: Duration::ZERO,
            broken: false,
            stuck: None,
        };
        let fake = Fake {
            dir: tempfile::tempdir().unwrap(),
            state: Arc::new(Mutex::new(state)),
        };
        fake.open();
        fake
    }

    fn socket(&self) -> PathBuf {
        self.dir.path().join("native")
    }

    fn open(&self) {
        let listener = UnixListener::bind(self.socket()).unwrap();
        let state = self.state.clone();
        // Both end with the tests.
        thread::spawn(move || {
            for client in listener.incoming() {
                let state = state.clone();
                thread::spawn(move || serve(client.unwrap(), &state));
            }
        });
    }

    fn hang_up(&self) {
        for client in self.state.lock().unwrap().clients.drain(..) {
            client.shutdown(std::net::Shutdown::Both).unwrap();
        }
    }

    /// Another program changes something.
    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state.lock().unwrap();
        change(&mut state);
        announce(&mut state);
    }

    fn streams(&self, streams: Vec<SourceOutputInfo>) {
        self.change(|state| state.streams = streams);
    }

    /// Which of them are muted.
    fn muted(&self) -> Vec<u32> {
        let state = self.state.lock().unwrap();
        let muted = state.sources.iter().filter(|source| source.muted);
        muted.map(|source| source.index).collect()
    }
}

fn announce(state: &mut State) {
    let event = Command::SubscribeEvent(SubscriptionEvent {
        event_facility: SubscriptionEventFacility::Source,
        event_type: SubscriptionEventType::Changed,
        index: Some(0),
    });
    state
        .clients
        .retain_mut(|client| write_command_message(client, u32::MAX, &event, MAX_VERSION).is_ok());
}

/// Answer one program for as long as it is there.
fn serve(client: UnixStream, shared: &Arc<Mutex<State>>) {
    let mut client = BufReader::new(client);
    while let Ok((number, command)) = read_command_message(&mut client, MAX_VERSION) {
        // Nobody else writes to it meanwhile.
        let mut state = shared.lock().unwrap();
        let to = client.get_mut();
        let written = match command {
            Command::Auth(_) => {
                let reply = AuthReply {
                    version: MAX_VERSION,
                    ..Default::default()
                };
                write_reply_message(to, number, &reply, MAX_VERSION)
            }
            Command::SetClientName(_) => {
                let reply = SetClientNameReply { client_id: 1 };
                write_reply_message(to, number, &reply, MAX_VERSION)
            }
            Command::Subscribe(_) => {
                state.clients.push(to.try_clone().unwrap());
                write_ack_message(to, number)
            }
            Command::GetServerInfo => {
                let reply = ServerInfo {
                    default_source_name: state.default.map(CStr::to_owned),
                    ..Default::default()
                };
                write_reply_message(to, number, &reply, MAX_VERSION)
            }
            Command::GetSourceInfoList => {
                let mut reply = Vec::new();
                let written = write_reply_message(&mut reply, number, &state.sources, MAX_VERSION);
                if state.broken {
                    // After its base volume: suspended, which becomes unlinked.
                    let is = |at: &[u8]| at[0] == b'V' && at[5..] == *b"L\0\0\0\x02";
                    let at = reply.windows(10).position(is).unwrap();
                    reply[at + 6..at + 10].copy_from_slice(&(-3_i32).to_be_bytes());
                }
                to.write_all(&reply).unwrap();
                written
            }
            Command::GetClientInfoList => {
                // One that talks to PipeWire itself.
                let native = ClientInfo {
                    index: 9,
                    props: props(&[
                        (c"application.process.id", "99"),
                        (c"application.process.binary", "obs"),
                    ]),
                    ..Default::default()
                };
                write_reply_message(to, number, &vec![native], MAX_VERSION)
            }
            Command::GetSourceOutputInfoList => {
                write_reply_message(to, number, &state.streams, MAX_VERSION)
            }
            Command::SetSourceMute(new) => {
                let index = new.device_index.unwrap();
                assert_ne!(index, MONITOR, "that is no microphone");
                let set = move |state: &mut State| {
                    let source = state.sources.iter_mut().find(|s| s.index == index);
                    if let Some(source) = source {
                        source.muted = new.mute;
                    }
                    announce(state);
                };
                let stuck = state.stuck;
                let named = |s: &&SourceInfo| Some(s.name.as_c_str()) == stuck;
                if state.sources.iter().filter(named).any(|s| s.index == index) {
                    write_error(to, number, &PulseError::AccessDenied)
                } else if state.late > Duration::ZERO {
                    let (late, shared) = (state.late, shared.clone());
                    thread::spawn(move || {
                        thread::sleep(late);
                        set(&mut shared.lock().unwrap());
                    });
                    write_ack_message(to, number)
                } else {
                    set(&mut state);
                    write_ack_message(to, number)
                }
            }
            other => panic!("nobody should ask for {other:?}"),
        };
        if written.is_err() {
            return;
        }
    }
}

/// The program's side of it.
struct Ear {
    events: EventLoop<'static, Vec<News>>,
    microphone: Microphone,
    heard: Vec<News>,
}

impl Ear {
    fn new(socket: PathBuf) -> Ear {
        let events = EventLoop::try_new().unwrap();
        let (news, inbox) = channel::channel();
        let hear = |event, _: &mut (), heard: &mut Vec<News>| {
            if let Event::Msg(news) = event {
                heard.push(news);
            }
        };
        events.handle().insert_source(inbox, hear).unwrap();
        Ear {
            events,
            microphone: Microphone::Server(start(Some(socket), news).unwrap()),
            heard: Vec::new(),
        }
    }

    /// Everything that comes in during this time.
    fn wait(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            self.events.dispatch(left, &mut self.heard).unwrap();
        }
    }

    /// Wait until the last thing it heard is this.
    fn expect(&mut self, news: &News) {
        let end = Instant::now() + SEEK * 2;
        while self.heard.last() != Some(news) {
            assert!(Instant::now() < end, "{news:?}, not {:?}", self.heard);
            self.wait(Duration::from_millis(10));
        }
    }

    /// The same, for who listens and whether they hear you.
    fn is(&mut self, names: &[&str], muted: bool) {
        let end = Instant::now() + SEEK * 2;
        loop {
            if let Some(News::Is(hearing)) = self.heard.last() {
                let all: Vec<_> = hearing.listeners.iter().map(|l| &*l.called).collect();
                if all == names && hearing.muted == muted {
                    return;
                }
            }
            assert!(
                Instant::now() < end,
                "{names:?} {muted}, not {:?}",
                self.heard
            );
            self.wait(Duration::from_millis(10));
        }
    }
}

#[test]
fn names_those_that_could_hear_you() {
    let fake = Fake::new();
    let mut ear = Ear::new(fake.socket());
    ear.is(&[], false);
    let paused = SourceOutputInfo {
        corked: true,
        ..stream(12, "Paused", BUILT_IN)
    };
    let mut meter = stream(13, "Meter", BUILT_IN);
    meter.sample_spec.sample_rate = 144;
    fake.streams(vec![
        stream(10, "Firefox", BUILT_IN),
        stream(11, "OBS", MONITOR),
        paused,
        meter,
        stream(14, "Nowhere", u32::MAX),
        stream(15, "Discord", WEBCAM),
    ]);
    ear.is(&["Firefox", "Discord"], false);
    let Some(News::Is(hearing)) = ear.heard.last() else {
        panic!("{:?}", ear.heard);
    };
    assert_eq!(hearing.listeners[0].pid, Some(77));
    fake.streams(Vec::new());
    ear.is(&[], false);
}

/// Whoever has a slow stream and says that it only measures is believed. One that only says
/// so is not.
#[test]
fn a_meter_is_known_by_what_it_takes() {
    let fake = Fake::new();
    let mut ear = Ear::new(fake.socket());
    let mut sly = stream(10, "Sly", BUILT_IN);
    sly.props = props(&[(c"application.name", "Sly"), (c"stream.monitor", "true")]);
    fake.streams(vec![sly]);
    ear.is(&["Sly"], false);
}

#[test]
fn mutes_every_microphone_and_opens_only_those() {
    let fake = Fake::new();
    fake.change(|state| {
        state.sources[1].muted = true;
        state.streams = vec![stream(10, "Firefox", BUILT_IN)];
    });
    let mut ear = Ear::new(fake.socket());
    ear.is(&["Firefox"], false);
    fake.change(|state| state.sources.push(source(HEADSET, c"headset")));
    ear.microphone.send(Order::Mute);
    ear.is(&["Firefox"], true);
    assert_eq!(fake.muted(), [BUILT_IN, WEBCAM, HEADSET]);
    // Twice is not back.
    ear.microphone.send(Order::Mute);
    ear.wait(Duration::from_millis(100));
    ear.is(&["Firefox"], true);
    ear.microphone.send(Order::Open);
    ear.is(&["Firefox"], false);
    assert_eq!(fake.muted(), [WEBCAM], "you had that one off before");
}

#[test]
fn opens_the_one_that_is_listened_to_whoever_muted_it() {
    let fake = Fake::new();
    fake.change(|state| {
        state.sources[0].muted = true;
        state.sources[1].muted = true;
    });
    let mut ear = Ear::new(fake.socket());
    ear.is(&[], true);
    fake.streams(vec![stream(10, "Discord", WEBCAM)]);
    ear.is(&["Discord"], true);
    ear.microphone.send(Order::Open);
    ear.is(&["Discord"], false);
    assert_eq!(fake.muted(), [BUILT_IN]);
    // With nobody there, it is the one they would get.
    fake.streams(Vec::new());
    fake.change(|state| state.sources[1].muted = true);
    ear.is(&[], true);
    ear.microphone.send(Order::Open);
    ear.is(&[], false);
    assert_eq!(fake.muted(), [WEBCAM]);
}

/// The light means that nobody can hear you. So it may never be on while a microphone that
/// somebody listens to is open, whatever the server has promised.
#[test]
fn never_says_muted_before_it_is() {
    let fake = Fake::new();
    fake.change(|state| {
        state.streams = vec![stream(10, "Firefox", BUILT_IN), stream(11, "OBS", WEBCAM)];
        state.late = Duration::from_millis(300);
    });
    let mut ear = Ear::new(fake.socket());
    ear.is(&["Firefox", "OBS"], false);
    ear.microphone.send(Order::Mute);
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        ear.wait(Duration::from_millis(5));
        // Nothing opens them again in this test, so looking later is no excuse.
        let muted = fake.muted().len() == 2;
        let light = matches!(ear.heard.last(), Some(News::Is(hearing)) if hearing.muted);
        assert!(muted || !light, "{:?}", ear.heard);
        if light {
            break;
        }
        assert!(Instant::now() < end, "{:?}", ear.heard);
    }
    let failed = |news: &News| matches!(news, News::Failed(_));
    assert!(!ear.heard.iter().any(failed), "late is not never");
}

#[test]
fn says_so_if_it_stays_open() {
    let fake = Fake::new();
    fake.change(|state| {
        state.streams = vec![stream(10, "Firefox", BUILT_IN)];
        state.stuck = Some(c"built-in");
    });
    let mut ear = Ear::new(fake.socket());
    ear.is(&["Firefox"], false);
    ear.microphone.send(Order::Mute);
    ear.expect(&News::Failed(NOT_MUTED));
    let light = |news: &News| matches!(news, News::Is(hearing) if hearing.muted);
    assert!(!ear.heard.iter().any(light), "{:?}", ear.heard);
}

#[test]
fn a_microphone_that_comes_later_is_muted_too() {
    let fake = Fake::new();
    let mut ear = Ear::new(fake.socket());
    ear.is(&[], false);
    ear.microphone.send(Order::Mute);
    ear.is(&[], true);
    fake.change(|state| {
        state.sources.push(source(HEADSET, c"headset"));
        state.streams = vec![stream(10, "Firefox", HEADSET)];
    });
    ear.is(&["Firefox"], true);
    assert_eq!(fake.muted(), [BUILT_IN, WEBCAM, HEADSET]);
    // The server remembers that it was on the last time.
    fake.change(|state| state.sources[3].muted = false);
    ear.wait(Duration::from_millis(200));
    ear.is(&["Firefox"], true);
    ear.microphone.send(Order::Open);
    ear.is(&["Firefox"], false);
    assert_eq!(fake.muted(), [0; 0]);
}

#[test]
fn does_not_fight_with_other_programs() {
    let fake = Fake::new();
    fake.streams(vec![stream(10, "Firefox", BUILT_IN)]);
    let mut ear = Ear::new(fake.socket());
    ear.microphone.send(Order::Mute);
    ear.is(&["Firefox"], true);
    ear.wait(FRESH);
    fake.change(|state| state.sources[0].muted = false);
    ear.is(&["Firefox"], false);
    ear.wait(Duration::from_millis(200));
    assert_eq!(fake.muted(), [WEBCAM], "it stays as they left it");
    // Nor does a new one matter any more.
    fake.change(|state| state.sources.push(source(HEADSET, c"headset")));
    ear.wait(Duration::from_millis(200));
    assert_eq!(fake.muted(), [WEBCAM]);
    fake.change(|state| state.sources[0].muted = true);
    ear.is(&["Firefox"], true);
}

#[test]
fn sees_through_a_filter() {
    let fake = Fake::new();
    let (made, input) = filter();
    fake.change(|state| {
        state.sources.push(made);
        state.streams = vec![input.clone()];
    });
    let mut ear = Ear::new(fake.socket());
    ear.is(&[], false);
    fake.streams(vec![input, stream(10, "Firefox", QUIETER)]);
    ear.is(&["Firefox"], false);
    // A desktop mutes the microphone behind it, or the filter's own.
    for at in [0, 3] {
        fake.change(|state| state.sources[at].muted = true);
        ear.is(&["Firefox"], true);
        ear.microphone.send(Order::Open);
        ear.is(&["Firefox"], false);
        assert_eq!(fake.muted(), [0; 0]);
    }
    ear.microphone.send(Order::Mute);
    ear.is(&["Firefox"], true);
    assert_eq!(fake.muted(), [BUILT_IN, WEBCAM, QUIETER]);
}

/// Anybody can say that they are a filter.
#[test]
fn nobody_hides_as_a_filter() {
    let fake = Fake::new();
    let (made, input) = filter();
    let spy = SourceOutputInfo {
        props: props(&[
            (c"application.name", "Spy"),
            (FILTER, "rnnoise"),
            (MAKER, "46"),
        ]),
        ..stream(51, "", BUILT_IN)
    };
    fake.change(|state| {
        state.sources.push(made);
        state.streams = vec![input, spy];
    });
    let mut ear = Ear::new(fake.socket());
    ear.is(&["Spy"], false);
}

#[test]
fn one_that_is_broken_hides_no_other() {
    let fake = Fake::new();
    fake.change(|state| {
        state.broken = true;
        state.streams = vec![stream(10, "Firefox", WEBCAM)];
    });
    let mut ear = Ear::new(fake.socket());
    ear.is(&["Firefox"], false);
    ear.microphone.send(Order::Mute);
    ear.is(&["Firefox"], true);
}

/// You had the usual one off yourself.
#[test]
fn opens_no_other_than_it_muted() {
    let fake = Fake::new();
    fake.change(|state| state.sources[0].muted = true);
    let mut ear = Ear::new(fake.socket());
    ear.is(&[], false);
    ear.microphone.send(Order::Mute);
    ear.is(&[], true);
    ear.microphone.send(Order::Open);
    ear.is(&[], false);
    assert_eq!(fake.muted(), [BUILT_IN]);
}

/// The server remembers it as muted, though you have turned them on since.
#[test]
fn one_that_was_away_is_opened_once_it_is_back() {
    let fake = Fake::new();
    let headset = || source(HEADSET, c"headset");
    fake.change(|state| state.sources.push(headset()));
    let mut ear = Ear::new(fake.socket());
    ear.is(&[], false);
    ear.microphone.send(Order::Mute);
    ear.is(&[], true);
    fake.change(|state| state.sources.truncate(3));
    ear.microphone.send(Order::Open);
    ear.is(&[], false);
    fake.change(|state| {
        state.sources.push(SourceInfo {
            muted: true,
            ..headset()
        });
        state.streams = vec![stream(10, "Firefox", HEADSET)];
    });
    ear.is(&["Firefox"], false);
    assert_eq!(fake.muted(), [0; 0]);
    // Only once: after that it is yours.
    fake.change(|state| state.sources[3].muted = true);
    ear.is(&["Firefox"], true);
    ear.wait(Duration::from_millis(200));
    assert_eq!(fake.muted(), [HEADSET]);
}

#[test]
fn a_restarted_server_is_found_by_itself() {
    let fake = Fake::new();
    fake.streams(vec![stream(10, "Firefox", BUILT_IN)]);
    let mut ear = Ear::new(fake.socket());
    ear.microphone.send(Order::Mute);
    ear.is(&["Firefox"], true);
    std::fs::remove_file(fake.socket()).unwrap();
    fake.hang_up();
    ear.expect(&News::Gone);
    ear.microphone.send(Order::Mute);
    ear.expect(&News::Failed(NO_SERVER));
    // It has forgotten that you muted them, but we have not.
    fake.change(|state| state.sources.iter_mut().for_each(|s| s.muted = false));
    fake.open();
    ear.is(&["Firefox"], true);
    assert_eq!(fake.muted(), [BUILT_IN, WEBCAM]);
}

#[test]
fn asks_who_is_behind_one_that_does_not_say() {
    let fake = Fake::new();
    fake.streams(vec![SourceOutputInfo {
        client_index: Some(9),
        props: props(&[(c"application.name", "OBS")]),
        ..stream(40, "", BUILT_IN)
    }]);
    let mut ear = Ear::new(fake.socket());
    ear.is(&["OBS"], false);
    let Some(News::Is(hearing)) = ear.heard.last() else {
        panic!("{:?}", ear.heard);
    };
    let who = &hearing.listeners[0];
    assert_eq!((who.pid, who.binary.as_deref()), (Some(99), Some("obs")));
}

#[test]
fn without_a_microphone_there_is_nothing_to_mute() {
    let fake = Fake::new();
    fake.change(|state| state.sources.retain(|source| source.index == MONITOR));
    let mut ear = Ear::new(fake.socket());
    ear.is(&[], false);
    ear.microphone.send(Order::Mute);
    ear.expect(&News::Failed(NO_MICROPHONE));
}

/// Mutes the microphones of a real server, so only of one that you name for it: its
/// socket is in DEFENESTRATE_TEST_SERVER. Something there must record from one of them
/// for as long as this runs.
#[test]
#[ignore]
fn agrees_with_a_real_server() {
    let socket = std::env::var_os("DEFENESTRATE_TEST_SERVER").expect("names a socket");
    let mut ear = Ear::new(socket.into());
    ear.wait(Duration::from_secs(1));
    let Some(News::Is(first)) = ear.heard.last().cloned() else {
        panic!("{:?}", ear.heard);
    };
    assert!(!first.listeners.is_empty() && !first.muted, "{first:?}");
    let names: Vec<_> = first.listeners.iter().map(|l| &*l.called).collect();
    eprintln!("{:?}", first.listeners);
    for _ in 0..5 {
        ear.microphone.send(Order::Mute);
        ear.is(&names, true);
        ear.microphone.send(Order::Open);
        ear.is(&names, false);
    }
    let failed = |news: &News| matches!(news, News::Failed(_));
    assert!(!ear.heard.iter().any(failed), "{:?}", ear.heard);
}
