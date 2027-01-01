//! Against a small sound server of our own, never the computer's.

use super::*;
use crate::pulse::PATIENCE;
use pulseaudio::protocol::{
    AuthReply, MAX_VERSION, PulseError, SetClientNameReply, SubscriptionEvent,
    SubscriptionEventFacility, SubscriptionEventType,
    port_info::{PortAvailable, PortDirection, PortInfo, PortType},
    read_command_message, write_ack_message, write_command_message, write_error,
    write_reply_message,
};
use std::{
    ffi::CStr,
    io::BufReader,
    os::unix::net::UnixListener,
    sync::{Arc, Mutex},
};
use tempfile::TempDir;

const NORM: u32 = 0x10000;

/// What the server knows, which "other programs" may change.
struct State {
    sinks: Vec<SinkInfo>,
    /// The one that sounds go to.
    default: Option<&'static CStr>,
    /// Those connected now, to be told of changes.
    clients: Vec<UnixStream>,
    /// How often something was set.
    sets: usize,
    /// Break the connection right after the next change is confirmed.
    breaks: bool,
}

struct Fake {
    dir: TempDir,
    state: Arc<Mutex<State>>,
}

fn sink(name: &CStr, called: &CStr, loudness: &[u32]) -> SinkInfo {
    SinkInfo {
        cvolume: channels(loudness),
        ports: vec![PortInfo {
            name: c"port".into(),
            port_type: PortType::Unknown,
            description: Some(called.into()),
            dir: PortDirection::Input,
            priority: 0,
            available: PortAvailable::Yes,
            availability_group: None,
        }],
        name: name.into(),
        ..SinkInfo::new_dummy(0)
    }
}

impl Fake {
    fn new() -> Fake {
        let state = State {
            sinks: vec![
                sink(c"built-in", c"Speakers", &[NORM / 2, NORM / 4]),
                sink(c"usb", c"Headphones", &[NORM / 5; 2]),
            ],
            default: Some(c"built-in"),
            clients: Vec::new(),
            sets: 0,
            breaks: false,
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

    /// Another program changes something.
    fn change(&self, about: SubscriptionEventFacility, change: impl FnOnce(&mut State)) {
        let mut state = self.state.lock().unwrap();
        change(&mut state);
        announce(&mut state, about);
    }

    fn loudness(&self, sink: usize) -> Vec<u32> {
        let state = self.state.lock().unwrap();
        let all = state.sinks[sink].cvolume;
        all.channels().iter().map(|v| v.as_u32()).collect()
    }
}

fn announce(state: &mut State, about: SubscriptionEventFacility) {
    let event = Command::SubscribeEvent(SubscriptionEvent {
        event_facility: about,
        event_type: SubscriptionEventType::Changed,
        index: Some(0),
    });
    state
        .clients
        .retain_mut(|client| write_command_message(client, u32::MAX, &event, MAX_VERSION).is_ok());
}

/// Answer one program for as long as it is there.
fn serve(client: UnixStream, state: &Mutex<State>) {
    let mut client = BufReader::new(client);
    while let Ok((number, command)) = read_command_message(&mut client, MAX_VERSION) {
        // Nobody else writes to it meanwhile.
        let mut state = state.lock().unwrap();
        let to = client.get_mut();
        let find = |state: &State, name: Option<CString>| {
            let mut all = state.sinks.iter();
            all.position(|sink| Some(&sink.name) == name.as_ref())
        };
        match command {
            Command::Auth(auth) => {
                // As real ones insist.
                assert_eq!(auth.cookie.len(), 256);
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
                    default_sink_name: state.default.map(CStr::to_owned),
                    ..Default::default()
                };
                write_reply_message(to, number, &reply, MAX_VERSION)
            }
            Command::GetSinkInfo(which) => match find(&state, which.name) {
                Some(at) => write_reply_message(to, number, &state.sinks[at], MAX_VERSION),
                None => write_error(to, number, &PulseError::NoEntity),
            },
            Command::SetSinkVolume(new) => {
                let at = find(&state, new.device_name).unwrap();
                state.sinks[at].cvolume = new.volume;
                state.sets += 1;
                announce(&mut state, SubscriptionEventFacility::Sink);
                write_ack_message(to, number)
            }
            Command::SetSinkMute(new) => {
                let at = find(&state, new.device_name).unwrap();
                state.sinks[at].muted = new.mute;
                state.sets += 1;
                announce(&mut state, SubscriptionEventFacility::Sink);
                write_ack_message(to, number)
            }
            other => panic!("nobody should ask for {other:?}"),
        }
        .unwrap();
        if state.breaks && state.sets > 0 {
            state.breaks = false;
            for client in state.clients.drain(..) {
                let _ = client.shutdown(std::net::Shutdown::Both);
            }
            return;
        }
    }
}

/// The program's side of it.
struct Listener {
    events: EventLoop<'static, Vec<News>>,
    volume: Volume,
    heard: Vec<News>,
}

impl Listener {
    fn new(socket: PathBuf) -> Listener {
        let events = EventLoop::try_new().unwrap();
        let (news, inbox) = channel::channel();
        let hear = |event, _: &mut (), heard: &mut Vec<News>| {
            if let Event::Msg(news) = event {
                heard.push(news);
            }
        };
        events.handle().insert_source(inbox, hear).unwrap();
        Listener {
            events,
            volume: Volume::Server {
                queue: Some(start(Some(socket), news.clone()).unwrap()),
                news,
            },
            heard: Vec::new(),
        }
    }

    fn send(&mut self, order: Order) {
        assert_eq!(self.volume.send(order), None);
    }

    /// Wait until the last thing it heard is this.
    fn expect(&mut self, news: &News) {
        let end = Instant::now() + PATIENCE * 2;
        while self.heard.last() != Some(news) {
            assert!(Instant::now() < end, "{news:?}, not {:?}", self.heard);
            let wait = Duration::from_millis(20);
            self.events.dispatch(wait, &mut self.heard).unwrap();
        }
    }

    fn is(&mut self, name: &str, percent: u32, muted: bool) {
        self.expect(&News::Is(Output {
            name: name.into(),
            level: Level { percent, muted },
        }));
    }
}

const LOUDER: Order = Order::Press(Press::Louder);
const QUIETER: Order = Order::Press(Press::Quieter);
const MUTE: Order = Order::Press(Press::Mute);

#[test]
fn turns_it_up_and_down_and_keeps_the_balance() {
    let fake = Fake::new();
    let mut listener = Listener::new(fake.socket());
    listener.send(Order::Look);
    listener.is("Speakers", 50, false);
    assert_eq!(fake.state.lock().unwrap().sets, 0, "it only looked");
    listener.send(LOUDER);
    listener.is("Speakers", 55, false);
    listener.send(QUIETER);
    listener.is("Speakers", 50, false);
    assert_eq!(fake.loudness(0), [NORM / 2, NORM / 4]);
    // Down to nothing and back, the left is still twice as loud.
    for _ in 0..10 {
        listener.send(QUIETER);
    }
    listener.is("Speakers", 0, false);
    assert_eq!(fake.loudness(0), [0, 0]);
    for _ in 0..10 {
        listener.send(LOUDER);
    }
    listener.is("Speakers", 50, false);
    let [left, right] = fake.loudness(0)[..] else {
        panic!("two channels");
    };
    assert_eq!(left, NORM / 2);
    assert!(right.abs_diff(NORM / 4) < 20, "{right}");
}

#[test]
fn mutes_and_is_heard_again() {
    let fake = Fake::new();
    let mut listener = Listener::new(fake.socket());
    listener.send(MUTE);
    listener.is("Speakers", 50, true);
    listener.send(QUIETER);
    listener.is("Speakers", 45, true);
    listener.send(LOUDER);
    listener.is("Speakers", 50, false);
    assert!(!fake.state.lock().unwrap().sinks[0].muted);
}

#[test]
fn follows_what_others_do() {
    let fake = Fake::new();
    let mut listener = Listener::new(fake.socket());
    listener.send(Order::Look);
    listener.is("Speakers", 50, false);
    fake.change(SubscriptionEventFacility::Sink, |state| {
        state.sinks[0].cvolume = channels(&[NORM * 13 / 10; 2]);
    });
    listener.is("Speakers", 130, false);
    // You plug in headphones.
    fake.change(SubscriptionEventFacility::Server, |state| {
        state.default = Some(c"usb");
    });
    listener.is("Headphones", 20, false);
    listener.send(LOUDER);
    listener.is("Headphones", 25, false);
    assert_eq!(fake.loudness(0), [NORM * 13 / 10; 2], "not those");
    fake.change(SubscriptionEventFacility::Server, |state| {
        state.default = None;
    });
    listener.expect(&News::Gone {
        why: NO_OUTPUT,
        asked: false,
    });
    listener.send(LOUDER);
    listener.expect(&News::Gone {
        why: NO_OUTPUT,
        asked: true,
    });
}

#[test]
fn a_restarted_server_is_found_again() {
    let fake = Fake::new();
    let mut listener = Listener::new(fake.socket());
    listener.send(Order::Look);
    listener.is("Speakers", 50, false);
    std::fs::remove_file(fake.socket()).unwrap();
    for client in fake.state.lock().unwrap().clients.drain(..) {
        client.shutdown(std::net::Shutdown::Both).unwrap();
    }
    listener.expect(&News::Gone {
        why: NO_SERVER,
        asked: false,
    });
    listener.send(LOUDER);
    listener.expect(&News::Gone {
        why: NO_SERVER,
        asked: true,
    });
    fake.open();
    listener.send(LOUDER);
    listener.is("Speakers", 55, false);
}

/// What one press did is not done again, only because the answer got lost.
#[test]
fn a_press_counts_once() {
    let fake = Fake::new();
    let mut listener = Listener::new(fake.socket());
    listener.send(Order::Look);
    listener.is("Speakers", 50, false);
    for (order, percent, muted) in [(MUTE, 50, true), (LOUDER, 55, false)] {
        fake.state.lock().unwrap().breaks = true;
        fake.state.lock().unwrap().sets = 0;
        listener.heard.clear();
        listener.send(order);
        listener.is("Speakers", percent, muted);
        thread::sleep(Duration::from_millis(100));
        let state = fake.state.lock().unwrap();
        assert!(!state.breaks, "it broke");
        assert_eq!(state.sinks[0].muted, muted);
    }
    assert_eq!(fake.loudness(0)[0], (NORM * 55 + 50) / 100);
}

/// What another program did just before you pressed something is not undone, nor
/// is the wrong output turned.
#[test]
fn a_press_goes_by_the_latest() {
    let fake = Fake::new();
    let stream = UnixStream::connect(fake.socket()).unwrap();
    let mut server = Server::connect(stream, Balances::new()).unwrap();
    assert_eq!(server.output().unwrap().level.percent, 50);
    fake.change(SubscriptionEventFacility::Sink, |state| {
        state.sinks[0].cvolume = channels(&[NORM / 5; 2]);
    });
    server.hear().unwrap();
    let Goal(name, level) = server.goal(Press::Louder).unwrap();
    assert_eq!((name.as_c_str(), level.percent), (c"built-in", 25));
    fake.change(SubscriptionEventFacility::Server, |state| {
        state.default = Some(c"usb");
    });
    server.hear().unwrap();
    // One that was meant for the other does nothing.
    server.reach(&Goal(name, level)).unwrap();
    assert_eq!(fake.state.lock().unwrap().sets, 0);
    assert_eq!(server.goal(Press::Louder).unwrap().0.as_c_str(), c"usb");
}

#[test]
fn the_balance_outlasts_silence_and_other_outputs() {
    let fake = Fake::new();
    let mut listener = Listener::new(fake.socket());
    listener.send(Order::Look);
    listener.is("Speakers", 50, false);
    for _ in 0..10 {
        listener.send(QUIETER);
    }
    listener.is("Speakers", 0, false);
    let plug = |name| {
        fake.change(SubscriptionEventFacility::Server, |state| {
            state.default = Some(name);
        });
    };
    plug(c"usb");
    listener.is("Headphones", 20, false);
    // The server starts anew, too.
    for client in fake.state.lock().unwrap().clients.drain(..) {
        client.shutdown(std::net::Shutdown::Both).unwrap();
    }
    listener.expect(&News::Gone {
        why: NO_SERVER,
        asked: false,
    });
    plug(c"built-in");
    listener.send(Order::LookAgain);
    listener.is("Speakers", 0, false);
    listener.send(LOUDER);
    listener.is("Speakers", 5, false);
    let loudness = fake.loudness(0);
    assert!(loudness[0].abs_diff(loudness[1] * 2) <= 2, "{loudness:?}");
}

#[test]
fn a_missing_or_silent_server_holds_nothing_up() {
    let tmp = tempfile::tempdir().unwrap();
    let silent = tmp.path().join("silent");
    let _never_answers = UnixListener::bind(&silent).unwrap();
    for socket in [silent, tmp.path().join("missing")] {
        let mut listener = Listener::new(socket);
        let mut slowest = Duration::ZERO;
        // Many more than can wait.
        for _ in 0..QUEUE * 10 {
            let start = Instant::now();
            listener.send(LOUDER);
            slowest = slowest.max(start.elapsed());
        }
        assert!(slowest < Duration::from_millis(16), "{slowest:?}");
        listener.expect(&News::Gone {
            why: NO_SERVER,
            asked: true,
        });
    }
}

#[test]
fn pretending_reaches_no_server() {
    let mut volume = Volume::Pretend(None);
    let gone = |asked| News::Gone {
        why: NO_SERVER,
        asked,
    };
    assert_eq!(volume.send(LOUDER), Some(gone(true)));
    let output = Output {
        name: "Speakers".into(),
        level: Level {
            percent: 40,
            muted: false,
        },
    };
    let new = output.clone();
    let news = volume.pretend(|output| *output = Some(new));
    assert_eq!(news, Some(News::Is(output)));
    let Some(News::Is(output)) = volume.send(LOUDER) else {
        panic!("it is there now");
    };
    assert_eq!(output.level.percent, 45);
}

/// Changes the volume of a real server, so only of one that you name for it: its
/// socket is in DEFENESTRATE_TEST_SERVER, and its output must be at 50%.
#[test]
#[ignore]
fn agrees_with_a_real_server() {
    let socket = std::env::var_os("DEFENESTRATE_TEST_SERVER").expect("names a socket");
    let mut listener = Listener::new(socket.into());
    listener.send(Order::Look);
    let end = Instant::now() + PATIENCE;
    while listener.heard.is_empty() && Instant::now() < end {
        let wait = Duration::from_millis(20);
        listener.events.dispatch(wait, &mut listener.heard).unwrap();
    }
    let Some(News::Is(first)) = listener.heard.first().cloned() else {
        panic!("{:?}", listener.heard);
    };
    assert_eq!(first.level.percent, 50, "{first:?}");
    // As fast as a held key.
    for step in 1..=8 {
        listener.send(LOUDER);
        listener.is(&first.name, 50 + step * 5, false);
        thread::sleep(Duration::from_millis(20));
    }
    listener.send(MUTE);
    listener.is(&first.name, 90, true);
    for _ in 0..8 {
        listener.send(QUIETER);
    }
    listener.is(&first.name, 50, true);
    listener.send(MUTE);
    listener.is(&first.name, 50, false);
    // It never went the wrong way in between, and another program sees the same.
    let up: Vec<_> = (listener.heard.iter())
        .map_while(|news| match news {
            News::Is(output) if !output.level.muted => Some(output.level.percent),
            _ => None,
        })
        .collect();
    assert!(up.is_sorted(), "{up:?}");
    let mut other = Listener::new(std::env::var_os("DEFENESTRATE_TEST_SERVER").unwrap().into());
    other.send(Order::Look);
    other.is(&first.name, 50, false);
}
