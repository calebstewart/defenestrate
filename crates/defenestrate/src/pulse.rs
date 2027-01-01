//! A connection to the computer's sound server, for what the volume and the
//! microphones have in common.
//!
//! The `pulseaudio` crate's `Client` can neither set a volume or mute anything nor say
//! when that changes, so this speaks the protocol underneath it. PipeWire does too.

#![expect(clippy::disallowed_methods, reason = "the sound server has real time")]

use anyhow::{Result, anyhow, bail, ensure};
use pulseaudio::protocol::{
    AuthParams, AuthReply, Command, CommandReply, MAX_VERSION, Prop, Props, SetClientNameReply,
    SubscriptionMask, TagStructRead, TagStructReader, read_ack_message, read_descriptor,
    read_reply_message, write_command_message, write_descriptor,
};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{
    io::{BufReader, Read},
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};

/// How long the server may take to answer.
pub const PATIENCE: Duration = Duration::from_secs(3);
/// No answer is longer than this, in bytes.
const LONGEST: u32 = 1 << 20;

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
pub type Answer = Result<Vec<u8>, String>;

/// A connection to the server.
pub struct Line {
    stream: BufReader<UnixStream>,
    pub version: u16,
    /// The number of the last request.
    asked: u32,
    /// Something changed since this was last made false.
    pub stale: bool,
}

impl Line {
    /// Connect, and hear of changes to these.
    pub fn connect(stream: UnixStream, about: SubscriptionMask) -> Result<Line> {
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        let mut line = Line {
            stream: BufReader::new(stream),
            version: MAX_VERSION,
            asked: 0,
            stale: false,
        };
        let auth: AuthReply = line.ask(&Command::Auth(AuthParams {
            version: MAX_VERSION,
            supports_shm: false,
            supports_memfd: false,
            cookie: cookie(),
        }))?;
        line.version = auth.version.min(MAX_VERSION);
        let mut props = Props::new();
        props.set(Prop::ApplicationName, c"Defenestrate");
        let _: SetClientNameReply = line.ask(&Command::SetClientName(props))?;
        line.tell(&Command::Subscribe(about))?;
        Ok(line)
    }

    /// The same socket, to wait for.
    pub fn socket(&self) -> Result<UnixStream> {
        Ok(self.stream.get_ref().try_clone()?)
    }

    /// Whether all that came has been read.
    pub fn empty(&self) -> bool {
        self.stream.buffer().is_empty()
    }

    /// Whether there is something to read, or the server is gone.
    pub fn waiting(&self) -> Result<bool> {
        let mut heard = [PollFd::new(self.stream.get_ref(), PollFlags::IN)];
        Ok(poll(&mut heard, Some(&Timespec::default()))? > 0)
    }

    /// A request that is answered with something.
    pub fn ask<T: CommandReply>(&mut self, command: &Command) -> Result<T> {
        let answer = self.request(command)?.map_err(|why| anyhow!(why))?;
        Ok(read_reply_message(&mut &answer[..], self.version)?.1)
    }

    /// A request that is answered with a list, each of which is read by `T`.
    pub fn list<T: TagStructRead>(&mut self, command: &Command) -> Result<Vec<T>> {
        let answer = self.request(command)?.map_err(|why| anyhow!(why))?;
        let mut rest = &answer[..];
        read_descriptor(&mut rest)?;
        let mut from = TagStructReader::new(&mut rest, self.version);
        // That it is an answer, and to what.
        from.read_u32()?;
        from.read_u32()?;
        let mut all = Vec::new();
        while from.has_data_left()? {
            all.push(from.read()?);
        }
        Ok(all)
    }

    /// A request that is only confirmed.
    pub fn tell(&mut self, command: &Command) -> Result<()> {
        let answer = self.request(command)?.map_err(|why| anyhow!(why))?;
        read_ack_message(&mut &answer[..])?;
        Ok(())
    }

    /// Any request, and what comes of it.
    pub fn request(&mut self, command: &Command) -> Result<Answer> {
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
    pub fn read(&mut self) -> Result<Option<(u32, Answer)>> {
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
