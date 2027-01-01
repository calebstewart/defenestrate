//! Programs that say when they are done, so that a stopped clock need not go by itself
//! for them. With `--cues` everything that a headless run starts is told of a socket. It
//! connects there, says what it is called, and answers what it is asked:
//!
//! - `done?`: it deals with all it has received, makes a round trip to us, and says `done`
//!   and how much that was. One that hangs says `hung`.
//! - `cue` and something to do: it says `ok`, with the number of a process if it started
//!   one, or `no` and why.
//!
//! We serve it meanwhile, and the clock stands still. Only tests have such a program:
//! `tests/little_app`.

#![expect(
    clippy::disallowed_methods,
    reason = "whoever never answers keeps to no clock of ours"
)]

use crate::{app::App, launcher::descends};
use anyhow::{Context, Result, bail};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    net::sockopt::socket_peercred,
    process::{Pid, PidfdFlags, getuid, pidfd_open},
};
use smithay::reexports::calloop::EventLoop;
use std::{
    cell::{Cell, RefCell},
    io::{ErrorKind, Read, Write},
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd},
        linux::net::SocketAddrExt,
        unix::net::{SocketAddr, UnixListener, UnixStream},
    },
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

/// What tells a program the name of the socket, which is an abstract one.
const SOCKET: &str = "DEFENESTRATE_CUES";
/// How long an answer may take. That is only for when something is broken.
const PATIENCE: Duration = Duration::from_secs(60);

/// A process, and what is readable once it has ended.
struct Process {
    pid: u32,
    end: OwnedFd,
}

impl Process {
    fn new(pid: u32) -> Result<Option<Process>> {
        let raw = Pid::from_raw(pid as i32).context("no such process")?;
        match pidfd_open(raw, PidfdFlags::empty()) {
            Ok(end) => Ok(Some(Process { pid, end })),
            Err(Errno::SRCH) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn ended(&self) -> bool {
        let mut fds = [PollFd::new(&self.end, PollFlags::IN)];
        poll(&mut fds, Some(&Timespec::default())).is_ok_and(|ready| ready > 0)
    }
}

/// One that listens to us.
struct Player {
    process: Process,
    /// None until it has said so.
    name: Option<String>,
    stream: UnixStream,
    heard: Vec<u8>,
    answer: Option<String>,
    /// It said its last, and is about to end.
    leaves: bool,
}

impl Player {
    fn say(&mut self, what: &str) {
        self.answer = None;
        if writeln!(self.stream, "{what}").is_err() {
            self.leaves = true;
        }
    }

    fn hear(&mut self) {
        let mut some = [0; 256];
        while !self.leaves {
            match self.stream.read(&mut some) {
                Ok(0) => self.leaves = true,
                Ok(count) => self.heard.extend(&some[..count]),
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => self.leaves = true,
            }
        }
        while let Some(end) = self.heard.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.heard.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line[..end]).into_owned();
            match line.strip_prefix("hello ") {
                Some(name) => self.name = Some(name.to_owned()),
                None => self.answer = Some(line),
            }
        }
    }
}

pub struct Cues {
    address: String,
    listener: UnixListener,
    players: RefCell<Vec<Player>>,
    /// What was started and has yet to connect, or to end.
    expected: RefCell<Vec<Process>>,
    /// Somebody came or went.
    changed: Cell<bool>,
}

impl Cues {
    pub fn open() -> Result<Cues> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let address = format!("defenestrate-cues-{}-{count}", std::process::id());
        let listener = UnixListener::bind_addr(&SocketAddr::from_abstract_name(&address)?)?;
        listener.set_nonblocking(true)?;
        Ok(Cues {
            address,
            listener,
            players: RefCell::default(),
            expected: RefCell::default(),
            changed: Cell::default(),
        })
    }

    /// Show a program where to listen.
    pub fn connect(&self, command: &mut Command) {
        command.env(SOCKET, &self.address);
    }

    /// This one was started. Nothing goes on before it has connected, or ended.
    pub fn expect(&self, pid: u32) {
        match Process::new(pid) {
            Ok(process) => self.expected.borrow_mut().extend(process),
            Err(error) => tracing::warn!("nobody waits for process {pid}: {error:#}"),
        }
    }

    /// The process of the newest one with this name.
    #[cfg(test)]
    pub fn pid(&self, name: &str) -> Option<u32> {
        let players = self.players.borrow();
        let mut named = players.iter().rev().filter(|p| !p.leaves);
        let named = named.find(|p| p.name.as_deref() == Some(name));
        named.map(|player| player.process.pid)
    }

    /// See who has come, gone or said something.
    fn look(&self) -> Result<()> {
        let mut players = self.players.borrow_mut();
        loop {
            let stream = match self.listener.accept() {
                Ok((stream, _)) => stream,
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.into()),
            };
            let who = socket_peercred(&stream)?;
            if who.uid != getuid() {
                continue;
            }
            stream.set_nonblocking(true)?;
            let pid = who.pid.as_raw_nonzero().get() as u32;
            if let Some(process) = Process::new(pid)? {
                players.push(Player {
                    process,
                    name: None,
                    stream,
                    heard: Vec::new(),
                    answer: None,
                    leaves: false,
                });
                self.changed.set(true);
            }
        }
        for player in players.iter_mut() {
            player.hear();
        }
        let mut expected = self.expected.borrow_mut();
        let (before, due) = (players.len(), expected.len());
        expected.retain(|process| {
            let mut named = players.iter().filter(|p| p.name.is_some());
            !process.ended() && !named.any(|p| descends(p.process.pid, process.pid))
        });
        // Only now, so that whoever came and went at once was there.
        players.retain(|player| !player.leaves || !player.process.ended());
        if players.len() != before || expected.len() != due {
            self.changed.set(true);
        }
        Ok(())
    }

    /// Everybody is here, and nobody about to leave.
    fn settled(&self) -> bool {
        let players = self.players.borrow();
        let here = |player: &Player| player.name.is_some() && !player.leaves;
        self.expected.borrow().is_empty() && players.iter().all(here)
    }

    /// Serve apps until this is so.
    fn until(
        &self,
        app: &mut App,
        events: &mut EventLoop<'static, App>,
        is: impl Fn(&Cues) -> bool,
    ) -> Result<()> {
        let end = Instant::now() + PATIENCE;
        loop {
            app.flush();
            events.dispatch(Duration::ZERO, app)?;
            app.flush();
            self.look()?;
            if is(self) {
                return Ok(());
            }
            if Instant::now() > end {
                bail!("waited {PATIENCE:?} for {}", self.missing());
            }
            self.rest(events)?;
        }
    }

    /// Wait for anything to happen.
    fn rest(&self, events: &EventLoop<'static, App>) -> Result<()> {
        let (players, expected) = (self.players.borrow(), self.expected.borrow());
        // SAFETY: the loop is there until after this.
        let events = unsafe { BorrowedFd::borrow_raw(events.as_raw_fd()) };
        let mut all = vec![events, self.listener.as_fd()];
        all.extend(players.iter().map(|player| match player.leaves {
            true => player.process.end.as_fd(),
            false => player.stream.as_fd(),
        }));
        all.extend(expected.iter().map(|process| process.end.as_fd()));
        let fds = all.iter().map(|fd| PollFd::new(fd, PollFlags::IN));
        // Timers by the computer's clock do not show there.
        let nap = Timespec {
            tv_sec: 0,
            tv_nsec: 50_000_000,
        };
        match poll(&mut fds.collect::<Vec<_>>(), Some(&nap)) {
            Ok(_) | Err(Errno::INTR) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn missing(&self) -> String {
        let expected = self.expected.borrow();
        let expected = expected
            .iter()
            .map(|p| format!("process {} to listen for cues or to end", p.pid));
        let players = self.players.borrow();
        let silent = players.iter().filter(|p| p.answer.is_none() || p.leaves);
        let silent = silent.map(|player| {
            let name = player.name.as_deref().unwrap_or("somebody");
            let what = if player.leaves { "end" } else { "answer" };
            format!("{name} to {what}")
        });
        expected.chain(silent).collect::<Vec<_>>().join(", and ")
    }

    /// Let everybody do what there is to do, until nobody has anything left.
    pub fn settle(&self, app: &mut App, events: &mut EventLoop<'static, App>) -> Result<()> {
        loop {
            self.until(app, events, Cues::settled)?;
            self.changed.set(false);
            for player in self.players.borrow_mut().iter_mut() {
                player.say("done?");
            }
            self.until(app, events, |cues| {
                let players = cues.players.borrow();
                players.iter().all(|p| p.answer.is_some() && !p.leaves)
            })?;
            let players = self.players.borrow();
            let idle = |player: &Player| {
                let answer = player.answer.as_deref();
                matches!(answer, Some("done 0" | "hung"))
            };
            if !self.changed.get() && self.expected.borrow().is_empty() && players.iter().all(idle)
            {
                return Ok(());
            }
        }
    }

    /// Have the newest one with this name do something.
    pub fn cue(
        &self,
        app: &mut App,
        events: &mut EventLoop<'static, App>,
        name: &str,
        what: &str,
    ) -> Result<()> {
        // It may go by what somebody makes of the step before.
        self.settle(app, events)?;
        let pid = {
            let mut players = self.players.borrow_mut();
            let mut named = players.iter_mut().rev();
            let named = named.find(|p| p.name.as_deref() == Some(name));
            let player = named.with_context(|| format!("there is no {name}"))?;
            player.say(&format!("cue {what}"));
            player.process.pid
        };
        let answer = |cues: &Cues| {
            let players = cues.players.borrow();
            let player = players.iter().find(|p| p.process.pid == pid);
            player.map(|player| player.answer.clone())
        };
        self.until(app, events, |cues| answer(cues) != Some(None))?;
        match answer(self).flatten().as_deref() {
            // It was told to end, or the next one to ask will see that it has.
            None | Some("ok") => {}
            Some(answer) => match answer.strip_prefix("ok ") {
                Some(started) => self.expect(started.parse()?),
                None => bail!("{name}: {answer}"),
            },
        }
        self.settle(app, events)
    }
}
