//! Pam's other office: the keyring's prompter. GNOME Keyring, gcr's SSH agent and GnuPG's
//! pinentry ask for a password through `org.gnome.keyring.SystemPrompter` on your bus,
//! which the bus would otherwise start gcr-prompter for. Here the password is ours to pass
//! on: nobody tells us whether it was right, and the caller writes what the slip is about.
//!
//! The protocol has no spec. This is what `gcr-system-prompter.c` does, in gcr 3 and 4:
//!
//! 1. The caller calls `BeginPrompting` with the path of its callback, and we answer that.
//!    Only then we call `PromptReady` on it with our half of the secret exchange: gcr's
//!    client drops one that comes before the answer.
//! 2. Each `PerformPrompt` is a question, with the properties of the prompt that changed.
//!    It is answered at once, and what you say comes as `PromptReady` again.
//! 3. `StopPrompting`, or its name leaving the bus, ends it. We answer with `PromptDone`.
//!
//! Only programs that we recognise may ask: see [`recognise`]. Nothing here is logged of
//! a password, nor kept outside of a [`Secret`].
//!
//! It takes the seat of a real terminal and the claim to your bus to make a
//! [`Prompter`], so nothing nested or headless can have one, nor can a test.

mod exchange;

use crate::{
    boom::program,
    clerk::{Access, Asker, Form, Kind, News, Office, Request, Turn, Who},
    files::parent_of,
    guard::Secret,
    ticks,
};
use anyhow::Result;
use defenestrate_world::clerk::plain;
use exchange::Exchange;
use smithay::{backend::session::libseat::LibSeatSession, reexports::calloop::channel};
use std::{
    collections::{HashMap, HashSet},
    fs,
    future::poll_fn,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    task::Poll,
    thread::{self, sleep},
    time::{Duration, Instant},
};
use zbus::{
    Connection, Message, MessageStream, OwnedObjectPath, OwnedVariant, Variant,
    connection::Builder,
    export::futures_core::Stream,
    fdo::{self, DBusProxy, RequestNameFlags, RequestNameReply},
    message::Type,
    names::{BusName, UniqueName},
};

pub const NAME: &str = "org.gnome.keyring.SystemPrompter";
const PATH: &str = "/org/gnome/keyring/Prompter";
const INTERFACE: &str = "org.gnome.keyring.internal.Prompter";
const CALLBACK: &str = "org.gnome.keyring.internal.Prompter.Callback";
/// How many refused programs she tells you of, and how much of their names.
const TOLD_OF: usize = 3;
const NAME_SHOWN: usize = 60;
/// How soon a pinentry of the same gpg-agent has to ask after you gave one an answer, for it
/// to be the same question again.
const AGAIN: Duration = Duration::from_secs(10);
/// What gcr-prompter is called, which waits for nobody and leaves when it has nothing to ask.
const GCR_PROMPTER: &str = "gcr-prompter";

/// How often to begin again after the bus went, and how long to wait before that.
const RETRIES: u32 = 3;
const NAP: Duration = Duration::from_secs(1);

const LOST: &str =
    "Pam cannot ask for the keyring's passwords, so gcr-prompter does. The log says why";

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Who a caller is, once we know it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub asker: Asker,
    pub subject: Who,
    /// The one that started it, if that is worth saying.
    pub caller: Option<Who>,
    /// What links one of its slips to the next of another process: its file and its
    /// parent. pinentry is a process for each question.
    pub link: Option<(PathBuf, u32)>,
}

/// Who it is, or what it is called if we will not ask for it.
pub type Recognise = dyn Fn(u32) -> Result<Known, String> + Send + Sync;

/// The prompt's properties that we care about, as the caller has set them so far.
#[derive(Default)]
struct Properties {
    message: String,
    description: String,
    warning: String,
    password_new: bool,
    choice_label: String,
    choice_chosen: bool,
}

/// One caller's prompts, from `BeginPrompting` until the end.
struct Session {
    known: Known,
    exchange: Exchange,
    properties: Properties,
    /// The request that is asked now.
    asking: Option<u64>,
    /// The last that you gave an answer to.
    last: Option<u64>,
}

/// The caller's connection and its callback.
type Key = (String, String);

/// A question that waits for you.
struct Asked {
    key: Key,
    kind: Kind,
    /// The first time that a new one was typed.
    first: Option<Secret>,
}

struct Desk {
    news: channel::Sender<News>,
    recognise: Box<Recognise>,
    connection: Mutex<Option<Connection>>,
    sessions: Mutex<HashMap<Key, Session>>,
    requests: Mutex<HashMap<u64, Asked>>,
    /// Which request a try is for.
    tries: Mutex<HashMap<u64, u64>>,
    next: AtomicU64,
    /// The programs that were refused, which you have been told of.
    refused: Mutex<HashSet<String>>,
    /// The link of the last request that you gave an answer to, its number, and when.
    last_link: Mutex<Option<(Link, u64, Instant)>>,
}

/// A pinentry's file and its gpg-agent.
type Link = (PathBuf, u32);

pub struct Prompter(Arc<Desk>);

impl Prompter {
    /// The session is proof that this is one, and `bus` is yours, which it has a claim to.
    pub fn new(_: &LibSeatSession, bus: String, news: channel::Sender<News>) -> Result<Prompter> {
        Prompter::on(move || Builder::address(&*bus), Box::new(recognise), news)
    }

    fn on(
        bus: impl Fn() -> Builder<'static> + Send + 'static,
        recognise: Box<Recognise>,
        news: channel::Sender<News>,
    ) -> Result<Prompter> {
        let desk = Arc::new(Desk {
            news,
            recognise,
            connection: Mutex::default(),
            sessions: Mutex::default(),
            requests: Mutex::default(),
            tries: Mutex::default(),
            next: AtomicU64::new(1),
            refused: Mutex::default(),
            last_link: Mutex::default(),
        });
        let ours = desk.clone();
        thread::Builder::new()
            .name("prompter".into())
            .spawn(move || keep(bus, &ours))?;
        Ok(Prompter(desk))
    }
}

impl Office for Prompter {
    fn begin(&self, request: u64, try_: u64, _: &str) {
        let desk = &self.0;
        let mut requests = lock(&desk.requests);
        let Some(asked) = requests.get_mut(&request) else {
            // It went a moment ago, and there is word of that on its way.
            return;
        };
        asked.first = None;
        let asker = lock(&desk.sessions)
            .get(&asked.key)
            .map(|session| session.known.asker);
        let Some(asker) = asker else {
            return;
        };
        lock(&desk.tries).insert(try_, request);
        let secret = match asker {
            Asker::Keyring => "Password",
            _ => "Passphrase",
        };
        let turn = match asked.kind {
            Kind::Question => Turn::Confirms,
            Kind::Password => asks(secret),
            Kind::NewPassword => asks(&format!("New {}", secret.to_lowercase())),
        };
        desk.tell(News::Tried(try_, turn));
    }

    fn answer(&self, try_: u64, secret: Secret) {
        let desk = &self.0;
        let Some(request) = lock(&desk.tries).get(&try_).copied() else {
            return;
        };
        let mut requests = lock(&desk.requests);
        let Some(asked) = requests.get_mut(&request) else {
            return;
        };
        if asked.kind == Kind::NewPassword {
            match asked.first.take() {
                None => {
                    asked.first = Some(secret);
                    return desk.tell(News::Tried(try_, asks("The same again")));
                }
                Some(first) if !first.same(&secret) => {
                    desk.tell(News::Tried(
                        try_,
                        Turn::Says("The two are not the same".into()),
                    ));
                    return desk.tell(News::Tried(try_, Turn::Wrong));
                }
                Some(_) => {}
            }
        }
        let key = asked.key.clone();
        let given = (asked.kind != Kind::Question).then_some(secret);
        drop(requests);
        desk.reply(request, &key, Some(try_), given);
    }

    fn give_up(&self, try_: u64) {
        let desk = &self.0;
        if let Some(request) = lock(&desk.tries).remove(&try_)
            && let Some(asked) = lock(&desk.requests).get_mut(&request)
        {
            asked.first = None;
        }
    }

    fn refuse(&self, request: u64) {
        let desk = &self.0;
        let key = lock(&desk.requests)
            .get(&request)
            .map(|asked| asked.key.clone());
        if let Some(key) = key {
            desk.reply(request, &key, None, None);
        }
    }

    fn tick(&self, request: u64, ticked: bool) {
        let desk = &self.0;
        let key = lock(&desk.requests)
            .get(&request)
            .map(|asked| asked.key.clone());
        if let Some(key) = key
            && let Some(session) = lock(&desk.sessions).get_mut(&key)
        {
            session.properties.choice_chosen = ticked;
        }
    }
}

fn asks(says: &str) -> Turn {
    Turn::Asks {
        says: says.into(),
        hidden: true,
    }
}

impl Desk {
    fn tell(&self, news: News) {
        let _ = self.news.send(news);
    }

    /// Tell the caller what you said: yes with what you gave, or no with nothing. For a
    /// `try_` it says what came of that once the caller has it.
    fn reply(&self, request: u64, key: &Key, try_: Option<u64>, secret: Option<Secret>) {
        let yes = try_.is_some();
        let said = {
            let mut sessions = lock(&self.sessions);
            let Some(session) = sessions.get_mut(key) else {
                return;
            };
            if session.asking != Some(request) {
                return;
            }
            let mut properties = HashMap::new();
            if !session.properties.choice_label.is_empty() {
                properties.insert(
                    "choice-chosen",
                    Variant::from(session.properties.choice_chosen),
                );
            }
            if secret.is_some() {
                // We never say that a password is too weak: gnome-keyring would ask whether
                // you want none at all.
                properties.insert("password-strength", Variant::from(1i32));
            }
            let Some(exchange) = session.exchange.send(secret.as_ref()) else {
                tracing::warn!("the secret exchange would not take it");
                drop(sessions);
                if let Some(try_) = try_ {
                    self.tell(News::Tried(try_, Turn::Broken));
                }
                return;
            };
            session.asking = None;
            if yes {
                session.last = Some(request);
                if let Some(link) = &session.known.link {
                    *lock(&self.last_link) = Some((link.clone(), request, ticks::now()));
                }
            }
            let reply = if yes { "yes" } else { "no" };
            // gcr-prompter wraps each in a variant of its own, and gcr's client unwraps that,
            // though it sends its own without.
            let properties: HashMap<String, OwnedVariant> = properties
                .into_iter()
                .filter_map(|(name, value)| {
                    let wrapped = Variant::Variant(Box::new(value));
                    Some((name.to_owned(), wrapped.try_to_owned().ok()?))
                })
                .collect();
            (reply, properties, exchange)
        };
        drop(secret);
        lock(&self.requests).remove(&request);
        if let Some(try_) = try_ {
            lock(&self.tries).remove(&try_);
        }
        let Some(connection) = lock(&self.connection).clone() else {
            return;
        };
        let (to, path) = key.clone();
        let news = self.news.clone();
        let went = thread::Builder::new()
            .name("prompter-reply".into())
            .spawn(move || {
                let sent = zbus::block_on(connection.call_method(
                    Some(to.as_str()),
                    path.as_str(),
                    Some(CALLBACK),
                    "PromptReady",
                    &said,
                ));
                let turn = match sent {
                    Ok(_) => Turn::HandedOver,
                    Err(error) => {
                        tracing::warn!("the caller did not take it: {error}");
                        Turn::Broken
                    }
                };
                if let Some(try_) = try_ {
                    let _ = news.send(News::Tried(try_, turn));
                    let _ = news.send(News::Withdrawn(request));
                }
            });
        if let Err(error) = went {
            tracing::warn!("no thread to answer with: {error}");
        }
    }

    /// `BeginPrompting`, from a caller that we have to recognise first.
    async fn begin(
        &self,
        dbus: &DBusProxy<'_>,
        sender: &UniqueName<'_>,
        path: String,
    ) -> fdo::Result<()> {
        let key = (sender.to_string(), path);
        if lock(&self.sessions).contains_key(&key) {
            return Err(fdo::Error::Failed(
                "Already begun prompting for this prompt callback".into(),
            ));
        }
        let credentials = dbus
            .get_connection_credentials(BusName::Unique(sender.to_owned()))
            .await?;
        let known = match identify(&credentials, &*self.recognise) {
            Ok(known) => known,
            Err(name) => {
                tracing::warn!("refused to ask for a password for {name:?}");
                // Only a few, or anybody could have her say anything.
                let mut refused = lock(&self.refused);
                if refused.len() < TOLD_OF && refused.insert(name.clone()) {
                    let name = plain(&name, NAME_SHOWN);
                    self.tell(News::Says(format!(
                        "Pam will not ask for a password for {name}"
                    )));
                }
                return Err(fdo::Error::AccessDenied(format!("{name} may not ask here")));
            }
        };
        let exchange = Exchange::new().map_err(|error| fdo::Error::Failed(error.to_string()))?;
        tracing::info!("{:?} may ask for passwords", known.asker);
        lock(&self.sessions).insert(
            key,
            Session {
                known,
                exchange,
                properties: Properties::default(),
                asking: None,
                last: None,
            },
        );
        Ok(())
    }

    /// We are ready for its questions, once it has heard that it may ask.
    fn ready(&self, key: &Key) {
        let said = lock(&self.sessions)
            .get(key)
            .map(|session| session.exchange.begin());
        let (Some(said), Some(connection)) = (said, lock(&self.connection).clone()) else {
            return;
        };
        let (to, path) = key.clone();
        let body = ("", HashMap::<String, OwnedVariant>::new(), said);
        let sent = connection.call_method(
            Some(to.as_str()),
            path.as_str(),
            Some(CALLBACK),
            "PromptReady",
            &body,
        );
        if let Err(error) = zbus::block_on(sent) {
            tracing::info!("a caller went before it was ready: {error}");
            self.stop(key, false);
        }
    }

    /// `PerformPrompt`: a question for you.
    fn perform(
        &self,
        key: &Key,
        kind: &str,
        changed: HashMap<String, OwnedVariant>,
        exchange: &str,
    ) -> fdo::Result<()> {
        let mut sessions = lock(&self.sessions);
        let Some(session) = sessions.get_mut(key) else {
            return Err(fdo::Error::Failed(
                "Not begun prompting for this prompt callback".into(),
            ));
        };
        if session.asking.is_some() {
            return Err(fdo::Error::Failed(
                "Already performing a prompt for this prompt callback".into(),
            ));
        }
        if !session.exchange.receive(exchange) {
            return Err(fdo::Error::InvalidArgs(
                "Invalid secret exchange received".into(),
            ));
        }
        let kind = match kind {
            "confirm" => Kind::Question,
            "password" if take(&changed, "password-new", session.properties.password_new) => {
                Kind::NewPassword
            }
            "password" => Kind::Password,
            _ => return Err(fdo::Error::InvalidArgs("Invalid type argument".into())),
        };
        let properties = &mut session.properties;
        properties.password_new = kind == Kind::NewPassword;
        for (name, field) in [
            ("message", &mut properties.message),
            ("description", &mut properties.description),
            ("warning", &mut properties.warning),
            ("choice-label", &mut properties.choice_label),
        ] {
            if let Some(value) = changed.get(name) {
                *field = text(value);
            }
        }
        properties.choice_chosen = take(&changed, "choice-chosen", properties.choice_chosen);
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        session.asking = Some(id);
        let mut words = properties.message.trim().to_owned();
        if !words.is_empty() && !words.ends_with(['.', '?', '!', ':']) {
            words.push('.');
        }
        let description = properties.description.trim();
        if !description.is_empty() {
            words = format!("{words} {description}").trim().to_owned();
        }
        let choice = (!properties.choice_label.is_empty())
            .then(|| (properties.choice_label.clone(), properties.choice_chosen));
        let follows = session.last.or_else(|| {
            let link = session.known.link.as_ref()?;
            // GnuPG asks again at once, while anybody could ask later.
            let last = lock(&self.last_link);
            last.as_ref()
                .filter(|(theirs, _, when)| theirs == link && ticks::since(*when) < AGAIN)
                .map(|(_, id, _)| *id)
        });
        let request = Request {
            id,
            form: Form::Access(Access {
                asker: session.known.asker,
                kind,
                words,
                warning: properties.warning.clone(),
                choice,
                follows,
            }),
            subject: Some(session.known.subject.clone()),
            caller: session.known.caller.clone(),
        };
        drop(sessions);
        lock(&self.requests).insert(
            id,
            Asked {
                key: key.clone(),
                kind,
                first: None,
            },
        );
        self.tell(News::Asks(request));
        Ok(())
    }

    /// The caller has had enough, or has gone. Only one that is still there hears that we are
    /// done.
    fn stop(&self, key: &Key, tell: bool) {
        let Some(session) = lock(&self.sessions).remove(key) else {
            return;
        };
        if let Some(id) = session.asking {
            if let Some(asked) = lock(&self.requests).remove(&id) {
                drop(asked);
            }
            lock(&self.tries).retain(|_, request| *request != id);
            self.tell(News::Withdrawn(id));
        }
        if !tell {
            return;
        }
        let Some(connection) = lock(&self.connection).clone() else {
            return;
        };
        let (to, path) = key.clone();
        let _ = thread::Builder::new()
            .name("prompter-done".into())
            .spawn(move || {
                let sent = connection.call_method(
                    Some(to.as_str()),
                    path.as_str(),
                    Some(CALLBACK),
                    "PromptDone",
                    &(),
                );
                let _ = zbus::block_on(sent);
            });
    }

    /// All of a caller that has left the bus.
    fn gone(&self, name: &str) {
        let keys: Vec<Key> = lock(&self.sessions)
            .keys()
            .filter(|(who, _)| who == name)
            .cloned()
            .collect();
        for key in keys {
            self.stop(&key, false);
        }
    }

    fn forget(&self) {
        let keys: Vec<Key> = lock(&self.sessions).keys().cloned().collect();
        for key in keys {
            self.stop(&key, false);
        }
        self.tell(News::Forgotten);
    }
}

fn text(value: &OwnedVariant) -> String {
    match &**value {
        Variant::Str(text) => text.to_string(),
        _ => String::new(),
    }
}

fn take(changed: &HashMap<String, OwnedVariant>, name: &str, otherwise: bool) -> bool {
    match changed.get(name).map(|value| &**value) {
        Some(Variant::Bool(yes)) => *yes,
        _ => otherwise,
    }
}

/// Be the prompter for as long as we run.
fn keep(bus: impl Fn() -> Builder<'static>, desk: &Arc<Desk>) {
    let mut left = RETRIES;
    loop {
        let mut worked = false;
        let over = zbus::block_on(serve(&bus, desk, &mut worked));
        *lock(&desk.connection) = None;
        desk.forget();
        match over {
            Ok(()) => tracing::warn!("your bus is gone"),
            Err(error) => tracing::warn!("no prompter for the keyring: {error}"),
        }
        if worked {
            left = RETRIES;
        }
        if left == 0 {
            return desk.tell(News::Closed(LOST));
        }
        left -= 1;
        sleep(NAP);
    }
}

/// Until the bus goes. It `worked` once we had the name.
async fn serve(
    bus: &impl Fn() -> Builder<'static>,
    desk: &Arc<Desk>,
    worked: &mut bool,
) -> zbus::Result<()> {
    let connection = bus().build().await?;
    let dbus = DBusProxy::new(&connection).await?;
    // First, so that we miss nothing.
    let mut owners = dbus.receive_name_owner_changed().await?;
    let mut calls = MessageStream::from(&connection);
    *lock(&desk.connection) = Some(connection.clone());
    // Nobody may take it from us, and we wait in line for whoever has it.
    match dbus
        .request_name(NAME.try_into()?, RequestNameFlags::empty())
        .await?
    {
        RequestNameReply::InQueue => {
            let holder = holder(&dbus).await;
            tracing::info!(
                "{} asks for the keyring's passwords, and we are next",
                holder.as_deref().unwrap_or("somebody")
            );
            if let Some(holder) = holder.filter(|holder| holder != GCR_PROMPTER) {
                let holder = plain(&holder, NAME_SHOWN);
                desk.tell(News::Says(format!(
                    "{holder} asks for the keyring's passwords here, so Pam has nothing to do for it"
                )));
            }
        }
        _ => {
            tracing::info!("we ask for the keyring's passwords");
            *worked = true;
        }
    }
    let unique = connection.unique_name().map(ToString::to_string);
    loop {
        enum Heard {
            Call(Message),
            Owner(String, Option<String>, Option<String>),
            Gone,
        }
        let heard = poll_fn(|cx| {
            if let Poll::Ready(change) = Pin::new(&mut owners).poll_next(cx) {
                return Poll::Ready(match change {
                    None => Heard::Gone,
                    Some(change) => match change.args() {
                        Ok(args) => Heard::Owner(
                            args.name().to_string(),
                            args.old_owner().as_ref().map(ToString::to_string),
                            args.new_owner().as_ref().map(ToString::to_string),
                        ),
                        Err(_) => Heard::Owner(String::new(), None, None),
                    },
                });
            }
            Pin::new(&mut calls)
                .poll_next(cx)
                .map(|message| match message {
                    Some(Ok(message)) => Heard::Call(message),
                    Some(Err(error)) => {
                        tracing::warn!("a message from the bus: {error}");
                        Heard::Owner(String::new(), None, None)
                    }
                    None => Heard::Gone,
                })
        })
        .await;
        match heard {
            Heard::Gone => return Ok(()),
            Heard::Owner(name, _, new) if name == NAME => {
                if new.is_some() && new == unique {
                    tracing::info!("we ask for the keyring's passwords now");
                    *worked = true;
                }
            }
            // A caller that has gone.
            Heard::Owner(name, Some(_), None) if name.starts_with(':') => desk.gone(&name),
            Heard::Owner(..) => {}
            Heard::Call(message) => answer(&connection, &dbus, desk, &message).await?,
        }
    }
}

/// The program that has the name, by its file.
async fn holder(dbus: &DBusProxy<'_>) -> Option<String> {
    let owner = dbus.get_name_owner(NAME.try_into().ok()?).await.ok()?;
    let credentials = dbus
        .get_connection_credentials(BusName::Unique(owner.into_inner()))
        .await
        .ok()?;
    let exe = program(credentials.process_id()?)?;
    Some(file_name(&exe))
}

/// One call to us. Each is answered before we call back.
async fn answer(
    connection: &Connection,
    dbus: &DBusProxy<'_>,
    desk: &Arc<Desk>,
    message: &Message,
) -> zbus::Result<()> {
    let header = message.header();
    if header.message_type() != Type::MethodCall {
        return Ok(());
    }
    let (Some(sender), Some(path)) = (header.sender(), header.path()) else {
        return Ok(());
    };
    let to_us = path.as_str() == PATH
        && header
            .interface()
            .is_none_or(|interface| interface.as_str() == INTERFACE);
    if !to_us {
        // There is nothing else here, and there is no object server to say so.
        let error = fdo::Error::UnknownObject(format!("There is nothing at {}", path.as_str()));
        connection.reply_dbus_error(&header, error).await?;
        return Ok(());
    }
    let member = header
        .member()
        .map(|member| member.to_string())
        .unwrap_or_default();
    let body = message.body();
    let wrong = |error: zbus::Error| fdo::Error::InvalidArgs(error.to_string());
    let sender = sender.to_owned();
    let (result, then): (fdo::Result<()>, Option<Key>) = match member.as_str() {
        "BeginPrompting" => match body.deserialize::<OwnedObjectPath>() {
            Ok(callback) => {
                let key = (sender.to_string(), callback.to_string());
                let begun = desk.begin(dbus, &sender, callback.to_string()).await;
                let then = begun.is_ok().then_some(key);
                (begun, then)
            }
            Err(error) => (Err(wrong(error)), None),
        },
        "PerformPrompt" => {
            type Perform = (
                OwnedObjectPath,
                String,
                HashMap<String, OwnedVariant>,
                String,
            );
            match body.deserialize::<Perform>() {
                Ok((callback, kind, changed, exchange)) => {
                    let key = (sender.to_string(), callback.to_string());
                    (desk.perform(&key, &kind, changed, &exchange), None)
                }
                Err(error) => (Err(wrong(error)), None),
            }
        }
        "StopPrompting" => match body.deserialize::<OwnedObjectPath>() {
            Ok(callback) => {
                let key = (sender.to_string(), callback.to_string());
                desk.stop(&key, true);
                (Ok(()), None)
            }
            Err(error) => (Err(wrong(error)), None),
        },
        _ => (
            Err(fdo::Error::UnknownMethod(format!(
                "There is no method {member}"
            ))),
            None,
        ),
    };
    match result {
        Ok(()) => connection.reply(&header, &()).await?,
        Err(error) => connection.reply_dbus_error(&header, error).await?,
    };
    if let Some(key) = then {
        let desk = desk.clone();
        thread::Builder::new()
            .name("prompter-ready".into())
            .spawn(move || desk.ready(&key))?;
    }
    Ok(())
}

/// Who a caller is, by its process. With a pidfd it cannot have been another one with the
/// same number meanwhile.
fn identify(
    credentials: &fdo::ConnectionCredentials,
    recognise: &Recognise,
) -> Result<Known, String> {
    let unknown = || "something unknown".to_owned();
    let Some(fd) = credentials.process_fd() else {
        return recognise(credentials.process_id().ok_or_else(unknown)?);
    };
    let pid = pid_of(fd.as_raw_fd()).ok_or_else(unknown)?;
    let known = recognise(pid)?;
    if pid_of(fd.as_raw_fd()) != Some(pid) {
        return Err("something that went away".into());
    }
    Ok(known)
}

/// The process that a pidfd of ours stands for, while it runs.
fn pid_of(fd: i32) -> Option<u32> {
    let info = fs::read_to_string(format!("/proc/self/fdinfo/{fd}")).ok()?;
    let line = info.lines().find_map(|line| line.strip_prefix("Pid:"))?;
    line.trim()
        .parse::<i64>()
        .ok()
        .and_then(|pid| u32::try_from(pid).ok())
        .filter(|pid| *pid > 0)
}

/// What a program is called, with NixOS's wrapper undone.
fn file_name(exe: &Path) -> String {
    let name = exe
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = name.strip_suffix(" (deleted)").unwrap_or(&name);
    let inner = name
        .strip_prefix('.')
        .and_then(|name| name.strip_suffix("-wrapped"));
    inner.unwrap_or(name).to_owned()
}

/// Whether nobody but root could have put the file there, or changed it.
fn installed(exe: &Path) -> bool {
    let root = |path: &Path| {
        fs::metadata(path).is_ok_and(|about| about.uid() == 0 && about.mode() & 0o022 == 0)
    };
    root(exe) && exe.parent().is_some_and(root)
}

/// The programs that may ask: gnome-keyring, gcr's SSH agent, and pinentry for GnuPG when
/// gpg-agent started it. Each must be a file that only root could have put there. That keeps
/// apps and copies of them off Pam's clipboard, but nothing that runs as you: it could start
/// pinentry with words of its own. That is why her form says only what we know.
pub fn recognise(pid: u32) -> Result<Known, String> {
    let exe = program(pid).ok_or_else(|| "something that hides its name".to_owned())?;
    let name = file_name(&exe);
    if !installed(&exe) {
        return Err(format!("{name}, which is not installed"));
    }
    let subject = Who::Process(pid);
    let simple = |asker| {
        Ok(Known {
            asker,
            subject: subject.clone(),
            caller: None,
            link: None,
        })
    };
    match name.as_str() {
        "gnome-keyring-daemon" => simple(Asker::Keyring),
        "gcr-ssh-agent" => simple(Asker::SshAgent),
        "pinentry-gnome3" => {
            let parent = parent_of(pid).filter(|parent| {
                program(*parent)
                    .is_some_and(|exe| file_name(&exe) == "gpg-agent" && installed(&exe))
            });
            let Some(parent) = parent else {
                return Err(format!("{name}, which gpg-agent did not start"));
            };
            Ok(Known {
                asker: Asker::Gnupg,
                subject,
                caller: Some(Who::Process(parent)),
                link: Some((exe, parent)),
            })
        }
        _ => Err(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::fake::Fake as Bus;
    use smithay::reexports::calloop::EventLoop;
    use std::{collections::VecDeque, sync::mpsc, time::Instant};
    use zbus::{ObjectPath, interface};

    /// Only for when something is broken.
    const SOON: Duration = Duration::from_secs(30);
    const CALLBACK_PATH: &str = "/org/gnome/keyring/Prompt/p0";

    #[derive(Debug)]
    enum Called {
        Ready(String, HashMap<String, OwnedVariant>, String),
        Done,
    }

    /// What gcr's client has on the bus for the prompter to call.
    struct Callback(mpsc::Sender<Called>);

    #[interface(name = "org.gnome.keyring.internal.Prompter.Callback")]
    impl Callback {
        fn prompt_ready(
            &self,
            reply: String,
            properties: HashMap<String, OwnedVariant>,
            exchange: String,
        ) {
            let _ = self.0.send(Called::Ready(reply, properties, exchange));
        }

        fn prompt_done(&self) {
            let _ = self.0.send(Called::Done);
        }
    }

    /// One that asks, as `gcr-system-prompt.c` does.
    struct Client {
        connection: Connection,
        called: mpsc::Receiver<Called>,
        exchange: Exchange,
    }

    impl Client {
        fn new(address: &str) -> Client {
            let (tell, called) = mpsc::channel();
            let connection = zbus::block_on(async {
                let builder = Builder::address(address);
                builder
                    .serve_at(CALLBACK_PATH, Callback(tell))
                    .build()
                    .await
            })
            .unwrap();
            Client {
                connection,
                called,
                exchange: Exchange::new().unwrap(),
            }
        }

        /// What comes of a call: nothing, or the name of an error.
        fn call<B>(&self, method: &str, body: &B) -> Option<String>
        where
            B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType,
        {
            let called =
                self.connection
                    .call_method(Some(NAME), PATH, Some(INTERFACE), method, body);
            // Its name, without what it says.
            let error = zbus::block_on(called).err()?.to_string();
            Some(error.split(':').next().unwrap_or_default().to_owned())
        }

        fn path() -> ObjectPath<'static> {
            ObjectPath::try_from(CALLBACK_PATH).unwrap()
        }

        fn called(&self) -> Called {
            self.called
                .recv_timeout(SOON)
                .expect("the prompter never calls")
        }

        fn ready(&mut self) -> (String, HashMap<String, OwnedVariant>, String) {
            match self.called() {
                Called::Ready(reply, properties, exchange) => (reply, properties, exchange),
                other => panic!("{other:?}"),
            }
        }

        /// Begin, and be ready.
        fn begin(&mut self) {
            assert_eq!(self.call("BeginPrompting", &(Client::path(),)), None);
            let (reply, _, exchange) = self.ready();
            assert_eq!(reply, "");
            assert!(self.exchange.receive(&exchange));
        }

        fn perform(&mut self, kind: &str, properties: &[(&str, Variant<'_>)]) -> Option<String> {
            let properties: HashMap<&str, Variant<'_>> = properties
                .iter()
                .map(|(name, value)| (*name, value.clone()))
                .collect();
            let exchange = self.exchange.send(None).unwrap();
            self.call(
                "PerformPrompt",
                &(Client::path(), kind, properties, exchange),
            )
        }

        /// What you gave, if anything, and what it says besides.
        fn given(&mut self) -> (String, Option<String>, HashMap<String, OwnedVariant>) {
            let (reply, properties, exchange) = self.ready();
            let secret = self.exchange.open(&exchange);
            let secret =
                secret.map(|secret| String::from_utf8(secret.bytes().unwrap().to_vec()).unwrap());
            (reply, secret, properties)
        }
    }

    struct Test {
        bus: Bus,
        office: Prompter,
        /// Who is recognised, or nobody.
        known: Arc<Mutex<Option<Asker>>>,
        events: EventLoop<'static, VecDeque<News>>,
        news: VecDeque<News>,
        tries: u64,
    }

    impl Test {
        fn new() -> Test {
            Test::on(Bus::start())
        }

        fn on(bus: Bus) -> Test {
            let known = Arc::new(Mutex::new(Some(Asker::Keyring)));
            let theirs = known.clone();
            let recognise = move |pid| match *lock(&theirs) {
                Some(asker) => Ok(Known {
                    asker,
                    subject: Who::Process(pid),
                    caller: None,
                    link: None,
                }),
                None => Err("stranger".to_owned()),
            };
            let (news, inbox) = channel::channel();
            let events = EventLoop::try_new().unwrap();
            events
                .handle()
                .insert_source(inbox, |event, _, all: &mut VecDeque<News>| {
                    if let channel::Event::Msg(news) = event {
                        all.push_back(news);
                    }
                })
                .unwrap();
            let address = bus.address.clone();
            let office = Prompter::on(
                move || Builder::address(&*address),
                Box::new(recognise),
                news,
            )
            .unwrap();
            let test = Test {
                bus,
                office,
                known,
                events,
                news: VecDeque::new(),
                tries: 0,
            };
            test.owns_the_name();
            test
        }

        fn owns_the_name(&self) {
            let client = Client::new(&self.bus.address);
            let dbus = zbus::block_on(DBusProxy::new(&client.connection)).unwrap();
            let end = Instant::now() + SOON;
            loop {
                let owner = zbus::block_on(dbus.get_name_owner(NAME.try_into().unwrap()));
                if owner.is_ok_and(|owner| Some(owner.as_str()) == self.ours().as_deref()) {
                    return;
                }
                assert!(Instant::now() < end, "it never has the name");
                sleep(Duration::from_millis(10));
            }
        }

        fn ours(&self) -> Option<String> {
            let connection = lock(&self.office.0.connection).clone()?;
            connection.unique_name().map(ToString::to_string)
        }

        fn client(&self) -> Client {
            Client::new(&self.bus.address)
        }

        fn next(&mut self) -> News {
            let end = Instant::now() + SOON;
            while self.news.is_empty() {
                assert!(Instant::now() < end, "it never says anything");
                let nap = Duration::from_millis(20);
                self.events.dispatch(nap, &mut self.news).unwrap();
            }
            self.news.pop_front().unwrap()
        }

        fn asked(&mut self) -> (u64, Access) {
            match self.next() {
                News::Asks(Request {
                    id,
                    form: Form::Access(access),
                    ..
                }) => (id, access),
                other => panic!("{other:?}"),
            }
        }

        /// Begin a try of this request, and hear what it asks.
        fn try_(&mut self, request: u64) -> (u64, Turn) {
            self.tries += 1;
            self.office.begin(request, self.tries, "");
            match self.next() {
                News::Tried(try_, turn) => {
                    assert_eq!(try_, self.tries);
                    (try_, turn)
                }
                other => panic!("{other:?}"),
            }
        }

        fn turn(&mut self, try_: u64) -> Turn {
            match self.next() {
                News::Tried(number, turn) if number == try_ => turn,
                other => panic!("{other:?}"),
            }
        }
    }

    fn secret(text: &str) -> Secret {
        Secret::filled(text.len(), |room| {
            room.copy_from_slice(text.as_bytes());
            Some(text.len())
        })
        .unwrap()
        .unwrap()
    }

    fn asks(says: &str) -> Turn {
        super::asks(says)
    }

    fn unlock() -> Vec<(&'static str, Variant<'static>)> {
        vec![
            ("title", Variant::from("Unlock Keyring")),
            ("message", Variant::from("Authentication required")),
            (
                "description",
                Variant::from(
                    "An application wants access to the keyring “login”, but it is locked",
                ),
            ),
            (
                "choice-label",
                Variant::from("Automatically unlock this keyring whenever I’m logged in"),
            ),
            ("choice-chosen", Variant::from(false)),
            ("password-new", Variant::from(false)),
            ("continue-label", Variant::from("Unlock")),
        ]
    }

    /// What gcr's client makes of one: it unwraps it first.
    fn property<'a>(
        properties: &'a HashMap<String, OwnedVariant>,
        name: &str,
    ) -> Option<&'a Variant<'static>> {
        match properties.get(name).map(|value| &**value) {
            Some(Variant::Variant(inner)) => Some(&**inner),
            Some(other) => panic!("{name} is not wrapped: {other:?}"),
            None => None,
        }
    }

    fn flag(properties: &HashMap<String, OwnedVariant>, name: &str) -> Option<bool> {
        match property(properties, name) {
            Some(Variant::Bool(yes)) => Some(*yes),
            _ => None,
        }
    }

    #[test]
    fn a_password_goes_across_and_a_wrong_one_is_asked_again() {
        let mut test = Test::new();
        let mut client = test.client();
        client.begin();
        assert_eq!(client.perform("password", &unlock()), None);
        let (first, access) = test.asked();
        assert_eq!(access.asker, Asker::Keyring);
        assert_eq!(access.kind, Kind::Password);
        assert_eq!(
            access.words,
            "Authentication required. An application wants access to the keyring “login”, but it is locked"
        );
        assert!(
            !access.words.contains("Unlock Keyring"),
            "a title is what it calls itself"
        );
        assert_eq!(
            access.choice,
            Some((
                "Automatically unlock this keyring whenever I’m logged in".into(),
                false
            ))
        );
        assert_eq!(access.follows, None);
        let (try_, turn) = test.try_(first);
        assert_eq!(turn, asks("Password"));
        test.office.tick(first, true);
        test.office.answer(try_, secret("hunter2"));
        let (reply, given, properties) = client.given();
        assert_eq!((reply.as_str(), given.as_deref()), ("yes", Some("hunter2")));
        assert_eq!(flag(&properties, "choice-chosen"), Some(true));
        assert!(matches!(
            property(&properties, "password-strength"),
            Some(Variant::I32(1))
        ));
        assert_eq!(test.turn(try_), Turn::HandedOver);
        assert!(matches!(test.next(), News::Withdrawn(id) if id == first));

        // It was wrong, says gnome-keyring, and asks again on the same session.
        let warning = [(
            "warning",
            Variant::from("The unlock password was incorrect"),
        )];
        assert_eq!(client.perform("password", &warning), None);
        let (second, access) = test.asked();
        assert_eq!(access.follows, Some(first));
        assert_eq!(access.warning, "The unlock password was incorrect");
        assert!(
            access.words.starts_with("Authentication required."),
            "what it said before stays"
        );
        assert_eq!(access.choice.map(|(_, ticked)| ticked), Some(true));
        let (try_, _) = test.try_(second);
        test.office.answer(try_, secret("hunter3"));
        assert_eq!(client.given().1.as_deref(), Some("hunter3"));
        assert_eq!(test.turn(try_), Turn::HandedOver);

        assert_eq!(client.call("StopPrompting", &(Client::path(),)), None);
        assert!(matches!(client.called(), Called::Done));
    }

    #[test]
    fn a_new_password_is_typed_twice() {
        let mut test = Test::new();
        let mut client = test.client();
        client.begin();
        let new = [
            ("password-new", Variant::from(true)),
            ("message", Variant::from("Choose password for new keyring")),
        ];
        assert_eq!(client.perform("password", &new), None);
        let (id, access) = test.asked();
        assert_eq!(access.kind, Kind::NewPassword);
        let (try_, turn) = test.try_(id);
        assert_eq!(turn, asks("New password"));
        test.office.answer(try_, secret("one"));
        assert_eq!(test.turn(try_), asks("The same again"));
        test.office.answer(try_, secret("two"));
        assert_eq!(
            test.turn(try_),
            Turn::Says("The two are not the same".into())
        );
        assert_eq!(test.turn(try_), Turn::Wrong);
        assert!(
            client.called.try_recv().is_err(),
            "nothing went to the keyring"
        );

        let (try_, _) = test.try_(id);
        test.office.answer(try_, secret("both"));
        assert_eq!(test.turn(try_), asks("The same again"));
        // Half of one that you put away is forgotten.
        test.office.give_up(try_);
        let (try_, turn) = test.try_(id);
        assert_eq!(turn, asks("New password"));
        test.office.answer(try_, secret("both"));
        test.turn(try_);
        test.office.answer(try_, secret("both"));
        assert_eq!(client.given().1.as_deref(), Some("both"));
        assert_eq!(test.turn(try_), Turn::HandedOver);
    }

    #[test]
    fn a_question_and_a_refusal() {
        let mut test = Test::new();
        let mut client = test.client();
        client.begin();
        let question = [("message", Variant::from("Store passwords unencrypted?"))];
        assert_eq!(client.perform("confirm", &question), None);
        let (id, access) = test.asked();
        assert_eq!(access.kind, Kind::Question);
        let (try_, turn) = test.try_(id);
        assert_eq!(turn, Turn::Confirms);
        // A yes has nothing typed in it.
        test.office.answer(try_, Secret::new().unwrap());
        let (reply, given, properties) = client.given();
        assert_eq!((reply.as_str(), given), ("yes", None));
        assert!(!properties.contains_key("password-strength"));
        assert_eq!(test.turn(try_), Turn::HandedOver);
        assert!(matches!(test.next(), News::Withdrawn(gone) if gone == id));

        assert_eq!(client.perform("password", &unlock()), None);
        let (id, _) = test.asked();
        test.office.refuse(id);
        let (reply, given, _) = client.given();
        assert_eq!((reply.as_str(), given), ("no", None));
    }

    #[test]
    fn a_caller_that_gives_up_or_goes() {
        let mut test = Test::new();
        let mut client = test.client();
        client.begin();
        client.perform("password", &unlock());
        let (id, _) = test.asked();
        let (try_, _) = test.try_(id);
        assert_eq!(client.call("StopPrompting", &(Client::path(),)), None);
        assert!(matches!(test.next(), News::Withdrawn(gone) if gone == id));
        assert!(matches!(client.called(), Called::Done));
        // What you type after that goes nowhere.
        test.office.answer(try_, secret("hunter2"));
        assert!(
            client
                .called
                .recv_timeout(Duration::from_millis(200))
                .is_err()
        );

        let mut other = test.client();
        other.begin();
        other.perform("password", &unlock());
        let (id, _) = test.asked();
        zbus::block_on(other.connection.close()).unwrap();
        assert!(matches!(test.next(), News::Withdrawn(gone) if gone == id));
    }

    #[test]
    fn a_stranger_may_not_ask() {
        let mut test = Test::new();
        *lock(&test.known) = None;
        let client = test.client();
        let denied = Some("org.freedesktop.DBus.Error.AccessDenied".to_owned());
        assert_eq!(client.call("BeginPrompting", &(Client::path(),)), denied);
        assert_eq!(
            test.next(),
            News::Says("Pam will not ask for a password for stranger".into())
        );
        // You hear of it once.
        assert_eq!(client.call("BeginPrompting", &(Client::path(),)), denied);
        assert_eq!(
            client.call(
                "PerformPrompt",
                &(
                    Client::path(),
                    "password",
                    HashMap::<&str, Variant<'_>>::new(),
                    ""
                )
            ),
            Some("org.freedesktop.DBus.Error.Failed".into())
        );
        assert!(client.called.try_recv().is_err());
        sleep(Duration::from_millis(100));
        test.events
            .dispatch(Duration::ZERO, &mut test.news)
            .unwrap();
        assert!(test.news.is_empty(), "{:?}", test.news);
    }

    #[test]
    fn nobody_else_may_answer_for_a_caller() {
        let mut test = Test::new();
        let mut client = test.client();
        client.begin();
        let mut stranger = test.client();
        // Its own exchange, on somebody else's callback.
        stranger.exchange.receive(&Exchange::new().unwrap().begin());
        let failed = Some("org.freedesktop.DBus.Error.Failed".to_owned());
        assert_eq!(stranger.perform("password", &unlock()), failed);
        assert_eq!(stranger.call("StopPrompting", &(Client::path(),)), None);
        // That stopped nothing of the other.
        assert_eq!(client.perform("password", &unlock()), None);
        test.asked();
        // One at a time.
        assert_eq!(client.perform("password", &unlock()), failed);
        assert!(client.called.try_recv().is_err());
        let invalid = Some("org.freedesktop.DBus.Error.InvalidArgs".to_owned());
        let mut bad = test.client();
        bad.begin();
        let body = (
            Client::path(),
            "password",
            HashMap::<&str, Variant<'_>>::new(),
            "nonsense",
        );
        assert_eq!(bad.call("PerformPrompt", &body), invalid);
        let body = (
            Client::path(),
            "dance",
            HashMap::<&str, Variant<'_>>::new(),
            bad.exchange.send(None).unwrap(),
        );
        assert_eq!(bad.call("PerformPrompt", &body), invalid);
    }

    #[test]
    fn it_waits_for_the_name() {
        let bus = Bus::start();
        let holder = Client::new(&bus.address);
        let dbus = zbus::block_on(DBusProxy::new(&holder.connection)).unwrap();
        let flags = RequestNameFlags::empty();
        zbus::block_on(dbus.request_name(NAME.try_into().unwrap(), flags)).unwrap();
        let address = bus.address.clone();
        let known = |pid| {
            Ok(Known {
                asker: Asker::Keyring,
                subject: Who::Process(pid),
                caller: None,
                link: None,
            })
        };
        let (news, inbox) = channel::channel();
        let mut events: EventLoop<'static, VecDeque<News>> = EventLoop::try_new().unwrap();
        events
            .handle()
            .insert_source(inbox, |event, _, all: &mut VecDeque<News>| {
                if let channel::Event::Msg(news) = event {
                    all.push_back(news);
                }
            })
            .unwrap();
        let office =
            Prompter::on(move || Builder::address(&*address), Box::new(known), news).unwrap();
        let mut heard = VecDeque::new();
        let end = Instant::now() + SOON;
        while heard.is_empty() {
            assert!(Instant::now() < end, "it never says so");
            events
                .dispatch(Duration::from_millis(20), &mut heard)
                .unwrap();
        }
        let News::Says(says) = heard.pop_front().unwrap() else {
            panic!("{heard:?}");
        };
        assert!(
            says.ends_with(
                "asks for the keyring's passwords here, so Pam has nothing to do for it"
            ),
            "{says}"
        );
        // Once it lets go, it is ours.
        zbus::block_on(dbus.release_name(NAME.try_into().unwrap())).unwrap();
        let test = Test {
            bus,
            office,
            known: Arc::new(Mutex::new(None)),
            events,
            news: heard,
            tries: 0,
        };
        test.owns_the_name();
        drop(holder);
    }

    /// gcr's own client, as pinentry for GnuPG is one: what we rely on of it. It asks for a
    /// passphrase, a new one, and a yes, and has to get back exactly what was given, which
    /// also proves the exchange against libgcrypt's.
    #[test]
    fn pinentry_gets_what_you_give() {
        const PINENTRY: &str = "pinentry-gnome3";
        let paths = std::env::var_os("PATH").unwrap_or_default();
        let found = std::env::split_paths(&paths)
            .map(|dir| dir.join(PINENTRY))
            .find(|it| it.is_file());
        let Some(program) = found else {
            let must = std::env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_some();
            assert!(!must, "there is no {PINENTRY}");
            eprintln!("skipped: there is no {PINENTRY}");
            return;
        };
        use std::io::{BufRead, BufReader, Write};
        use std::process::{Command, Stdio};
        let mut test = Test::new();
        *lock(&test.known) = Some(Asker::Gnupg);
        let home = tempfile::tempdir().unwrap();
        let mut pinentry = Command::new(program)
            .env_clear()
            .env("DBUS_SESSION_BUS_ADDRESS", &test.bus.address)
            .env("HOME", home.path())
            .env("LANG", "C.UTF-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut to = pinentry.stdin.take().unwrap();
        let mut from = BufReader::new(pinentry.stdout.take().unwrap());
        // Without the status lines, such as `S PIN_REPEATED`.
        let mut line = || loop {
            let mut line = String::new();
            from.read_line(&mut line).unwrap();
            if !line.starts_with("S ") {
                return line.trim_end().to_owned();
            }
        };
        // Once it has looked for a prompter, which makes no slip.
        assert!(line().starts_with("OK"), "it does not greet us");
        for (command, words, kind, given, said) in [
            (
                "GETPIN",
                "Which key",
                Kind::Password,
                "correct horse ünï",
                "D correct horse ünï",
            ),
            (
                "GETPIN",
                "A new one",
                Kind::NewPassword,
                "staple",
                "D staple",
            ),
            ("CONFIRM", "Do you mean it?", Kind::Question, "", "OK"),
        ] {
            writeln!(to, "SETDESC {words}").unwrap();
            assert_eq!(line(), "OK");
            if kind == Kind::NewPassword {
                writeln!(to, "SETREPEAT").unwrap();
                assert_eq!(line(), "OK");
            }
            writeln!(to, "{command}").unwrap();
            let (id, access) = test.asked();
            // With its own prompt in front, such as "PIN:".
            assert_eq!(access.kind, kind);
            assert!(access.words.ends_with(words), "{}", access.words);
            let (try_, _) = test.try_(id);
            test.office.answer(try_, secret(given));
            if kind == Kind::NewPassword {
                assert_eq!(test.turn(try_), asks("The same again"));
                test.office.answer(try_, secret(given));
            }
            assert_eq!(test.turn(try_), Turn::HandedOver);
            assert_eq!(line(), said);
            if said != "OK" {
                assert_eq!(line(), "OK");
            }
            // It has closed its prompt by now.
            assert_eq!(test.next(), News::Withdrawn(id));
        }
        writeln!(to, "BYE").unwrap();
        assert!(pinentry.wait().unwrap().success());
    }
}
