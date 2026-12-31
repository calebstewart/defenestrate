//! How loud the computer is, as its sound server has it.
//!
//! Pressing something only leaves a note for a thread of our own. That one talks to
//! the server, which may be slow or not there at all, and tells us what it says.
//!
//! The `pulseaudio` crate's `Client` can neither set a volume nor say when one
//! changes, so this speaks the protocol underneath it. PipeWire does too.

use anyhow::{Context as _, Result, anyhow, bail, ensure};
use defenestrate_world::walkman::{Level, Press};
use pulseaudio::protocol::{
    AuthParams, AuthReply, ChannelVolume, Command, CommandReply, GetSinkInfo, MAX_VERSION, Prop,
    Props, ServerInfo, SetClientNameReply, SetDeviceMuteParams, SetDeviceVolumeParams, SinkInfo,
    SubscriptionMask, Volume as Loudness, read_ack_message, read_descriptor, read_reply_message,
    write_command_message, write_descriptor,
};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use smithay::reexports::calloop::{
    EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction, RegistrationToken,
    channel::{self, Event},
    generic::Generic,
};
use std::{
    collections::HashMap,
    ffi::CString,
    io::{BufReader, Read},
    os::unix::net::UnixStream,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

/// How long the server may take to answer.
const PATIENCE: Duration = Duration::from_secs(3);
/// What you pressed longer ago than this no longer counts, or the volume would jump
/// once a slow server is back.
const LATE: Duration = Duration::from_secs(1);
/// How many presses can wait.
const QUEUE: usize = 32;
/// No answer is longer than this, in bytes.
const LONGEST: u32 = 1 << 20;

/// Where the sound comes out, and how loud.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub name: String,
    pub level: Level,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Is(Output),
    /// There is nothing to turn up, and why. `asked` if you just tried to.
    Gone {
        why: &'static str,
        asked: bool,
    },
}

const NO_SERVER: &str = "No sound server answers";
const NO_OUTPUT: &str = "Nothing here makes sound";

#[derive(Debug, Clone, Copy)]
pub enum Order {
    /// Only say how loud it is.
    Look,
    /// The same, but if there still is nothing to turn up you need not hear it again.
    LookAgain,
    Press(Press),
}

impl Order {
    fn asked(self) -> bool {
        !matches!(self, Order::LookAgain)
    }
}

/// Who to ask.
pub enum Volume {
    /// The sound server, once there is something to ask it.
    Server {
        news: channel::Sender<News>,
        queue: Option<channel::SyncSender<(Order, Instant)>>,
    },
    /// Nobody. For headless runs, which must leave the computer's volume alone.
    Pretend(Option<Output>),
}

impl Volume {
    pub fn server(news: channel::Sender<News>) -> Volume {
        Volume::Server { news, queue: None }
    }

    /// Never waits. What becomes of it comes in as news, or is returned at once if
    /// this only pretends.
    pub fn send(&mut self, order: Order) -> Option<News> {
        match self {
            Volume::Pretend(output) => {
                if let (Some(output), Order::Press(press)) = (&mut *output, order) {
                    output.level = output.level.after(press);
                }
                Some(self.pretended(order.asked()))
            }
            Volume::Server { news, queue } => {
                if queue.is_none() {
                    match start(None, news.clone()) {
                        Ok(started) => *queue = Some(started),
                        Err(error) => tracing::warn!("no volume: {error:#}"),
                    }
                }
                // If it is full, the server is not keeping up anyway.
                let queue = queue.as_ref()?;
                let _ = queue.try_send((order, Instant::now()));
                None
            }
        }
    }

    /// As if another program did this. Nothing if there is a real server.
    pub fn pretend(&mut self, change: impl FnOnce(&mut Option<Output>)) -> Option<News> {
        let Volume::Pretend(output) = self else {
            return None;
        };
        change(output);
        Some(self.pretended(false))
    }

    fn pretended(&self, asked: bool) -> News {
        match self {
            Volume::Pretend(Some(output)) => News::Is(output.clone()),
            _ => News::Gone {
                why: NO_SERVER,
                asked,
            },
        }
    }
}

/// Start the thread that asks. `socket` is where, unless that is the usual place.
fn start(
    socket: Option<PathBuf>,
    news: channel::Sender<News>,
) -> Result<channel::SyncSender<(Order, Instant)>> {
    let (queue, orders) = channel::sync_channel(QUEUE);
    thread::Builder::new()
        .name("volume".into())
        .spawn(move || {
            if let Err(error) = listen(socket, news, orders) {
                tracing::warn!("no volume: {error:#}");
            }
        })
        .context("starting a thread")?;
    Ok(queue)
}

fn listen(
    socket: Option<PathBuf>,
    news: channel::Sender<News>,
    orders: channel::Channel<(Order, Instant)>,
) -> Result<()> {
    let mut events: EventLoop<Asker> = EventLoop::try_new()?;
    let mut asker = Asker {
        socket,
        news,
        events: events.handle(),
        stop: events.get_signal(),
        line: None,
        balances: HashMap::new(),
        said: None,
        warned: false,
    };
    events
        .handle()
        .insert_source(orders, |event, _, asker| match event {
            Event::Msg((order, since)) => asker.take(order, since),
            Event::Closed => asker.stop.stop(),
        })
        .map_err(|error| anyhow!("event loop: {}", error.error))?;
    events.run(None, &mut asker, |_| {})?;
    Ok(())
}

/// The thread's own side of it.
struct Asker {
    socket: Option<PathBuf>,
    news: channel::Sender<News>,
    events: LoopHandle<'static, Asker>,
    stop: LoopSignal,
    line: Option<(Server, RegistrationToken)>,
    /// What the last connection knew of these.
    balances: Balances,
    /// What we told last.
    said: Option<News>,
    warned: bool,
}

impl Asker {
    fn take(&mut self, order: Order, since: Instant) {
        if since.elapsed() > LATE {
            return;
        }
        let known = self.line.is_some();
        let mut goal = None;
        let mut result = self.obey(order, &mut goal);
        if known && result.is_err() && since.elapsed() <= LATE {
            // It may only have been restarted.
            self.hang_up();
            result = self.obey(order, &mut goal);
        }
        self.tell(result, order.asked());
    }

    /// The `goal` is what a press comes to, once that is known. Trying again goes
    /// for the same, as the first try may have got there.
    fn obey(&mut self, order: Order, goal: &mut Option<Goal>) -> Result<Option<Output>> {
        if self.line.is_none() {
            self.connect()?;
        }
        let (server, _) = self.line.as_mut().context("not connected")?;
        // What others did comes first.
        server.hear()?;
        if let Order::Press(press) = order {
            if goal.is_none() {
                *goal = server.goal(press);
            }
            if let Some(goal) = goal {
                server.reach(goal)?;
            }
        }
        server.settle()?;
        Ok(server.output())
    }

    fn connect(&mut self) -> Result<()> {
        let socket = match &self.socket {
            Some(path) => path.clone(),
            None => pulseaudio::socket_path_from_env().context("there is no sound server")?,
        };
        let server = Server::connect(UnixStream::connect(socket)?, self.balances.clone())?;
        let heard = Generic::new(
            server.stream.get_ref().try_clone()?,
            Interest::READ,
            Mode::Level,
        );
        let token = self
            .events
            .insert_source(heard, |_, _, asker| {
                asker.hear();
                Ok(PostAction::Continue)
            })
            .map_err(|error| anyhow!("event loop: {}", error.error))?;
        self.line = Some((server, token));
        Ok(())
    }

    /// The server has something to say by itself, or is gone.
    fn hear(&mut self) {
        let Some((server, _)) = &mut self.line else {
            return;
        };
        let result = server.hear().map(|()| server.output());
        self.tell(result, false);
    }

    fn hang_up(&mut self) {
        if let Some((server, token)) = self.line.take() {
            self.balances = server.balances;
            self.events.remove(token);
        }
    }

    fn tell(&mut self, result: Result<Option<Output>>, asked: bool) {
        let news = match result {
            Ok(Some(output)) => News::Is(output),
            Ok(None) => News::Gone {
                why: NO_OUTPUT,
                asked,
            },
            Err(error) => {
                if !std::mem::replace(&mut self.warned, true) {
                    tracing::warn!("no volume: {error:#}");
                }
                self.hang_up();
                News::Gone {
                    why: NO_SERVER,
                    asked,
                }
            }
        };
        // What you asked for gets an answer even if that is nothing new.
        if asked || self.said.as_ref() != Some(&news) {
            self.said = Some(news.clone());
            let _ = self.news.send(news);
        }
    }
}

/// How loud each channel of an output was when it last was not silent, by its name.
type Balances = HashMap<CString, Vec<u32>>;

/// How loud an output should become, by its name.
struct Goal(CString, Level);

/// The output that sounds go to.
struct Sink {
    name: CString,
    called: String,
    loudness: Vec<u32>,
    muted: bool,
}

impl Sink {
    fn new(info: SinkInfo) -> Sink {
        let port = info.ports.get(info.active_port);
        let port = port.and_then(|port| port.description.as_deref());
        let called = port.or(info.description.as_deref());
        let called = called.unwrap_or(&info.name).to_string_lossy().into_owned();
        Sink {
            called,
            loudness: info.cvolume.channels().iter().map(|v| v.as_u32()).collect(),
            muted: info.muted,
            name: info.name,
        }
    }

    fn level(&self) -> Level {
        let most = self.loudness.iter().copied().max().unwrap_or(0);
        let whole = u64::from(Loudness::NORM.as_u32());
        Level {
            percent: ((u64::from(most) * 100 + whole / 2) / whole) as u32,
            muted: self.muted,
        }
    }
}

/// As loud as this, with the same balance.
fn turned(balance: &[u32], percent: u32) -> Vec<u32> {
    let whole = u64::from(Loudness::NORM.as_u32());
    let to = (whole * u64::from(percent) + 50) / 100;
    let most = u64::from(balance.iter().copied().max().unwrap_or(0));
    let turn = |v: &u32| match most {
        0 => to as u32,
        _ => ((u64::from(*v) * to + most / 2) / most) as u32,
    };
    balance.iter().map(turn).collect()
}

/// What proves that we are the same user. A server that wants no proof still wants
/// something of this length.
pub fn cookie() -> Vec<u8> {
    const LENGTH: usize = 256;
    let cookie = pulseaudio::cookie_path_from_env().and_then(|path| std::fs::read(path).ok());
    cookie
        .filter(|cookie| cookie.len() == LENGTH)
        .unwrap_or_else(|| vec![0; LENGTH])
}

/// An answer as it came, or why the server refuses.
type Answer = Result<Vec<u8>, String>;

/// A connection to the server.
struct Server {
    stream: BufReader<UnixStream>,
    version: u16,
    /// The number of the last request.
    asked: u32,
    /// Something changed since we last looked.
    stale: bool,
    sink: Option<Sink>,
    balances: Balances,
}

impl Server {
    fn connect(stream: UnixStream, balances: Balances) -> Result<Server> {
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        let mut server = Server {
            stream: BufReader::new(stream),
            version: MAX_VERSION,
            asked: 0,
            stale: false,
            sink: None,
            balances,
        };
        let auth: AuthReply = server.ask(&Command::Auth(AuthParams {
            version: MAX_VERSION,
            supports_shm: false,
            supports_memfd: false,
            cookie: cookie(),
        }))?;
        server.version = auth.version.min(MAX_VERSION);
        let mut props = Props::new();
        props.set(Prop::ApplicationName, c"Defenestrate");
        let _: SetClientNameReply = server.ask(&Command::SetClientName(props))?;
        let about = SubscriptionMask::SINK | SubscriptionMask::SERVER;
        server.tell(&Command::Subscribe(about))?;
        server.look()?;
        Ok(server)
    }

    fn output(&self) -> Option<Output> {
        self.sink.as_ref().map(|sink| Output {
            name: sink.called.clone(),
            level: sink.level(),
        })
    }

    /// Which output it is now, and how loud.
    fn look(&mut self) -> Result<()> {
        self.stale = false;
        let info: ServerInfo = self.ask(&Command::GetServerInfo)?;
        let name = info.default_sink_name.filter(|name| !name.is_empty());
        self.sink = None;
        let Some(name) = name else {
            return Ok(());
        };
        let which = GetSinkInfo {
            index: None,
            name: Some(name),
        };
        match self.request(&Command::GetSinkInfo(which))? {
            Ok(answer) => {
                let (_, info): (_, SinkInfo) = read_reply_message(&mut &answer[..], self.version)?;
                let sink = Sink::new(info);
                if sink.loudness.iter().any(|v| *v > 0) {
                    self.balances
                        .insert(sink.name.clone(), sink.loudness.clone());
                }
                self.sink = Some(sink);
            }
            // It went just now. We will hear of the next.
            Err(why) => tracing::debug!("no default output: {why}"),
        }
        Ok(())
    }

    fn goal(&self, press: Press) -> Option<Goal> {
        let sink = self.sink.as_ref()?;
        Some(Goal(sink.name.clone(), sink.level().after(press)))
    }

    fn reach(&mut self, Goal(name, is): &Goal) -> Result<()> {
        let Some(sink) = self.sink.as_ref().filter(|sink| sink.name == *name) else {
            // Another one is in its place, which may be much louder.
            return Ok(());
        };
        let was = sink.level();
        if is.percent != was.percent {
            let balance = self.balances.get(name);
            let balance = balance.filter(|b| b.len() == sink.loudness.len());
            let loudness = turned(balance.unwrap_or(&sink.loudness), is.percent);
            self.tell(&Command::SetSinkVolume(SetDeviceVolumeParams {
                device_index: None,
                device_name: Some(name.clone()),
                volume: channels(&loudness),
            }))?;
            // Until the server says otherwise, which it does if it changed.
            if let Some(sink) = &mut self.sink {
                sink.loudness = loudness;
            }
        }
        if is.muted != was.muted {
            self.tell(&Command::SetSinkMute(SetDeviceMuteParams {
                device_index: None,
                device_name: Some(name.clone()),
                mute: is.muted,
            }))?;
            if let Some(sink) = &mut self.sink {
                sink.muted = is.muted;
            }
        }
        Ok(())
    }

    /// Take in what the server has said by itself, if anything.
    fn hear(&mut self) -> Result<()> {
        self.settle()?;
        // A request may have taken it in already: then there is nothing to wait for.
        while self.waiting()? {
            self.read()?;
            self.settle()?;
        }
        Ok(())
    }

    /// Whether there is something to read, or the server is gone.
    fn waiting(&self) -> Result<bool> {
        let mut heard = [PollFd::new(self.stream.get_ref(), PollFlags::IN)];
        Ok(poll(&mut heard, Some(&Timespec::default()))? > 0)
    }

    /// Take in all that came along, and look again if something changed.
    fn settle(&mut self) -> Result<()> {
        loop {
            if !self.stream.buffer().is_empty() {
                self.read()?;
            } else if self.stale {
                self.look()?;
            } else {
                return Ok(());
            }
        }
    }

    /// A request that is answered with something.
    fn ask<T: CommandReply>(&mut self, command: &Command) -> Result<T> {
        let answer = self.request(command)?.map_err(|why| anyhow!(why))?;
        Ok(read_reply_message(&mut &answer[..], self.version)?.1)
    }

    /// A request that is only confirmed.
    fn tell(&mut self, command: &Command) -> Result<()> {
        let answer = self.request(command)?.map_err(|why| anyhow!(why))?;
        read_ack_message(&mut &answer[..])?;
        Ok(())
    }

    /// Any request, and what comes of it.
    fn request(&mut self, command: &Command) -> Result<Answer> {
        self.asked += 1;
        let number = self.asked;
        write_command_message(self.stream.get_mut(), number, command, self.version)?;
        let until = Instant::now() + PATIENCE;
        while Instant::now() < until {
            match self.read()? {
                Some((to, answer)) if to == number => return Ok(answer),
                _ => {}
            }
        }
        bail!("no answer")
    }

    /// The next message, if it answers a request: which, and what it says.
    fn read(&mut self) -> Result<Option<(u32, Answer)>> {
        let head = read_descriptor(&mut self.stream)?;
        ensure!(head.length <= LONGEST, "{} bytes at once", head.length);
        let mut message = Vec::new();
        write_descriptor(&mut message, &head)?;
        let start = message.len();
        message.resize(start + head.length as usize, 0);
        self.stream.read_exact(&mut message[start..])?;
        if head.channel != u32::MAX {
            // Sound, which we never asked for.
            return Ok(None);
        }
        Ok(
            match Command::read_tag_prefixed(&mut &message[start..], self.version) {
                Ok((number, Command::Reply)) => Some((number, Ok(message))),
                Ok((number, Command::Error(why))) => Some((number, Err(format!("{why:?}")))),
                Ok((_, Command::SubscribeEvent(_))) => {
                    self.stale = true;
                    None
                }
                // Nothing we know about.
                _ => None,
            },
        )
    }
}

fn channels(loudness: &[u32]) -> ChannelVolume {
    let mut all = ChannelVolume::empty();
    for one in loudness {
        all.push(Loudness::from_u32_clamped(*one));
    }
    all
}

#[cfg(test)]
mod tests;
