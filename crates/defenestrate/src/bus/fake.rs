//! A message bus for tests, by chapter and verse of the D-Bus specification: what it says
//! of a bus that our programs and their apps could notice, and nothing of any one program
//! that is one. It starts no services. `tests` has it and the real one answer the same
//! questions.
//!
//! It is on threads of its own, one for each connection, and all it knows is behind one lock.

use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags, recvmsg, sendmsg, sockopt,
};
use std::{
    collections::{BTreeMap, HashMap},
    io::{self, IoSlice, IoSliceMut, Write},
    mem::MaybeUninit,
    net::Shutdown,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::{UnixListener, UnixStream},
    },
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
};
use zbus::{
    DynamicType, Message, OwnedMatchRule,
    fdo::{ReleaseNameReply, RequestNameFlags, RequestNameReply},
    message::{Flags, Header, PrimaryHeader, Type},
};

const BUS: &str = "org.freedesktop.DBus";
const PATH: &str = "/org/freedesktop/DBus";
const GUID: &str = "0123456789abcdef0123456789abcdef";
/// What is in every message before its length is known.
const PRIMARY: usize = 16;
/// As many files as we take at once.
const FILES: usize = 16;

/// It ends when this does, and everybody's connection with it.
pub struct Fake {
    pub address: String,
    dir: tempfile::TempDir,
    listener: Arc<UnixListener>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    /// The number of the last connection.
    last: u32,
    peers: BTreeMap<String, Peer>,
    /// Who has a name, and then who waits for it.
    names: BTreeMap<String, Vec<(String, RequestNameFlags)>>,
    /// Who waits for an answer: the caller, the number of its call, and who it asked.
    asked: Vec<(String, u32, String)>,
    /// What services are to be started with.
    environment: HashMap<String, String>,
}

struct Peer {
    stream: UnixStream,
    rules: Vec<OwnedMatchRule>,
}

/// An error's name, and what it says.
type Refusal = (&'static str, String);

impl Fake {
    pub fn start() -> Fake {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bus");
        let listener = Arc::new(UnixListener::bind(&path).unwrap());
        let state = Arc::<Mutex<State>>::default();
        let (theirs, shared) = (Arc::clone(&listener), Arc::clone(&state));
        thread::spawn(move || {
            while let Ok((stream, _)) = theirs.accept() {
                let state = Arc::clone(&shared);
                thread::spawn(move || serve(stream, &state));
            }
        });
        Fake {
            address: format!("unix:path={}", super::escaped(&path)),
            dir,
            listener,
            state,
        }
    }

    /// How many are on it.
    pub fn connections(&self) -> usize {
        lock(&self.state).peers.len()
    }

    /// What somebody had it give to services.
    pub fn environment(&self) -> HashMap<String, String> {
        lock(&self.state).environment.clone()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        // Nobody comes in any more, and then all go.
        let _ = rustix::net::shutdown(&self.listener, rustix::net::Shutdown::Both);
        let _ = std::fs::remove_file(self.dir.path().join("bus"));
        for peer in lock(&self.state).peers.values() {
            let _ = peer.stream.shutdown(Shutdown::Both);
        }
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One side of a connection, and what has come in that nobody has read.
struct Inbox {
    stream: UnixStream,
    bytes: Vec<u8>,
    files: Vec<OwnedFd>,
}

impl Inbox {
    /// Wait for more. An error if there is none to come.
    fn more(&mut self) -> io::Result<()> {
        let mut bytes = [0; 4096];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(FILES))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let into = &mut [IoSliceMut::new(&mut bytes)];
        let got = recvmsg(&self.stream, into, &mut control, RecvFlags::CMSG_CLOEXEC)?;
        for message in control.drain() {
            if let RecvAncillaryMessage::ScmRights(files) = message {
                self.files.extend(files);
            }
        }
        if got.bytes == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.bytes.extend(&bytes[..got.bytes]);
        Ok(())
    }

    fn line(&mut self) -> io::Result<String> {
        loop {
            if let Some(end) = self.bytes.windows(2).position(|two| two == b"\r\n") {
                let line: Vec<u8> = self.bytes.drain(..end + 2).collect();
                return Ok(String::from_utf8_lossy(&line[..end]).into_owned());
            }
            self.more()?;
        }
    }

    fn message(&mut self) -> io::Result<Message> {
        while self.bytes.len() < PRIMARY {
            self.more()?;
        }
        let (_, length) = PrimaryHeader::parse_with_len(&self.bytes).map_err(io::Error::other)?;
        while self.bytes.len() < length {
            self.more()?;
        }
        let bytes = self.bytes.drain(..length).collect();
        Message::from_parts(bytes, &mut self.files).map_err(io::Error::other)
    }

    /// "Authentication Protocol", with the one mechanism that there is for sockets like this.
    fn authenticate(&mut self) -> io::Result<()> {
        while self.bytes.is_empty() {
            self.more()?;
        }
        if self.bytes.remove(0) != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let you = rustix::process::getuid().as_raw().to_string();
        let you: String = you.bytes().map(|digit| format!("{digit:02x}")).collect();
        loop {
            let line = self.line()?;
            let words: Vec<&str> = line.split(' ').collect();
            let answer = match words[..] {
                // It is asked who it is. That it says nothing will do: the socket knows.
                ["AUTH", "EXTERNAL"] => "DATA".to_owned(),
                ["DATA"] | ["DATA", ""] => format!("OK {GUID}"),
                ["AUTH", "EXTERNAL", who] | ["DATA", who] if who == you => format!("OK {GUID}"),
                ["AUTH", ..] | ["DATA", _] | ["CANCEL"] => "REJECTED EXTERNAL".to_owned(),
                ["NEGOTIATE_UNIX_FD"] => "AGREE_UNIX_FD".to_owned(),
                ["BEGIN"] => return Ok(()),
                _ => "ERROR".to_owned(),
            };
            (&self.stream).write_all(format!("{answer}\r\n").as_bytes())?;
        }
    }
}

/// All that one connection has to say.
fn serve(stream: UnixStream, state: &Mutex<State>) {
    let Ok(ours) = stream.try_clone() else {
        return;
    };
    let mut inbox = Inbox {
        stream: ours,
        bytes: Vec::new(),
        files: Vec::new(),
    };
    // Before anything else it has to say hello.
    let hello = inbox.authenticate().and_then(|()| inbox.message());
    let Ok(hello) = hello else {
        return;
    };
    let named = |header: &Header<'_>, name: &str| {
        header
            .member()
            .is_some_and(|member| member.as_str() == name)
    };
    if !named(&hello.header(), "Hello") {
        return;
    }
    let name = {
        let mut state = lock(state);
        state.last += 1;
        let name = format!(":1.{}", state.last);
        let rules = Vec::new();
        state.peers.insert(name.clone(), Peer { stream, rules });
        let hello = signed(&hello, &name);
        state.answer(&hello.header(), &name);
        state.tell(&name, "NameAcquired", &name);
        state.changed(&name, "", &name);
        name
    };
    while let Ok(message) = inbox.message() {
        lock(state).route(signed(&message, &name), &name);
    }
    lock(state).leave(&name);
}

/// The same, with who sent it. Only the bus can say that.
fn signed(message: &Message, sender: &str) -> Message {
    let body = message.body();
    let files = message.data().fds().iter();
    let files = files.map(|file| file.as_fd().try_clone_to_owned().unwrap().into());
    let builder = zbus::message::Builder::from(message.header()).sender(sender);
    // SAFETY: body and signature are of the same message.
    let built = unsafe { builder.build_raw_body(body.data(), body.signature(), files.collect()) };
    built.unwrap()
}

impl State {
    fn owner(&self, name: &str) -> Option<String> {
        if self.peers.contains_key(name) {
            return Some(name.to_owned());
        }
        self.names.get(name).map(|line| line[0].0.clone())
    }

    /// Where a message goes: "Message Bus Message Routing".
    fn route(&mut self, message: Message, from: &str) {
        let header = message.header();
        let flags = header.primary().flags();
        let kind = header.message_type();
        let to = header.destination().map(ToString::to_string);
        if kind == Type::MethodCall && to.as_deref().is_none_or(|to| to == BUS) {
            return self.call(&message, from);
        }
        let Some(to) = to else {
            return self.broadcast(&message, from);
        };
        let Some(owner) = self.owner(&to) else {
            if kind == Type::MethodCall {
                let (name, why) = if flags.contains(Flags::NO_AUTO_START) {
                    ("NameHasNoOwner", format!("Nobody is called {to}"))
                } else {
                    ("ServiceUnknown", format!("There is no service {to}"))
                };
                self.refuse(&header, (name, why));
            }
            return;
        };
        match (kind, header.reply_serial()) {
            (Type::MethodCall, _) if !flags.contains(Flags::NO_REPLY_EXPECTED) => {
                let number = header.primary().serial_num().get();
                self.asked.push((from.to_owned(), number, owner.clone()));
            }
            (Type::MethodReturn | Type::Error, Some(number)) => {
                let call = (owner.clone(), number.get(), from.to_owned());
                let Some(at) = self.asked.iter().position(|asked| *asked == call) else {
                    // Nobody asked.
                    return;
                };
                self.asked.remove(at);
            }
            _ => {}
        }
        self.send(&owner, &message);
    }

    fn send(&self, to: &str, message: &Message) {
        let Some(peer) = self.peers.get(to) else {
            return;
        };
        // One that has gone is noticed by its own thread.
        let _ = send(&peer.stream, message);
    }

    /// To everybody with a rule that it fits, once.
    fn broadcast(&self, message: &Message, from: &str) {
        for (name, peer) in &self.peers {
            let wants = |rule: &OwnedMatchRule| {
                let sender = rule.sender().map(|sender| sender.as_str());
                let theirs = sender.is_none_or(|sender| {
                    sender == from || self.owner(sender).as_deref() == Some(from)
                });
                theirs && rule.matches(message).unwrap_or(false)
            };
            if peer.rules.iter().any(wants) {
                self.send(name, message);
            }
        }
    }

    /// Everybody may know who has a name now.
    fn changed(&self, name: &str, old: &str, new: &str) {
        let signal = Message::signal(PATH, BUS, "NameOwnerChanged").sender(BUS);
        self.broadcast(&signal.build(&(name, old, new)).unwrap(), BUS);
    }

    /// A signal about a name for one of them alone.
    fn tell(&self, to: &str, what: &str, name: &str) {
        let signal = Message::signal(PATH, BUS, what).sender(BUS).destination(to);
        self.send(to, &signal.build(&(name,)).unwrap());
    }

    fn answer<B: zbus::export::serde::Serialize + DynamicType>(&self, call: &Header<'_>, body: &B) {
        if !call.primary().flags().contains(Flags::NO_REPLY_EXPECTED) {
            let reply = Message::method_return(call).sender(BUS);
            let to = call.sender().unwrap();
            self.send(to.as_str(), &reply.build(body).unwrap());
        }
    }

    fn refuse(&self, call: &Header<'_>, (name, why): Refusal) {
        if !call.primary().flags().contains(Flags::NO_REPLY_EXPECTED) {
            let name = format!("org.freedesktop.DBus.Error.{name}");
            let reply = Message::error(call, name).sender(BUS);
            let to = call.sender().unwrap();
            self.send(to.as_str(), &reply.build(&(why,)).unwrap());
        }
    }

    /// "Message Bus Messages": what one can ask of the bus itself.
    fn call(&mut self, message: &Message, from: &str) {
        let header = message.header();
        if let Err(refusal) = self.ask(message, &header, from) {
            self.refuse(&header, refusal);
        }
    }

    fn ask(&mut self, message: &Message, header: &Header<'_>, from: &str) -> Result<(), Refusal> {
        let body = message.body();
        let wrong = |error: zbus::Error| ("InvalidArgs", error.to_string());
        let nobody = |name: &str| ("NameHasNoOwner", format!("Nobody is called {name}"));
        let interface = header.interface().map(|interface| interface.as_str());
        if let Some(other) = interface.filter(|interface| *interface != BUS) {
            return Err(("UnknownInterface", format!("There is no interface {other}")));
        }
        match header.member().map(|member| member.as_str()) {
            Some("RequestName") => {
                let (name, flags): (String, u32) = body.deserialize().map_err(wrong)?;
                let flags = RequestNameFlags::from_bits_truncate(flags);
                let reply = self.request(&name, from, flags);
                self.answer(header, &(reply as u32));
            }
            Some("ReleaseName") => {
                let name: String = body.deserialize().map_err(wrong)?;
                let reply = self.release(&name, from);
                self.answer(header, &(reply as u32));
            }
            Some("NameHasOwner") => {
                let name: String = body.deserialize().map_err(wrong)?;
                self.answer(header, &(name == BUS || self.owner(&name).is_some()));
            }
            Some("GetNameOwner") => {
                let name: String = body.deserialize().map_err(wrong)?;
                let own = (name == BUS).then(|| name.clone());
                let owner = own.or_else(|| self.owner(&name));
                self.answer(header, &owner.ok_or_else(|| nobody(&name))?);
            }
            Some("GetConnectionUnixProcessID") => {
                let name: String = body.deserialize().map_err(wrong)?;
                if name == BUS {
                    // It knows itself, too.
                    self.answer(header, &std::process::id());
                    return Ok(());
                }
                let owner = self.owner(&name).ok_or_else(|| nobody(&name))?;
                let who = sockopt::socket_peercred(&self.peers[&owner].stream).unwrap();
                self.answer(header, &(who.pid.as_raw_nonzero().get() as u32));
            }
            // The spec leaves out what a bus does not know. This one knows no pidfd, and no
            // security label.
            Some("GetConnectionCredentials") => {
                let name: String = body.deserialize().map_err(wrong)?;
                let owner = self.owner(&name).ok_or_else(|| nobody(&name))?;
                let who = sockopt::socket_peercred(&self.peers[&owner].stream).unwrap();
                let pid = who.pid.as_raw_nonzero().get() as u32;
                let credentials = HashMap::from([
                    ("ProcessID", zbus::Variant::from(pid)),
                    ("UnixUserID", zbus::Variant::from(who.uid.as_raw())),
                ]);
                self.answer(header, &credentials);
            }
            Some("AddMatch") => {
                let rule: String = body.deserialize().map_err(wrong)?;
                let rule = OwnedMatchRule::try_from(rule.as_str());
                let rule = rule.map_err(|error| ("MatchRuleInvalid", error.to_string()))?;
                self.peers.get_mut(from).unwrap().rules.push(rule);
                self.answer(header, &());
            }
            Some("RemoveMatch") => {
                let rule: String = body.deserialize().map_err(wrong)?;
                let rule = OwnedMatchRule::try_from(rule.as_str());
                let rule = rule.map_err(|error| ("MatchRuleInvalid", error.to_string()))?;
                let rules = &mut self.peers.get_mut(from).unwrap().rules;
                let at = rules.iter().position(|other| *other == rule);
                let gone = || ("MatchRuleNotFound", "There is no such rule".to_owned());
                rules.remove(at.ok_or_else(gone)?);
                self.answer(header, &());
            }
            Some("UpdateActivationEnvironment") => {
                let all: HashMap<String, String> = body.deserialize().map_err(wrong)?;
                self.environment.extend(all);
                self.answer(header, &());
            }
            member => {
                let why = format!("There is no method {}", member.unwrap_or_default());
                return Err(("UnknownMethod", why));
            }
        }
        Ok(())
    }

    fn request(&mut self, name: &str, from: &str, flags: RequestNameFlags) -> RequestNameReply {
        let line = self.names.entry(name.to_owned()).or_default();
        let place = line.iter().position(|(who, _)| who == from);
        if place == Some(0) {
            line[0].1 = flags;
            return RequestNameReply::AlreadyOwner;
        }
        let yields = line.first().is_none_or(|(_, theirs)| {
            theirs.contains(RequestNameFlags::ALLOW_REPLACEMENT)
                && flags.contains(RequestNameFlags::REPLACE_EXISTING)
        });
        if yields {
            line.retain(|(who, _)| who != from);
            let old = line.first().cloned();
            if let Some((_, theirs)) = &old
                && theirs.contains(RequestNameFlags::DO_NOT_QUEUE)
            {
                line.remove(0);
            }
            line.insert(0, (from.to_owned(), flags));
            let old = old.map(|(who, _)| who);
            self.pass(name, old.as_deref(), Some(from));
            return RequestNameReply::PrimaryOwner;
        }
        if flags.contains(RequestNameFlags::DO_NOT_QUEUE) {
            line.retain(|(who, _)| who != from);
            return RequestNameReply::Exists;
        }
        match place {
            Some(at) => line[at].1 = flags,
            None => line.push((from.to_owned(), flags)),
        }
        RequestNameReply::InQueue
    }

    fn release(&mut self, name: &str, from: &str) -> ReleaseNameReply {
        let Some(line) = self.names.get_mut(name) else {
            return ReleaseNameReply::NonExistent;
        };
        let Some(at) = line.iter().position(|(who, _)| who == from) else {
            return ReleaseNameReply::NotOwner;
        };
        line.remove(at);
        let next = line.first().map(|(who, _)| who.clone());
        if next.is_none() {
            self.names.remove(name);
        }
        if at == 0 {
            self.pass(name, Some(from), next.as_deref());
        }
        ReleaseNameReply::Released
    }

    /// A name has gone from one to another.
    fn pass(&self, name: &str, old: Option<&str>, new: Option<&str>) {
        if let Some(old) = old {
            self.tell(old, "NameLost", name);
        }
        self.changed(name, old.unwrap_or_default(), new.unwrap_or_default());
        if let Some(new) = new {
            self.tell(new, "NameAcquired", name);
        }
    }

    fn leave(&mut self, who: &str) {
        self.peers.remove(who);
        for name in self.names.keys().cloned().collect::<Vec<_>>() {
            self.release(&name, who);
        }
        self.changed(who, who, "");
        // Nobody will answer those that asked it something.
        let (lost, rest) = (self.asked.drain(..))
            .filter(|(caller, ..)| caller != who)
            .partition(|(_, _, asked)| asked == who);
        self.asked = rest;
        let lost: Vec<(String, u32, String)> = lost;
        for (caller, number, _) in lost {
            let name = "org.freedesktop.DBus.Error.NoReply";
            let number = number.try_into().unwrap();
            let error = Message::error_for_serial(caller.as_str(), number, name).sender(BUS);
            self.send(&caller, &error.build(&("It has gone",)).unwrap());
        }
    }
}

fn send(stream: &UnixStream, message: &Message) -> io::Result<()> {
    let (bytes, files) = (message.data().bytes(), message.data().fds());
    let files: Vec<_> = files.iter().map(|file| file.as_fd()).collect();
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(FILES))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !files.is_empty() {
        assert!(control.push(SendAncillaryMessage::ScmRights(&files)));
    }
    let sent = sendmsg(
        stream,
        &[IoSlice::new(bytes)],
        &mut control,
        SendFlags::NOSIGNAL,
    )?;
    (&*stream).write_all(&bytes[sent..])
}
