//! Who listens to your microphones, and whether anybody can, as the sound server has
//! it.
//!
//! A thread of our own hears of every change and tells us. It says that you are muted
//! only after it has looked, and never because it asked for that: PipeWire confirms a
//! request before it has done anything about it.

use crate::pulse::Line;
use anyhow::{Context as _, Result, anyhow};
use pulseaudio::protocol::{
    ChannelMap, ChannelVolume, ClientInfo, Command, Prop, Props, ProtocolError, SampleSpec,
    ServerInfo, SetDeviceMuteParams, SourceOutputInfo, SubscriptionMask, TagStructRead,
    TagStructReader, Volume, format_info::FormatInfo,
};
use smithay::reexports::calloop::{
    EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction, RegistrationToken,
    channel::{self, Event},
    generic::Generic,
    timer::{TimeoutAction, Timer},
};
use std::{
    collections::{HashMap, HashSet},
    ffi::{CStr, CString},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

/// How often it looks for a server that is not there.
const SEEK: Duration = Duration::from_secs(5);
/// How long the server may take to do what it was asked.
const CONFIRMS: Duration = Duration::from_millis(1500);
/// How long a new microphone may still change by itself, as the server remembers how it
/// was the last time.
const FRESH: Duration = Duration::from_secs(2);
/// Whoever takes fewer samples than this in a second measures how loud it is. No speech
/// fits in there.
const SPEECH: u32 = 1000;

/// A program that records, by all that it says of itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listener {
    pub pid: Option<u32>,
    pub binary: Option<String>,
    /// Its desktop entry, if it says.
    pub id: Option<String>,
    pub called: String,
}

/// What the server says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hearing {
    pub listeners: Vec<Listener>,
    /// None of them hears anything. If there are none, nobody would.
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Is(Hearing),
    /// There is no server to ask, so nobody listens through it either.
    Gone,
    /// What you wanted did not happen, and why.
    Failed(&'static str),
}

pub const NO_SERVER: &str = "No sound server answers";
pub const NO_MICROPHONE: &str = "There is no microphone";
pub const NOT_MUTED: &str = "Could not mute the microphone";
pub const NOT_OPENED: &str = "Could not turn the microphone on";

/// Never the opposite of what it is now, as that may have changed since you looked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Mute,
    Open,
}

impl Order {
    fn failed(self) -> News {
        News::Failed(match self {
            Order::Mute => NOT_MUTED,
            Order::Open => NOT_OPENED,
        })
    }
}

/// Who to ask. What becomes of it always comes in as news.
pub enum Microphone {
    Server(channel::Sender<Order>),
    /// Nobody. For headless runs, which must never touch a real one.
    Pretend(Pretence),
}

/// A microphone that is none.
pub struct Pretence {
    news: channel::Sender<News>,
    hearing: Arc<Mutex<Hearing>>,
    pub mood: Mood,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    /// It does what it is told at once.
    Fine,
    /// It says that it will, and takes this long.
    Slow(Duration),
    /// It does nothing.
    Refuses,
    /// It is not there at all.
    Gone,
}

impl Microphone {
    /// The computer's own. It listens from now on.
    pub fn server(news: channel::Sender<News>) -> Result<Microphone> {
        Ok(Microphone::Server(start(None, news)?))
    }

    pub fn pretend(news: channel::Sender<News>, mood: Mood) -> Microphone {
        Microphone::Pretend(Pretence {
            news,
            hearing: Arc::default(),
            mood,
        })
    }

    /// Never waits.
    pub fn send(&self, order: Order) {
        match self {
            Microphone::Server(orders) => {
                let _ = orders.send(order);
            }
            Microphone::Pretend(pretence) => pretence.obey(order),
        }
    }
}

impl Pretence {
    fn obey(&self, order: Order) {
        let (news, hearing) = (self.news.clone(), self.hearing.clone());
        let done = move || {
            let mut hearing = hearing.lock().unwrap_or_else(PoisonError::into_inner);
            hearing.muted = order == Order::Mute;
            let _ = news.send(News::Is(hearing.clone()));
        };
        match self.mood {
            Mood::Fine => done(),
            Mood::Slow(time) => {
                thread::spawn(move || {
                    thread::sleep(time);
                    done();
                });
            }
            Mood::Refuses => {
                let _ = self.news.send(order.failed());
            }
            Mood::Gone => {
                let _ = self.news.send(News::Failed(NO_SERVER));
            }
        }
    }

    /// As if another program did this.
    pub fn change(&self, change: impl FnOnce(&mut Hearing)) {
        let mut hearing = self.hearing.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut hearing);
        let _ = self.news.send(News::Is(hearing.clone()));
    }
}

/// Start the thread that listens. `socket` is where, unless that is the usual place.
fn start(socket: Option<PathBuf>, news: channel::Sender<News>) -> Result<channel::Sender<Order>> {
    let (queue, orders) = channel::channel();
    thread::Builder::new()
        .name("microphone".into())
        .spawn(move || {
            if let Err(error) = listen(socket, news, orders) {
                tracing::warn!("nobody watches the microphone: {error:#}");
            }
        })
        .context("starting a thread")?;
    Ok(queue)
}

fn listen(
    socket: Option<PathBuf>,
    news: channel::Sender<News>,
    orders: channel::Channel<Order>,
) -> Result<()> {
    let mut events: EventLoop<Asker> = EventLoop::try_new()?;
    let mut asker = Asker {
        socket,
        news,
        events: events.handle(),
        stop: events.get_signal(),
        line: None,
        hold: Hold::default(),
        goal: None,
        said: None,
        seeking: false,
        warned: false,
    };
    events
        .handle()
        .insert_source(orders, |event, _, asker| match event {
            Event::Msg(order) => asker.take(order),
            Event::Closed => asker.stop.stop(),
        })
        .map_err(|error| anyhow!("event loop: {}", error.error))?;
    asker.look();
    events.run(None, &mut asker, |_| {})?;
    Ok(())
}

/// That you muted all of them, also those that are yet to come.
#[derive(Default)]
struct Hold {
    on: bool,
    /// Those that were not muted before.
    ours: HashSet<CString>,
    /// Those of them that were not there as you turned the others on, or would not. They
    /// have yet to be.
    owed: HashSet<CString>,
}

/// The thread's own side of it.
struct Asker {
    socket: Option<PathBuf>,
    news: channel::Sender<News>,
    events: LoopHandle<'static, Asker>,
    stop: LoopSignal,
    line: Option<(Server, RegistrationToken)>,
    /// This outlasts a server that starts again.
    hold: Hold,
    /// What you wanted and is not so yet, and until when that is no failure.
    goal: Option<(Order, Instant)>,
    /// What we told last.
    said: Option<News>,
    /// It will look for a server again.
    seeking: bool,
    warned: bool,
}

impl Asker {
    fn take(&mut self, order: Order) {
        let known = self.line.is_some();
        let mut result = self.obey(order);
        if known && result.is_err() {
            // It may only have been restarted.
            self.hang_up();
            result = self.obey(order);
        }
        match result {
            Ok(Done::Asked) => {
                self.goal = Some((order, Instant::now() + CONFIRMS));
                self.tell(Ok(()));
                if self.goal.is_some() {
                    self.look_after(CONFIRMS);
                }
            }
            Ok(Done::Nothing) => {
                self.tell(Ok(()));
                self.say(News::Failed(NO_MICROPHONE));
            }
            Err(error) => {
                self.tell(Err(error));
                self.say(News::Failed(NO_SERVER));
            }
        }
    }

    fn obey(&mut self, order: Order) -> Result<Done> {
        if self.line.is_none() {
            self.connect()?;
        }
        let (server, _) = self.line.as_mut().context("not connected")?;
        // What others did comes first.
        server.hear(&mut self.hold)?;
        if server.microphones().next().is_none() {
            return Ok(Done::Nothing);
        }
        match order {
            Order::Mute => server.mute(&mut self.hold)?,
            Order::Open => server.open(&mut self.hold)?,
        }
        server.settle(&mut self.hold)?;
        Ok(Done::Asked)
    }

    /// Whatever there is to hear, or a server if there was none.
    fn look(&mut self) {
        let result = match &mut self.line {
            Some((server, _)) => server.hear(&mut self.hold),
            None => self.connect(),
        };
        self.tell(result);
    }

    fn look_after(&self, time: Duration) {
        let timer = Timer::from_duration(time);
        let set = self.events.insert_source(timer, |_, _, asker| {
            asker.seeking = false;
            asker.look();
            TimeoutAction::Drop
        });
        if let Err(error) = set {
            tracing::warn!("nobody checks the microphone: {error}");
        }
    }

    fn connect(&mut self) -> Result<()> {
        let socket = match &self.socket {
            Some(path) => path.clone(),
            None => pulseaudio::socket_path_from_env().context("there is no sound server")?,
        };
        let server = Server::connect(UnixStream::connect(socket)?, &mut self.hold)?;
        let heard = Generic::new(server.line.socket()?, Interest::READ, Mode::Level);
        let token = self
            .events
            .insert_source(heard, |_, _, asker| {
                asker.look();
                Ok(PostAction::Continue)
            })
            .map_err(|error| anyhow!("event loop: {}", error.error))?;
        self.line = Some((server, token));
        self.warned = false;
        Ok(())
    }

    fn hang_up(&mut self) {
        if let Some((_, token)) = self.line.take() {
            self.events.remove(token);
        }
    }

    fn tell(&mut self, result: Result<()>) {
        if let Err(error) = result {
            if !std::mem::replace(&mut self.warned, true) {
                tracing::warn!("nobody watches the microphone: {error:#}");
            }
            self.hang_up();
        }
        let Some((server, _)) = &self.line else {
            if self.goal.take().is_some() {
                self.say(News::Failed(NO_SERVER));
            }
            if !std::mem::replace(&mut self.seeking, true) {
                self.look_after(SEEK);
            }
            return self.say_once(News::Gone);
        };
        let hearing = server.hearing();
        let muted = hearing.muted;
        self.say_once(News::Is(hearing));
        if let Some((order, until)) = self.goal {
            if muted == (order == Order::Mute) {
                self.goal = None;
            } else if Instant::now() >= until {
                self.goal = None;
                self.say(order.failed());
            }
        }
    }

    fn say_once(&mut self, news: News) {
        if self.said.as_ref() != Some(&news) {
            self.said = Some(news.clone());
            self.say(news);
        }
    }

    fn say(&self, news: News) {
        let _ = self.news.send(news);
    }
}

/// What came of an order.
enum Done {
    Asked,
    /// There is nothing to mute.
    Nothing,
}

/// Something to record from.
struct Source {
    index: u32,
    name: CString,
    /// It is not a microphone but what an output plays.
    monitor: bool,
    muted: bool,
    /// The filter that makes it out of another, if one does.
    filter: Option<(String, String)>,
}

/// Something that records.
struct Stream {
    source: u32,
    client: Option<u32>,
    /// It wants nothing for now.
    paused: bool,
    rate: u32,
    filter: Option<(String, String)>,
    who: Listener,
}

fn text(props: &Props, key: &CStr) -> Option<String> {
    let bytes = props.get_bytes(key)?;
    let text = String::from_utf8_lossy(bytes.strip_suffix(&[0]).unwrap_or(bytes));
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn pid(props: &Props) -> Option<u32> {
    let pid = text(props, Prop::ApplicationProcessId.to_c_str())?;
    pid.parse().ok()
}

/// What PipeWire calls both ends of a filter.
const FILTER: &CStr = c"node.link-group";
/// Who made something. The server says this, whereas anybody may claim to be a filter.
const MAKER: &CStr = c"client.id";

/// The same for both ends of one filter, and for nothing else.
fn filter(props: &Props) -> Option<(String, String)> {
    Some((text(props, FILTER)?, text(props, MAKER)?))
}

/// The crate's own `SourceInfo` knows only some of the states that one can be in, and the
/// ports. A single one that is broken would hide all the others, and whoever listens there.
impl TagStructRead for Source {
    fn read(from: &mut TagStructReader<'_>, version: u16) -> Result<Source, ProtocolError> {
        let index = from.read_u32()?;
        let name = from.read_string_non_null()?;
        from.read_string()?;
        from.read::<SampleSpec>()?;
        from.read::<ChannelMap>()?;
        from.read_index()?;
        from.read::<ChannelVolume>()?;
        let muted = from.read_bool()?;
        let monitor = from.read_index()?.is_some();
        from.read_string()?;
        from.read_usec()?;
        from.read_string()?;
        from.read_u32()?;
        let mut props = Props::new();
        if version >= 13 {
            props = from.read()?;
            from.read_usec()?;
        }
        if version >= 15 {
            from.read::<Volume>()?;
            // Its state, its steps and its card.
            for _ in 0..3 {
                from.read_u32()?;
            }
        }
        if version >= 16 {
            for _ in 0..from.read_u32()? {
                from.read_string()?;
                from.read_string()?;
                from.read_u32()?;
                if version >= 24 {
                    from.read_u32()?;
                }
                if version >= 34 {
                    from.read_string()?;
                    from.read_u32()?;
                }
            }
            from.read_string()?;
        }
        if version >= 21 {
            for _ in 0..from.read_u8()? {
                from.read::<FormatInfo>()?;
            }
        }
        Ok(Source {
            index,
            name,
            monitor,
            muted,
            filter: filter(&props),
        })
    }
}

impl Stream {
    fn new(info: &SourceOutputInfo) -> Stream {
        let say = |prop: Prop| text(&info.props, prop.to_c_str());
        let called = say(Prop::ApplicationName).or_else(|| text(&info.props, c"node.description"));
        let called = called.or_else(|| text(&info.props, c"node.name"));
        Stream {
            source: info.source_index,
            client: info.client_index,
            paused: info.corked,
            rate: info.sample_spec.sample_rate,
            filter: filter(&info.props),
            who: Listener {
                pid: pid(&info.props),
                binary: say(Prop::ApplicationProcessBinary),
                id: say(Prop::ApplicationId),
                called: called.unwrap_or_else(|| info.name.to_string_lossy().into_owned()),
            },
        }
    }
}

/// A connection to the server, and what it said last.
struct Server {
    line: Line,
    sources: Vec<Source>,
    streams: Vec<Stream>,
    default: Option<CString>,
    /// Since when those are there that came while we were.
    fresh: HashMap<CString, Instant>,
}

impl Server {
    fn connect(stream: UnixStream, hold: &mut Hold) -> Result<Server> {
        let about =
            SubscriptionMask::SOURCE | SubscriptionMask::SOURCE_OUTPUT | SubscriptionMask::SERVER;
        let mut server = Server {
            line: Line::connect(stream, about)?,
            sources: Vec::new(),
            streams: Vec::new(),
            default: None,
            fresh: HashMap::new(),
        };
        server.look(hold)?;
        server.settle(hold)?;
        Ok(server)
    }

    /// Who listens where, and what is muted.
    fn look(&mut self, hold: &mut Hold) -> Result<()> {
        self.line.stale = false;
        let info: ServerInfo = self.line.ask(&Command::GetServerInfo)?;
        self.default = info.default_source_name;
        // Before the sources, so that none of them can be newer than what it records from.
        let streams: Vec<SourceOutputInfo> = self.line.ask(&Command::GetSourceOutputInfoList)?;
        self.streams = streams.iter().map(Stream::new).collect();
        self.ask_who()?;
        let sources: Vec<Source> = self.line.list(&Command::GetSourceInfoList)?;
        let before = std::mem::replace(&mut self.sources, sources);
        self.keep_muted(&before, hold)
    }

    /// Programs that talk to PipeWire itself say who they are only once, and not with
    /// what they record.
    fn ask_who(&mut self) -> Result<()> {
        if self.streams.iter().all(|stream| stream.who.pid.is_some()) {
            return Ok(());
        }
        let clients: Vec<ClientInfo> = self.line.ask(&Command::GetClientInfoList)?;
        for Stream { client, who, .. } in &mut self.streams {
            if who.pid.is_none()
                && let Some(client) = clients.iter().find(|c| Some(c.index) == *client)
            {
                let binary = || text(&client.props, Prop::ApplicationProcessBinary.to_c_str());
                who.pid = pid(&client.props);
                who.binary = who.binary.take().or_else(binary);
            }
        }
        Ok(())
    }

    /// While you have all of them muted, a new one is too. If another program turned one
    /// on, it knows better.
    fn keep_muted(&mut self, before: &[Source], hold: &mut Hold) -> Result<()> {
        let now = Instant::now();
        let was = |name: &CStr| before.iter().find(|source| *source.name == *name);
        for source in self.sources.iter().filter(|source| !source.monitor) {
            if was(&source.name).is_none_or(|old| old.index != source.index) {
                self.fresh.insert(source.name.clone(), now);
            }
        }
        self.fresh.retain(|_, since| now - *since < FRESH);
        if !hold.on {
            return self.pay_back(hold);
        }
        let on = |source: &&Source| !source.monitor && !source.muted;
        let (fresh, old): (Vec<&Source>, _) = self
            .sources
            .iter()
            .filter(on)
            .partition(|source| self.fresh.contains_key(&source.name));
        // One that never was muted yet may still be about to.
        if old
            .iter()
            .any(|s| was(&s.name).is_some_and(|old| old.muted))
        {
            hold.on = false;
            return Ok(());
        }
        let fresh: Vec<_> = fresh.iter().map(|s| (s.index, s.name.clone())).collect();
        for (index, name) in fresh {
            // It may have been on its way here for a while.
            if self.set(index, true)? {
                hold.ours.insert(name);
            }
        }
        Ok(())
    }

    /// Turn those on that came back, if you wanted that while they were away. The server
    /// may take a moment to remember that they were muted.
    fn pay_back(&mut self, hold: &mut Hold) -> Result<()> {
        let back = |source: &&Source| !source.monitor && hold.owed.contains(&source.name);
        let back = self.sources.iter().filter(back);
        let back: Vec<_> = back
            .map(|source| (source.index, source.name.clone(), source.muted))
            .collect();
        for (index, name, muted) in back {
            let settled = !self.fresh.contains_key(&name);
            if if muted {
                self.set(index, false)?
            } else {
                settled
            } {
                hold.owed.remove(&name);
            }
        }
        Ok(())
    }

    fn microphones(&self) -> impl Iterator<Item = &Source> {
        self.sources.iter().filter(|source| !source.monitor)
    }

    /// Whether this is the end of a filter that listens, rather than an app.
    fn filters(&self, stream: &Stream) -> bool {
        let made = |source: &Source| source.filter == stream.filter;
        stream.filter.is_some() && self.microphones().any(made)
    }

    /// Those that could hear you, and where: nowhere we know of, perhaps.
    fn listening(&self) -> impl Iterator<Item = (&Stream, Option<&Source>)> {
        self.streams.iter().filter_map(|stream| {
            // PipeWire says so if it is connected to nothing, or to another app.
            let nowhere = stream.source == u32::MAX;
            if nowhere || stream.paused || stream.rate < SPEECH || self.filters(stream) {
                return None;
            }
            let source = self.sources.iter().find(|s| s.index == stream.source);
            (!source.is_some_and(|source| source.monitor)).then_some((stream, source))
        })
    }

    /// Those that this one gets its sound from, if it is made by a filter.
    fn behind(&self, source: &Source) -> Vec<&Source> {
        let Some(filter) = &source.filter else {
            return Vec::new();
        };
        let inputs = self.streams.iter();
        let inputs = inputs.filter(|stream| stream.filter.as_ref() == Some(filter));
        inputs
            .filter_map(|stream| self.sources.iter().find(|s| s.index == stream.source))
            .filter(|behind| behind.index != source.index)
            .collect()
    }

    /// Whether nothing comes out of it: it is muted, or all that it is made of is. One
    /// filter may have another behind it, so many deep.
    fn silent(&self, source: &Source, deep: u32) -> bool {
        let behind = || {
            let all = self.behind(source);
            !all.is_empty() && all.iter().all(|source| self.silent(source, deep - 1))
        };
        source.muted || deep > 0 && behind()
    }

    fn hearing(&self) -> Hearing {
        const DEEP: u32 = 4;
        let all: Vec<_> = self.listening().collect();
        let muted = if all.is_empty() {
            self.microphones().next().is_some() && self.microphones().all(|source| source.muted)
        } else {
            let silent = |source: &Option<&Source>| source.is_some_and(|s| self.silent(s, DEEP));
            all.iter().all(|(_, source)| silent(source))
        };
        Hearing {
            listeners: all.iter().map(|(stream, _)| stream.who.clone()).collect(),
            muted,
        }
    }

    /// Ask for one to be muted or not. False if the server will not.
    fn set(&mut self, index: u32, mute: bool) -> Result<bool> {
        let which = SetDeviceMuteParams {
            device_index: Some(index),
            device_name: None,
            mute,
        };
        // It may have gone just now.
        match self.line.request(&Command::SetSourceMute(which))? {
            Ok(_) => Ok(true),
            Err(why) => {
                tracing::debug!("a microphone stays as it is: {why}");
                Ok(false)
            }
        }
    }

    /// Mute every one of them, whether anybody listens there or not.
    fn mute(&mut self, hold: &mut Hold) -> Result<()> {
        hold.on = true;
        hold.ours.extend(hold.owed.drain());
        let on = self.microphones().filter(|source| !source.muted);
        let on: Vec<_> = on.map(|s| (s.index, s.name.clone())).collect();
        for (index, name) in on {
            if self.set(index, true)? {
                hold.ours.insert(name);
            }
        }
        // Whether the server tells us or not.
        self.line.stale = true;
        Ok(())
    }

    /// Turn those on that we muted, and those that somebody listens to. If there are
    /// neither, the one that an app would get.
    fn open(&mut self, hold: &mut Hold) -> Result<()> {
        hold.on = false;
        let mut wanted: Vec<&Source> = self.listening().filter_map(|(_, s)| s).collect();
        let ours = |source: &&Source| hold.ours.contains(&source.name);
        wanted.extend(self.microphones().filter(ours));
        if wanted.is_empty() {
            let usual = |source: &&Source| Some(&source.name) == self.default.as_ref();
            wanted.extend(self.microphones().filter(usual));
        }
        let mut next = 0;
        while let Some(source) = wanted.get(next) {
            for behind in self.behind(source) {
                if wanted.iter().all(|known| known.index != behind.index) {
                    wanted.push(behind);
                }
            }
            next += 1;
        }
        let off = wanted.iter().filter(|s| s.muted && !s.monitor);
        let off: HashMap<u32, CString> = off.map(|s| (s.index, s.name.clone())).collect();
        let here: HashSet<&CString> = self.microphones().map(|source| &source.name).collect();
        hold.owed = std::mem::take(&mut hold.ours);
        hold.owed.retain(|name| !here.contains(name));
        for (index, name) in off {
            if !self.set(index, false)? {
                // It may have gone just now.
                hold.owed.insert(name);
            }
        }
        self.line.stale = true;
        Ok(())
    }

    /// Take in what the server has said by itself, if anything.
    fn hear(&mut self, hold: &mut Hold) -> Result<()> {
        self.settle(hold)?;
        // A request may have taken it in already: then there is nothing to wait for.
        while self.line.waiting()? {
            self.line.read()?;
            self.settle(hold)?;
        }
        Ok(())
    }

    /// Take in all that came along, and look again if something changed.
    fn settle(&mut self, hold: &mut Hold) -> Result<()> {
        loop {
            if !self.line.empty() {
                self.line.read()?;
            } else if self.line.stale {
                self.look(hold)?;
            } else {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests;
