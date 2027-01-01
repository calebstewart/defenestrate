//! Pam's office: a polkit agent. polkit tells us who wants what, and its own helper, which
//! runs as root, asks PAM and tells polkit what came of it. So nothing here can allow
//! anything: it only carries questions to you, and your answers back.
//!
//! This is the only code that does so. It takes the seat of a real terminal to make a
//! [`Polkit`], so nothing nested or headless can have one, nor can a test.
//!
//! polkit has one agent for a session, and forgets it when it starts again. The helper
//! listens on a socket since polkit 127. Before that it was a program that runs as root
//! for anybody, which we leave alone: see `--agent` for another agent.

use crate::{
    clerk::{News, Office, Request, Turn, Who},
    guard::{Secret, locale},
};
use anyhow::{Result, bail};
use smithay::{backend::session::libseat::LibSeatSession, reexports::calloop::channel};
use std::{
    collections::HashMap,
    env,
    ffi::CStr,
    future::poll_fn,
    io::{BufRead, BufReader, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    task::{Poll, Waker},
    thread::{self, sleep},
    time::Duration,
};
use zbus::{
    Connection, DBusError, OwnedObjectPath, OwnedVariant, Proxy, Variant,
    connection::Builder,
    export::futures_core::Stream,
    fdo::{self, DBusProxy},
    interface,
    message::Header,
    names::BusName,
};

const NAME: &str = "org.freedesktop.PolicyKit1";
const PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const AUTHORITY: &str = "org.freedesktop.PolicyKit1.Authority";
/// Where polkit finds us on our connection.
const AGENT: &str = "/org/freedesktop/PolicyKit1/AuthenticationAgent";
const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";

/// Where its helper listens.
const HELPER: &str = "/run/polkit/agent-helper.socket";

/// How often to begin again after the bus went, and how long to wait before that.
const RETRIES: u32 = 3;
const NAP: Duration = Duration::from_secs(1);

const TAKEN: &str = "Another program asks for your password here, so Pam has nothing to do";
const LOST: &str = "Pam cannot ask for your password, so whatever takes it fails. The log says why";

/// What the requests and the tries have in common.
struct Desk {
    helper: PathBuf,
    news: channel::Sender<News>,
    requests: Mutex<HashMap<u64, Waiting>>,
    /// Tries that are under way. One has no stream until the helper listens.
    tries: Mutex<HashMap<u64, Option<UnixStream>>>,
    next: AtomicU64,
}

/// polkit waits for this one.
struct Waiting {
    cookie: String,
    end: Arc<End>,
}

/// What came of a request, for whoever waits for it.
#[derive(Default)]
struct End(Mutex<(Option<bool>, Option<Waker>)>);

impl End {
    fn is(&self, signed: bool) {
        let mut end = lock(&self.0);
        end.0.get_or_insert(signed);
        if let Some(waker) = end.1.take() {
            waker.wake();
        }
    }

    async fn wait(&self) -> bool {
        poll_fn(|cx| {
            let mut end = lock(&self.0);
            match end.0 {
                Some(signed) => Poll::Ready(signed),
                None => {
                    end.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Polkit(Arc<Desk>);

impl Polkit {
    /// The session is proof that this is one.
    pub fn new(_: &LibSeatSession, news: channel::Sender<News>) -> Result<Polkit> {
        if !Path::new(HELPER).exists() {
            bail!("polkit has no {HELPER}, which takes version 127; name an agent with --agent");
        }
        Polkit::on(Builder::system, HELPER.into(), news)
    }

    fn on(
        bus: impl Fn() -> Builder<'static> + Send + 'static,
        helper: PathBuf,
        news: channel::Sender<News>,
    ) -> Result<Polkit> {
        let desk = Arc::new(Desk {
            helper,
            news,
            requests: Mutex::default(),
            tries: Mutex::default(),
            next: AtomicU64::new(1),
        });
        let ours = desk.clone();
        thread::Builder::new()
            .name("polkit".into())
            .spawn(move || keep(bus, &ours))?;
        Ok(Polkit(desk))
    }
}

impl Office for Polkit {
    fn begin(&self, request: u64, try_: u64, signer: &str) {
        let desk = self.0.clone();
        let cookie = lock(&desk.requests)
            .get(&request)
            .map(|waiting| waiting.cookie.clone());
        let Some(cookie) = cookie else {
            // It went a moment ago, and there is word of that on its way.
            return;
        };
        let signer = signer.to_owned();
        lock(&desk.tries).insert(try_, None);
        let started = thread::Builder::new()
            .name("polkit-try".into())
            .spawn(move || desk.carry(request, try_, &signer, &cookie));
        if let Err(error) = started {
            tracing::warn!("polkit's helper: {error}");
            self.0.over(try_, Turn::Broken);
        }
    }

    fn answer(&self, try_: u64, secret: Secret) {
        let mut tries = lock(&self.0.tries);
        let Some(Some(stream)) = tries.get_mut(&try_) else {
            return;
        };
        let Some(bytes) = secret.bytes() else {
            return;
        };
        // In two parts, so that there is no copy of it that nobody wipes. This is far less
        // than a socket has room for, so nobody waits.
        let sent = stream
            .write_all(bytes)
            .and_then(|()| stream.write_all(b"\n"));
        if let Err(error) = sent {
            // Whoever reads from it sees that, too.
            tracing::warn!("polkit's helper does not listen: {error}");
        }
    }

    fn give_up(&self, try_: u64) {
        if let Some(Some(stream)) = lock(&self.0.tries).remove(&try_) {
            // PAM hears of that as if you had hung up.
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    fn refuse(&self, request: u64) {
        if let Some(waiting) = lock(&self.0.requests).remove(&request) {
            waiting.end.is(false);
        }
    }
}

impl Desk {
    fn tell(&self, news: News) {
        let _ = self.news.send(news);
    }

    /// This try is done, if it still was under way.
    fn over(&self, try_: u64, turn: Turn) {
        if lock(&self.tries).remove(&try_).is_some() {
            self.tell(News::Tried(try_, turn));
        }
    }

    /// Carry questions from polkit's helper until it has made up its mind.
    fn carry(&self, request: u64, try_: u64, signer: &str, cookie: &str) {
        let turn = match self.ask(try_, signer, cookie) {
            Ok(Some(true)) => {
                tracing::info!("signed by {signer}");
                if let Some(waiting) = lock(&self.requests).remove(&request) {
                    waiting.end.is(true);
                }
                Turn::Right
            }
            Ok(Some(false)) => Turn::Wrong,
            Ok(None) => {
                let wanted = lock(&self.tries).contains_key(&try_);
                if wanted {
                    tracing::warn!("polkit's helper hung up");
                }
                Turn::Broken
            }
            Err(error) => {
                tracing::warn!("polkit's helper: {error}");
                Turn::Broken
            }
        };
        let signed = turn == Turn::Right;
        self.over(try_, turn);
        if signed {
            self.tell(News::Withdrawn(request));
        }
    }

    /// Whether the helper says that this was right, if it says anything.
    fn ask(&self, try_: u64, signer: &str, cookie: &str) -> std::io::Result<Option<bool>> {
        let mut stream = UnixStream::connect(&self.helper)?;
        let reader = BufReader::new(stream.try_clone()?);
        // Neither is a secret: the cookie is no good to anybody but root and us.
        stream.write_all(format!("{signer}\n{cookie}\n").as_bytes())?;
        match lock(&self.tries).get_mut(&try_) {
            Some(ours) => *ours = Some(stream),
            // You have put it away already.
            None => return Ok(None),
        }
        for line in reader.split(b'\n') {
            let line = line?;
            let line = String::from_utf8_lossy(&line);
            let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
            let asks = |hidden| Turn::Asks {
                says: unescaped(rest),
                hidden,
            };
            let turn = match word {
                "SUCCESS" => return Ok(Some(true)),
                "FAILURE" => return Ok(Some(false)),
                "PAM_PROMPT_ECHO_OFF" => asks(true),
                "PAM_PROMPT_ECHO_ON" => asks(false),
                "PAM_ERROR_MSG" | "PAM_TEXT_INFO" => Turn::Says(unescaped(rest)),
                _ => {
                    tracing::warn!("polkit's helper says something that we do not know");
                    continue;
                }
            };
            self.tell(News::Tried(try_, turn));
        }
        Ok(None)
    }

    /// polkit does not wait for any of them any more.
    fn forget(&self) {
        let all = std::mem::take(&mut *lock(&self.requests));
        for waiting in all.values() {
            waiting.end.is(false);
        }
        self.tell(News::Forgotten);
    }
}

/// What GLib made of a text so that it fits on a line: `\n` and the like, and all that is
/// not ASCII as `\303\244`.
fn unescaped(text: &str) -> String {
    let mut bytes = text.bytes().peekable();
    let mut out = Vec::with_capacity(text.len());
    while let Some(byte) = bytes.next() {
        if byte != b'\\' {
            out.push(byte);
            continue;
        }
        match bytes.next() {
            Some(digit @ b'0'..=b'7') => {
                let mut value = u32::from(digit - b'0');
                for _ in 0..2 {
                    let Some(next) = bytes.next_if(|byte| matches!(byte, b'0'..=b'7')) else {
                        break;
                    };
                    value = value * 8 + u32::from(next - b'0');
                }
                out.push(value as u8);
            }
            Some(b'n' | b'r' | b't' | b'v' | b'f' | b'b') => out.push(b' '),
            Some(other) => out.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What we are on the bus.
struct Agent(Arc<Desk>);

/// How polkit wants to hear why not.
#[derive(Debug, DBusError)]
#[zbus(prefix = "org.freedesktop.PolicyKit1.Error")]
enum Refusal {
    #[zbus(error)]
    ZBus(zbus::Error),
    Cancelled(String),
    Failed(String),
}

type Identity = (String, HashMap<String, OwnedVariant>);

/// Only polkit may ask for anything. The bus is set up to see to that, too.
async fn is_polkit(connection: &Connection, header: &Header<'_>) -> Result<(), Refusal> {
    let bus = DBusProxy::new(connection).await?;
    let name = BusName::try_from(NAME)?;
    let owner = bus.get_name_owner(name).await.map_err(zbus::Error::from)?;
    if header.sender().is_some_and(|sender| *sender == *owner) {
        return Ok(());
    }
    tracing::warn!("somebody else than polkit calls: {:?}", header.sender());
    Err(Refusal::Failed("You are not polkit".into()))
}

#[interface(name = "org.freedesktop.PolicyKit1.AuthenticationAgent")]
impl Agent {
    /// This answers once you have signed, or will not.
    #[allow(clippy::too_many_arguments)]
    async fn begin_authentication(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        action_id: String,
        message: String,
        _icon_name: String,
        details: HashMap<String, String>,
        cookie: String,
        identities: Vec<Identity>,
    ) -> Result<(), Refusal> {
        is_polkit(connection, &header).await?;
        let signers = signers(&identities);
        if signers.is_empty() {
            return Err(Refusal::Failed("Nobody here could sign".into()));
        }
        tracing::info!("polkit wants a signature for {action_id:?}");
        let process = |which| details.get(which)?.parse().ok().map(Who::Process);
        let desk = &self.0;
        let id = desk.next.fetch_add(1, Ordering::Relaxed);
        let end = Arc::new(End::default());
        let waiting = Waiting {
            cookie,
            end: end.clone(),
        };
        lock(&desk.requests).insert(id, waiting);
        desk.tell(News::Asks(Request {
            id,
            message,
            action: action_id,
            subject: process("polkit.subject-pid"),
            caller: process("polkit.caller-pid"),
            signers,
        }));
        if end.wait().await {
            Ok(())
        } else {
            Err(Refusal::Cancelled("Not signed".into()))
        }
    }

    async fn cancel_authentication(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        cookie: String,
    ) -> Result<(), Refusal> {
        is_polkit(connection, &header).await?;
        let gone: Vec<(u64, Waiting)> = lock(&self.0.requests)
            .extract_if(|_, waiting| waiting.cookie == cookie)
            .collect();
        for (id, waiting) in gone {
            waiting.end.is(false);
            self.0.tell(News::Withdrawn(id));
        }
        Ok(())
    }
}

/// Their login names, and yours first.
fn signers(identities: &[Identity]) -> Vec<String> {
    let users = identities.iter().filter(|(kind, _)| kind == "unix-user");
    let users = users.filter_map(|(_, about)| u32::try_from(about.get("uid")?).ok());
    let mut users: Vec<u32> = users.collect();
    let us = rustix::process::getuid().as_raw();
    // The rest stay in polkit's order.
    users.sort_by_key(|uid| *uid != us);
    users.dedup();
    users.into_iter().filter_map(login_name).collect()
}

fn login_name(uid: u32) -> Option<String> {
    let mut room = vec![0; 16 * 1024];
    // SAFETY: all of it is ours and as long as we say, and it is zero where it is not
    // filled in.
    unsafe {
        let mut user: libc::passwd = std::mem::zeroed();
        let mut found = std::ptr::null_mut();
        let size = room.len();
        let failed = libc::getpwuid_r(uid, &mut user, room.as_mut_ptr(), size, &mut found);
        if failed != 0 || found.is_null() {
            return None;
        }
        let name = CStr::from_ptr(user.pw_name).to_str().ok()?;
        Some(name.to_owned())
    }
}

/// Be the agent for as long as we run.
fn keep(bus: impl Fn() -> Builder<'static>, desk: &Arc<Desk>) {
    let mut left = RETRIES;
    loop {
        let mut registered = false;
        let over = zbus::block_on(serve(&bus, desk, &mut registered));
        desk.forget();
        match over {
            Ok(()) => tracing::warn!("the system bus is gone"),
            Err(zbus::Error::FDO(error)) if matches!(*error, fdo::Error::ServiceUnknown(_)) => {
                // Then nobody will ever want a signature, and nobody misses Pam.
                tracing::info!("there is no polkit here: {error}");
                return;
            }
            Err(error) => tracing::warn!("no polkit agent: {error}"),
        }
        if registered {
            // It worked until now, maybe for days.
            left = RETRIES;
        }
        if left == 0 {
            return desk.tell(News::Closed(LOST));
        }
        left -= 1;
        sleep(NAP);
    }
}

/// The number that logind has for our session.
async fn session(connection: &Connection) -> zbus::Result<String> {
    if let Ok(id) = env::var("XDG_SESSION_ID") {
        return Ok(id);
    }
    let logind = Proxy::new(connection, LOGIND, LOGIND_PATH, MANAGER).await?;
    let us = std::process::id();
    let path: OwnedObjectPath = logind.call("GetSessionByPID", &(us,)).await?;
    let session = Proxy::new(connection, LOGIND, path, SESSION).await?;
    session.get_property("Id").await
}

/// Until the bus goes. It `worked` once we were polkit's agent.
async fn serve(
    bus: &impl Fn() -> Builder<'static>,
    desk: &Arc<Desk>,
    worked: &mut bool,
) -> zbus::Result<()> {
    let agent = Agent(desk.clone());
    let connection = bus().serve_at(AGENT, agent).build().await?;
    let session = session(&connection).await?;
    let authority = Proxy::new(&connection, NAME, PATH, AUTHORITY).await?;
    // First, so that we miss nothing.
    let mut owners = authority.receive_owner_changed().await?;
    let mut changes = authority.receive_signal("Changed").await?;
    let mut told = false;
    // The polkit that we are the agent of.
    let mut registered: Option<String> = None;
    let mut due = true;
    loop {
        if std::mem::take(&mut due) && registered.is_none() {
            registered = register(&connection, &session).await?;
            *worked |= registered.is_some();
            if registered.is_none() && !std::mem::replace(&mut told, true) {
                desk.tell(News::Closed(TAKEN));
            }
        }
        enum Heard {
            Owner(Option<String>),
            Changed,
            Gone,
        }
        let heard = poll_fn(|cx| {
            if let Poll::Ready(owner) = Pin::new(&mut owners).poll_next(cx) {
                return Poll::Ready(owner.map_or(Heard::Gone, |owner| {
                    Heard::Owner(owner.map(|name| name.to_string()))
                }));
            }
            let change = Pin::new(&mut changes).poll_next(cx);
            change.map(|change| change.map_or(Heard::Gone, |_| Heard::Changed))
        })
        .await;
        match heard {
            Heard::Gone => return Ok(()),
            Heard::Changed => due = true,
            // The bus had to start it for us.
            Heard::Owner(owner) if owner.is_some() && owner == registered => {}
            Heard::Owner(owner) => {
                // It starts with nothing that the last one knew.
                let there = owner.is_some();
                tracing::info!(there, "polkit started or stopped");
                registered = None;
                due = there;
                desk.forget();
            }
        }
    }
}

/// Which polkit took us, or none if our session has an agent already.
async fn register(connection: &Connection, session: &str) -> zbus::Result<Option<String>> {
    let about = HashMap::from([("session-id", Variant::from(session))]);
    let locale = locale();
    let body = (("unix-session", about), &*locale.to_string_lossy(), AGENT);
    let method = "RegisterAuthenticationAgent";
    match connection
        .call_method(Some(NAME), PATH, Some(AUTHORITY), method, &body)
        .await
    {
        Ok(reply) => {
            tracing::info!("polkit asks us for signatures, for session {session}");
            let header = reply.header();
            Ok(Some(
                header.sender().map(ToString::to_string).unwrap_or_default(),
            ))
        }
        // It has no better name for that.
        Err(zbus::Error::MethodError(_, Some(why), _)) if why.contains("already exists") => {
            tracing::warn!("polkit asks somebody else: {why}");
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::Bus;
    use smithay::reexports::calloop::EventLoop;
    use std::{
        collections::VecDeque,
        os::unix::net::UnixListener,
        sync::{atomic::AtomicBool, mpsc},
        time::Instant,
    };

    /// What polkit was told.
    #[derive(Default)]
    struct Book {
        registered: Vec<(String, String, String)>,
        taken: bool,
    }

    /// The second is whether it has an agent.
    struct Fake(Arc<Mutex<Book>>, AtomicBool);

    #[derive(Debug, DBusError)]
    #[zbus(prefix = "org.freedesktop.PolicyKit1.Error")]
    enum No {
        #[zbus(error)]
        ZBus(zbus::Error),
        Failed(String),
    }

    #[interface(name = "org.freedesktop.PolicyKit1.Authority")]
    impl Fake {
        fn register_authentication_agent(
            &self,
            #[zbus(header)] header: Header<'_>,
            subject: Identity,
            locale: String,
            path: String,
        ) -> Result<(), No> {
            let mut book = lock(&self.0);
            if book.taken || self.1.swap(true, Ordering::Relaxed) {
                let why = "An authentication agent already exists for the given subject";
                return Err(No::Failed(why.into()));
            }
            let id = String::try_from(subject.1["session-id"].try_clone().unwrap()).unwrap();
            assert!(!locale.is_empty());
            let sender = header.sender().unwrap().to_string();
            book.registered
                .push((sender, format!("{} {id}", subject.0), path));
            Ok(())
        }

        #[zbus(signal)]
        async fn changed(emitter: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;
    }

    struct Logind;

    #[interface(name = "org.freedesktop.login1.Manager")]
    impl Logind {
        #[zbus(name = "GetSessionByPID")]
        fn get_session_by_pid(&self, _pid: u32) -> OwnedObjectPath {
            OwnedObjectPath::try_from("/session").unwrap()
        }
    }

    struct Ours;

    #[interface(name = "org.freedesktop.login1.Session")]
    impl Ours {
        #[zbus(property)]
        fn id(&self) -> String {
            env::var("XDG_SESSION_ID").unwrap_or("c7".into())
        }
    }

    struct Test {
        bus: Bus,
        _logind: Connection,
        theirs: Option<Connection>,
        book: Arc<Mutex<Book>>,
        /// Those who connect to the helper.
        helper: UnixListener,
        office: Polkit,
        events: EventLoop<'static, VecDeque<News>>,
        news: VecDeque<News>,
        _tmp: tempfile::TempDir,
    }

    fn polkit(address: &str, book: &Arc<Mutex<Book>>) -> Connection {
        let fake = Fake(book.clone(), AtomicBool::default());
        zbus::block_on(async {
            let builder = Builder::address(address).serve_at(PATH, fake);
            builder.name(NAME).build().await
        })
        .unwrap()
    }

    impl Test {
        /// None where there is no dbus-daemon.
        fn new(taken: bool) -> Option<Test> {
            let bus = match Bus::start() {
                Ok(bus) => bus,
                Err(_) if env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_none() => return None,
                Err(error) => panic!("{error:#}"),
            };
            let tmp = tempfile::tempdir().unwrap();
            let socket = tmp.path().join("helper");
            let helper = UnixListener::bind(&socket).unwrap();
            let book = Arc::new(Mutex::new(Book {
                taken,
                ..Book::default()
            }));
            let address = bus.address.clone();
            let logind = zbus::block_on(async {
                let builder = Builder::address(&*address).serve_at(LOGIND_PATH, Logind);
                let builder = builder.serve_at("/session", Ours);
                builder.name(LOGIND).build().await
            });
            let theirs = polkit(&address, &book);
            let (news, inbox) = channel::channel();
            let events = EventLoop::try_new().unwrap();
            let handle: smithay::reexports::calloop::LoopHandle<VecDeque<News>> = events.handle();
            handle
                .insert_source(inbox, |event, _, all| {
                    if let channel::Event::Msg(news) = event {
                        all.push_back(news);
                    }
                })
                .unwrap();
            let office = Polkit::on(move || Builder::address(&*address), socket, news).unwrap();
            let mut test = Test {
                bus,
                _logind: logind.unwrap(),
                theirs: Some(theirs),
                book,
                helper,
                office,
                events,
                news: VecDeque::new(),
                _tmp: tmp,
            };
            if !taken {
                test.registered(1);
            }
            Some(test)
        }

        fn listen(&mut self) {
            let nap = Duration::from_millis(20);
            self.events.dispatch(nap, &mut self.news).unwrap();
        }

        /// Wait until it has registered this often.
        fn registered(&mut self, times: usize) {
            let end = Instant::now() + Duration::from_secs(10);
            while lock(&self.book).registered.len() < times {
                assert!(Instant::now() < end, "it never registers");
                self.listen();
            }
        }

        fn next(&mut self) -> News {
            let end = Instant::now() + Duration::from_secs(10);
            while self.news.is_empty() {
                assert!(Instant::now() < end, "it never says anything");
                self.listen();
            }
            self.news.pop_front().unwrap()
        }

        /// Call it, as polkit does or as somebody else would. What comes of it is the name
        /// of an error, if any.
        fn call<B>(
            &self,
            from: &Connection,
            method: &'static str,
            body: B,
        ) -> mpsc::Receiver<String>
        where
            B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType + Send + Sync + 'static,
        {
            let to = lock(&self.book).registered.last().unwrap().0.clone();
            let from = from.clone();
            let (tell, told) = mpsc::channel();
            thread::spawn(move || {
                let called = zbus::block_on(from.call_method(
                    Some(&*to),
                    AGENT,
                    Some("org.freedesktop.PolicyKit1.AuthenticationAgent"),
                    method,
                    &body,
                ));
                let _ = tell.send(match called {
                    Ok(_) => "fine".into(),
                    Err(zbus::Error::MethodError(name, ..)) => name.to_string(),
                    Err(error) => error.to_string(),
                });
            });
            told
        }

        fn begin(&self, from: &Connection, cookie: &str, users: &[u32]) -> mpsc::Receiver<String> {
            let users: Vec<_> = users
                .iter()
                .map(|uid| ("unix-user", HashMap::from([("uid", Variant::from(*uid))])))
                .map(|(kind, about)| {
                    let about = about.into_iter();
                    let about = about.map(|(key, value)| {
                        (key.to_owned(), OwnedVariant::try_from(value).unwrap())
                    });
                    (kind.to_owned(), about.collect::<HashMap<_, _>>())
                })
                .collect();
            let details = [("polkit.subject-pid", "12"), ("polkit.caller-pid", "x")];
            let details = details.map(|(key, value)| (key.to_owned(), value.to_owned()));
            let body = (
                "org.a.b".to_owned(),
                "Set the time".to_owned(),
                String::new(),
                HashMap::from(details),
                cookie.to_owned(),
                users,
            );
            self.call(from, "BeginAuthentication", body)
        }

        /// A request that has arrived.
        fn asked(&mut self, cookie: &str) -> (Request, mpsc::Receiver<String>) {
            let theirs = self.theirs.clone().unwrap();
            let us = rustix::process::getuid().as_raw();
            let answer = self.begin(&theirs, cookie, &[0, us]);
            match self.next() {
                News::Asks(request) => (request, answer),
                other => panic!("{other:?}"),
            }
        }

        fn helped(&self) -> Helped {
            let (stream, _) = self.helper.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            Helped(BufReader::new(stream))
        }
    }

    /// The helper's end of a try.
    struct Helped(BufReader<UnixStream>);

    impl Helped {
        fn hears(&mut self) -> String {
            let mut line = String::new();
            self.0.read_line(&mut line).unwrap();
            line.trim_end_matches('\n').to_owned()
        }

        fn says(&mut self, line: &str) {
            writeln!(self.0.get_mut(), "{line}").unwrap();
        }
    }

    const SOON: Duration = Duration::from_secs(10);

    fn secret(text: &str) -> Secret {
        let (theirs, ours) = rustix::pipe::pipe().unwrap();
        rustix::io::write(&ours, text.as_bytes()).unwrap();
        drop(ours);
        Secret::read(theirs).unwrap()
    }

    fn asks(says: &str, hidden: bool) -> Turn {
        Turn::Asks {
            says: says.into(),
            hidden,
        }
    }

    #[test]
    fn a_wrong_signature_and_then_the_right_one() {
        let Some(mut test) = Test::new(false) else {
            return;
        };
        let registered = lock(&test.book).registered[0].clone();
        let id = env::var("XDG_SESSION_ID").unwrap_or("c7".into());
        assert_eq!(registered.1, format!("unix-session {id}"));
        assert_eq!(registered.2, AGENT);

        let (request, answer) = test.asked("cookie-1");
        assert_eq!(request.message, "Set the time");
        assert_eq!(request.action, "org.a.b");
        assert_eq!(request.subject, Some(Who::Process(12)));
        assert_eq!(request.caller, None, "that is no number");
        let us = login_name(rustix::process::getuid().as_raw());
        assert_eq!(request.signers.first(), us.as_ref());

        // Each try is a call of its own to the helper, with the same cookie.
        for (try_, word, says) in [(5, "wrong", "FAILURE"), (6, "né\"", "SUCCESS")] {
            test.office.begin(request.id, try_, &request.signers[0]);
            let mut helper = test.helped();
            assert_eq!(helper.hears(), request.signers[0]);
            assert_eq!(helper.hears(), "cookie-1");
            helper.says("PAM_TEXT_INFO F\\303\\274r \\\"dich\\\"\\n");
            helper.says("PAM_PROMPT_ECHO_OFF Password: ");
            let said = Turn::Says("Für \"dich\" ".into());
            assert_eq!(test.next(), News::Tried(try_, said));
            assert_eq!(test.next(), News::Tried(try_, asks("Password: ", true)));
            test.office.answer(try_, secret(word));
            assert_eq!(helper.hears(), word);
            assert!(answer.try_recv().is_err(), "it has to wait");
            helper.says(says);
            let turn = match says {
                "SUCCESS" => Turn::Right,
                _ => Turn::Wrong,
            };
            assert_eq!(test.next(), News::Tried(try_, turn));
        }
        assert_eq!(test.next(), News::Withdrawn(request.id));
        assert_eq!(answer.recv_timeout(SOON).unwrap(), "fine");
    }

    /// polkit does not wait any more, so neither may the slip.
    #[test]
    fn put_away_just_as_it_was_right() {
        let Some(mut test) = Test::new(false) else {
            return;
        };
        let (request, answer) = test.asked("c");
        test.office.begin(request.id, 1, "root");
        let mut helper = test.helped();
        helper.hears();
        helper.hears();
        helper.says("PAM_PROMPT_ECHO_OFF One");
        assert_eq!(test.next(), News::Tried(1, asks("One", true)));
        // As if it had read that already.
        lock(&test.office.0.tries).remove(&1);
        helper.says("SUCCESS");
        assert_eq!(test.next(), News::Withdrawn(request.id));
        assert_eq!(answer.recv_timeout(SOON).unwrap(), "fine");
    }

    #[test]
    fn several_questions_and_a_helper_that_hangs_up() {
        let Some(mut test) = Test::new(false) else {
            return;
        };
        let (request, answer) = test.asked("c");
        test.office.begin(request.id, 1, "root");
        let mut helper = test.helped();
        assert_eq!(
            (helper.hears(), helper.hears()),
            ("root".into(), "c".into())
        );
        for (says, turn) in [
            ("PAM_PROMPT_ECHO_OFF One", asks("One", true)),
            ("PAM_PROMPT_ECHO_ON Two", asks("Two", false)),
        ] {
            helper.says(says);
            assert_eq!(test.next(), News::Tried(1, turn));
            test.office.answer(1, secret("x"));
            assert_eq!(helper.hears(), "x");
        }
        helper.says("PAM_ERROR_MSG No");
        assert_eq!(test.next(), News::Tried(1, Turn::Says("No".into())));
        drop(helper);
        assert_eq!(test.next(), News::Tried(1, Turn::Broken));
        // You put this one away, and hear no more of it.
        test.office.begin(request.id, 2, "root");
        let mut helper = test.helped();
        helper.hears();
        helper.says("PAM_PROMPT_ECHO_OFF One");
        assert_eq!(test.next(), News::Tried(2, asks("One", true)));
        test.office.give_up(2);
        assert_eq!(
            (helper.hears(), helper.hears()),
            ("c".into(), String::new())
        );
        test.office.refuse(request.id);
        let refused = answer.recv_timeout(SOON).unwrap();
        assert_eq!(refused, "org.freedesktop.PolicyKit1.Error.Cancelled");
        assert!(test.news.is_empty(), "{:?}", test.news);
    }

    #[test]
    fn polkit_changes_its_mind() {
        let Some(mut test) = Test::new(false) else {
            return;
        };
        let (first, one) = test.asked("one");
        let (_, two) = test.asked("two");
        let theirs = test.theirs.clone().unwrap();
        let called = test.call(&theirs, "CancelAuthentication", ("one".to_owned(),));
        assert_eq!(called.recv_timeout(SOON).unwrap(), "fine");
        assert_eq!(test.next(), News::Withdrawn(first.id));
        let cancelled = "org.freedesktop.PolicyKit1.Error.Cancelled";
        assert_eq!(one.recv_timeout(SOON).unwrap(), cancelled);
        assert!(two.try_recv().is_err());
    }

    #[test]
    fn nobody_else_may_ask() {
        let Some(mut test) = Test::new(false) else {
            return;
        };
        let address = test.bus.address.clone();
        let stranger = zbus::block_on(async { Builder::address(&*address).build().await });
        let stranger = stranger.unwrap();
        let (_, one) = test.asked("one");
        let failed = "org.freedesktop.PolicyKit1.Error.Failed";
        let called = test.begin(&stranger, "two", &[0]);
        assert_eq!(called.recv_timeout(SOON).unwrap(), failed);
        let called = test.call(&stranger, "CancelAuthentication", ("one".to_owned(),));
        assert_eq!(called.recv_timeout(SOON).unwrap(), failed);
        // Nor may polkit, if there is nobody to sign.
        let theirs = test.theirs.clone().unwrap();
        let called = test.begin(&theirs, "three", &[]);
        assert_eq!(called.recv_timeout(SOON).unwrap(), failed);
        test.listen();
        assert!(test.news.is_empty() && one.try_recv().is_err());
    }

    #[test]
    fn it_registers_again_when_polkit_starts_again() {
        let Some(mut test) = Test::new(false) else {
            return;
        };
        let (_, answer) = test.asked("one");
        let old = test.theirs.take().unwrap();
        zbus::block_on(old.close()).unwrap();
        assert_eq!(test.next(), News::Forgotten);
        drop(answer);
        test.theirs = Some(polkit(&test.bus.address, &test.book));
        test.registered(2);
        while !test.news.is_empty() {
            assert_eq!(test.next(), News::Forgotten);
        }
        test.asked("two");
    }

    #[test]
    fn it_waits_for_its_turn() {
        let Some(mut test) = Test::new(true) else {
            return;
        };
        assert_eq!(test.next(), News::Closed(TAKEN));
        let change = |test: &Test| {
            let theirs = test.theirs.clone().unwrap();
            zbus::block_on(async {
                let fake = theirs.object_server().interface::<_, Fake>(PATH).await;
                Fake::changed(fake.unwrap().signal_emitter()).await.unwrap();
            });
        };
        // Still somebody else, which is no news.
        change(&test);
        thread::sleep(Duration::from_millis(200));
        lock(&test.book).taken = false;
        change(&test);
        test.registered(1);
        test.listen();
        assert!(test.news.is_empty());
        test.asked("one");
    }

    #[test]
    fn what_glib_escapes_reads_as_before() {
        for (escaped, wanted) in [
            ("Password: ", "Password: "),
            (
                "Passwort f\\303\\274r \\\"a\\\\b\\\"",
                "Passwort für \"a\\b\"",
            ),
            ("one\\ntwo\\t", "one two "),
            ("\\0011\\7", "\u{1}1\u{7}"),
            ("\\", ""),
            ("\\377", "\u{fffd}"),
        ] {
            assert_eq!(unescaped(escaped), wanted);
        }
    }
}
