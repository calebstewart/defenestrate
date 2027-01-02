//! Pam from the front office. When something needs your password she holds out a
//! clipboard with a permission slip, and the password is your signature.
//!
//! Nothing here knows polkit, nor whether a signature is right: until somebody gives the
//! world an [`Office`], nobody ever asks. Those that mean it are `backend/tty/polkit.rs`,
//! for permission slips, and `backend/tty/prompter.rs`, for access requests: the keyring's
//! passwords, and those of keys. Neither can be made without a session of our own.
//!
//! What an access request says is Pam's. What its caller wrote goes on a note of its own,
//! clipped to it, and never on the form.
//!
//! While a slip is up every key is for that, and no app gets one. What you had before
//! you still have after: the focus stays where it is, and only the keyboard goes.

use crate::{
    app::{App, Id},
    boom::program,
    files::called,
    guard::{Entry, Secret},
    input::ReleaseKey,
    launcher::descends,
    render::{
        Contents,
        clerk::{
            Band, Board, COLUMNS, LINES, NOTE_COLUMNS, NOTE_LINES, Page, Stamp, THEIR_COLUMNS,
            THEIR_LINES, Theirs,
        },
    },
    sound::Noise,
    ticks,
};
use anyhow::{Result, anyhow};
use defenestrate_world::clerk::{Arm, STAMPED, Spot, plain, wrap};
use smithay::{
    input::keyboard::Keysym,
    reexports::calloop::{
        LoopHandle,
        channel::{self, Event},
    },
    utils::SERIAL_COUNTER,
};
use std::{
    collections::VecDeque,
    fs,
    time::{Duration, Instant},
};

pub const KEY_P: u32 = 25;
const KEY_ESC: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const KEY_TAB: u32 = 15;
const KEY_ENTER: u32 = 28;
const KEY_KEYPAD_ENTER: u32 = 96;
const KEY_UP: u32 = 103;
const KEY_PAGE_UP: u32 = 104;
const KEY_DOWN: u32 = 108;
const KEY_PAGE_DOWN: u32 = 109;
const KEY_DELETE: u32 = 111;

/// How many slips there may be. Any more are refused, so that nobody can bury you.
const MOST: usize = 8;
/// How many bytes an answer may have. One more, and polkit's helper takes the rest of it
/// for the next.
pub const LONGEST: usize = 510;
/// How long to say that somebody waits, and the same while you type in something.
const TOLD: Duration = Duration::from_secs(6);
const TOLD_LONGER: Duration = Duration::from_secs(10);
/// How long half a signature stays.
const KEPT: Duration = Duration::from_secs(20);
/// How dark the room is behind a slip.
const SHADE: f32 = 0.5;
/// How much anybody may write on one.
const SENTENCE: usize = 1500;
const NAME: usize = 60;

/// Who it is that asks for one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Who {
    Process(u32),
    /// A headless run may make somebody up.
    Called(String),
}

/// Something that needs your signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// No two of an office have the same.
    pub id: u64,
    pub form: Form,
    /// The process that wants it, and the one that asked on its behalf.
    pub subject: Option<Who>,
    pub caller: Option<Who>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Form {
    /// polkit's: the sentence of its policy, the action, and who may sign, by login name.
    /// You come first, if you are among them.
    Permission {
        message: String,
        action: String,
        signers: Vec<String>,
    },
    /// The keyring's prompter's.
    Access(Access),
}

/// A password that something of yours wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    pub asker: Asker,
    pub kind: Kind,
    /// What the caller says, and what it warns of. Its own words, which go on its note.
    pub words: String,
    pub warning: String,
    /// What the tick box says, in the caller's words, and whether it is ticked.
    pub choice: Option<(String, bool)>,
    /// The request of the same office that this one follows, such as the same question
    /// after a wrong answer.
    pub follows: Option<u64>,
}

/// Who it is that asks, as Pam knows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    Keyring,
    SshAgent,
    Gnupg,
}

impl Asker {
    fn name(self) -> &'static str {
        match self {
            Asker::Keyring => "The keyring",
            Asker::SshAgent => "The SSH agent",
            Asker::Gnupg => "GnuPG",
        }
    }

    fn short(self) -> &'static str {
        match self {
            Asker::Keyring => "gnome-keyring",
            Asker::SshAgent => "ssh",
            Asker::Gnupg => "gnupg",
        }
    }

    /// What the secret is called, and what it is of.
    fn secret(self) -> (&'static str, &'static str) {
        match self {
            Asker::Keyring => ("password", "the keyring"),
            Asker::SshAgent | Asker::Gnupg => ("passphrase", "the key"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Password,
    /// One to be, which you type twice.
    NewPassword,
    /// Yes or no.
    Question,
}

impl Access {
    /// What Pam has to say of it.
    fn sentence(&self) -> String {
        let (name, (secret, _)) = (self.asker.name(), self.asker.secret());
        let of = match self.asker {
            Asker::Keyring => "a",
            _ => "the",
        };
        let key = if self.asker == Asker::Keyring {
            ""
        } else {
            " of a key"
        };
        match self.kind {
            Kind::Password => format!("{name} wants {of} {secret}{key}"),
            Kind::NewPassword => format!("{name} wants a new {secret}, which you type twice"),
            Kind::Question => {
                format!("{name} asks you a question. Enter says yes, Delete says no")
            }
        }
    }

    fn kind_line(&self) -> String {
        let kind = match self.kind {
            Kind::Password => self.asker.secret().0,
            Kind::NewPassword => "new password",
            Kind::Question => "yes or no",
        };
        format!("{} · {kind}", self.asker.short())
    }
}

/// What comes of a try.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Turn {
    /// A question, whose answer may be seen or not.
    Asks {
        says: String,
        hidden: bool,
    },
    Says(String),
    Right,
    Wrong,
    /// Nobody could tell.
    Broken,
    /// It wants a yes or a no, and not something typed.
    Confirms,
    /// It has what you gave it. Whether that was right it may not know.
    HandedOver,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Asks(Request),
    /// Nobody waits for it any more. Also one that was signed, as you may have put it away
    /// before you could hear of that.
    Withdrawn(u64),
    /// Of the try with this number.
    Tried(u64, Turn),
    /// None of them counts any more.
    Forgotten,
    /// Nobody will ask from now on, and why, in a sentence.
    Closed(&'static str),
    /// Something you should know, in a sentence of the office's own.
    Says(String),
}

/// Who Pam works for. None of this waits: what comes of it arrives as [`News`].
pub trait Office {
    /// This signer is about to sign that request. What comes of it has the number `try_`.
    fn begin(&self, request: u64, try_: u64, signer: &str);
    fn answer(&self, try_: u64, secret: Secret);
    /// Nothing is to come of this try any more. The request goes on waiting.
    fn give_up(&self, try_: u64);
    fn refuse(&self, request: u64);
    /// You ticked the box of a request, or not.
    fn tick(&self, _request: u64, _ticked: bool) {}
}

/// One of the pile.
struct Slip {
    /// Whose it is.
    office: usize,
    request: Request,
    /// Who it is for, and who asked on their behalf.
    wanted_by: String,
    by_way_of: Option<String>,
    since: Instant,
    /// You have been told of it.
    told: bool,
    /// It comes up by itself: you have just asked for it at the clock or at a server.
    comes: bool,
}

/// A try that is under way.
struct Try {
    number: u64,
    /// What it wants to know, and whether nobody may see the answer.
    question: Option<(String, bool)>,
    /// It has an answer to think about.
    thinks: bool,
    /// It had one before.
    answered: bool,
    /// It wants a yes or a no.
    yes_no: bool,
}

/// The slip in front of you, which is the first of the pile.
struct Up {
    entry: Entry,
    trying: Option<Try>,
    /// Enter came before there was a question.
    eager: bool,
    /// What PAM said.
    notes: Vec<String>,
    /// How many characters there are on the line, of an answer that is given.
    given: usize,
    stamp: Option<(Stamp, Instant)>,
    signer: usize,
    part: usize,
    layout: Option<String>,
}

impl Up {
    fn approved(&self) -> bool {
        matches!(self.stamp, Some((Stamp::Approved | Stamp::HandedOver, _)))
    }
}

#[derive(Default)]
pub struct Clerk {
    offices: Vec<Box<dyn Office>>,
    /// The oldest first.
    pile: VecDeque<Slip>,
    up: Option<Up>,
    arm: Arm,
    spot: Option<Spot>,
    /// You want to see one, as soon as you have arrived.
    wanted: bool,
    /// What she leaves with.
    leaving: Option<(Page, usize, bool)>,
    tries: u64,
    /// For how many minutes the last picture said that the first has waited.
    waited: u64,
    /// What happened while you were out.
    untold: Option<&'static str>,
    /// The office and the request of the slip you gave away last, as long as nothing else
    /// happened since.
    just: Option<(usize, u64)>,
}

impl App {
    /// From now on Pam has an office to work for.
    pub fn open_office(
        &mut self,
        events: &LoopHandle<'static, App>,
        office: impl FnOnce(channel::Sender<News>) -> Result<Box<dyn Office>>,
    ) -> Result<()> {
        let (news, inbox) = channel::channel();
        let which = self.clerk.offices.len();
        let office = office(news)?;
        events
            .insert_source(inbox, move |event, _, app| {
                if let Event::Msg(news) = event {
                    app.office_news(which, news);
                }
            })
            .map_err(|e| anyhow!("event loop: {}", e.error))?;
        self.clerk.offices.push(office);
        Ok(())
    }
}

/// Who it is that asks.
impl App {
    /// What a process is called by its file, which it cannot choose as freely as its name.
    fn program_named(who: &Option<Who>) -> String {
        let pid = match who {
            Some(Who::Process(pid)) => *pid,
            Some(Who::Called(name)) => return plain(name, NAME),
            None => return "something unknown".into(),
        };
        let name = program(pid).and_then(|exe| {
            let name = exe.file_name()?.to_string_lossy().into_owned();
            let name = name.strip_suffix(" (deleted)").unwrap_or(&name);
            // NixOS has `.pkexec-wrapped` for what you know as `pkexec`.
            let inner = name.strip_prefix('.');
            let inner = inner.and_then(|name| name.strip_suffix("-wrapped"));
            Some(inner.unwrap_or(name).to_owned())
        });
        // That of another user's we may not know, but what they call it. One that you started
        // could be lying, whoever it runs as by now.
        let name = name.or_else(|| {
            let [started, runs] = users_of(pid)?;
            let us = rustix::process::getuid().as_raw();
            if started != us && runs != us {
                fs::read_to_string(format!("/proc/{pid}/comm")).ok()
            } else {
                (runs == 0).then(|| "something that runs as root".into())
            }
        });
        let name = plain(&name.unwrap_or_default(), NAME);
        if name.is_empty() {
            "something that hides its name".into()
        } else {
            name
        }
    }

    /// The window that a process belongs to.
    fn window_of(&self, pid: u32) -> Option<Id> {
        let windows = self.windows.iter();
        let mut own = windows.filter_map(|window| Some((window.id, window.pid?)));
        let us = std::process::id();
        own.find(|(_, own)| *own != us && descends(pid, *own))
            .map(|(id, _)| id)
    }

    /// The program that wants it, and its window.
    fn wanted_by(&self, who: &Option<Who>) -> String {
        let name = App::program_named(who);
        let window = match who {
            Some(Who::Process(pid)) => self.window_of(*pid),
            _ => None,
        };
        let Some(window) = window.and_then(|id| self.window(id)) else {
            return name;
        };
        // Not its title, which it makes up itself.
        let app = App::program_named(&window.pid.map(Who::Process));
        let room = plain(&called(&window.room), NAME);
        if app == name {
            format!("{name} in {room}")
        } else {
            format!("{name}, from {app} in {room}")
        }
    }
}

/// What the caller of an access request says, in lines for its note.
fn their_lines(access: &Access) -> Vec<String> {
    wrap(&plain(&access.words, SENTENCE), THEIR_COLUMNS)
}

/// The user who started a process, and the one that it can do things as.
fn users_of(pid: u32) -> Option<[u32; 2]> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let line = status.lines().find_map(|line| line.strip_prefix("Uid:"))?;
    let mut users = line.split_whitespace().map(str::parse);
    Some([users.next()?.ok()?, users.next()?.ok()?])
}

/// What the office says.
impl App {
    fn office_news(&mut self, office: usize, news: News) {
        match news {
            News::Asks(request) => self.hand_in(office, request),
            News::Withdrawn(id) => self.withdraw(office, id),
            News::Tried(number, turn) => self.tried(number, turn),
            News::Forgotten => self.forget_slips(office),
            News::Closed(why) => {
                if self.outside() {
                    self.clerk.untold = Some(why);
                } else {
                    self.notice_for(why, TOLD);
                }
                self.forget_slips(office);
            }
            News::Says(what) => {
                if !self.outside() {
                    self.notice_for(what, TOLD);
                }
            }
        }
        self.stale = true;
    }

    fn hand_in(&mut self, office: usize, request: Request) {
        if self.clerk.pile.len() >= MOST {
            let what = match &request.form {
                Form::Permission { action, .. } => action.as_str(),
                Form::Access(access) => access.asker.short(),
            };
            tracing::warn!("refused {what}: too much to sign");
            if let Some(office) = self.clerk.offices.get(office) {
                office.refuse(request.id);
            }
            return;
        }
        let us = Some(Who::Process(std::process::id()));
        let clock = request.subject == us && self.ladder.asks();
        // The clock may have systemd stop something, too.
        let server = self.servers.asks().filter(|_| {
            let switches = match &request.form {
                Form::Permission { action, .. } => action.starts_with("org.freedesktop.systemd1."),
                Form::Access(_) => false,
            };
            request.subject == us && switches
        });
        let ours = clock || server.is_some();
        let wanted_by = match server {
            Some(server) if !clock => server,
            _ if clock => "the clock on the wall".into(),
            _ => self.wanted_by(&request.subject),
        };
        let other = request.caller.is_some() && request.caller != request.subject;
        let by_way_of = other.then(|| App::program_named(&request.caller));
        // The same again, for you who just gave it, as long as you did nothing else.
        let follows = match &request.form {
            Form::Access(access) => access.follows,
            Form::Permission { .. } => None,
        };
        let follows = follows.is_some_and(|id| self.clerk.just == Some((office, id)));
        self.clerk.pile.push_back(Slip {
            office,
            wanted_by,
            by_way_of,
            since: ticks::now(),
            told: follows,
            comes: ours || follows,
            request,
        });
    }

    /// Something else happened than giving away a slip, so that the next is no longer
    /// what follows it.
    pub fn busy_with_else(&mut self) {
        self.clerk.just = None;
    }

    fn withdraw(&mut self, office: usize, id: u64) {
        let at = self
            .clerk
            .pile
            .iter()
            .position(|slip| slip.office == office && slip.request.id == id);
        let Some(at) = at else {
            return;
        };
        if at == 0
            && let Some(up) = &self.clerk.up
        {
            if up.approved() {
                // That is why.
                return;
            }
            let slip = &self.clerk.pile[0];
            let what = match &slip.request.form {
                Form::Permission { .. } => "your signature".to_owned(),
                Form::Access(access) => format!("a {}", access.asker.secret().0),
            };
            let name = slip.wanted_by.clone();
            self.drop_slip();
            self.notice(format!(
                "{} no longer needs {what}",
                crate::app::capital(&name)
            ));
            // After that, as it may have something more important to say.
            self.return_keyboard();
        }
        self.clerk.pile.remove(at);
        if self.clerk.pile.is_empty() {
            self.clerk.wanted = false;
        }
    }

    /// Those of one office.
    fn forget_slips(&mut self, office: usize) {
        let up = self.clerk.pile.front().map(|slip| slip.office);
        if self.slip_up() && up == Some(office) {
            self.put_slip_away();
        }
        self.clerk.pile.retain(|slip| slip.office != office);
        if self.clerk.pile.is_empty() {
            self.clerk.wanted = false;
        }
    }

    fn tried(&mut self, number: u64, turn: Turn) {
        let Some(up) = &mut self.clerk.up else {
            return;
        };
        let Some(trying) = up.trying.as_mut().filter(|t| t.number == number) else {
            return;
        };
        match turn {
            Turn::Asks { says, hidden } => {
                if !hidden {
                    // You thought that nobody would see it.
                    up.entry.forget();
                    up.eager = false;
                }
                trying.question = Some((plain(&says, SENTENCE), hidden));
                (trying.thinks, trying.yes_no) = (false, false);
                up.given = 0;
                if std::mem::take(&mut up.eager) {
                    self.sign();
                }
            }
            Turn::Says(says) => {
                let says = plain(&says, SENTENCE);
                if !says.is_empty() && !up.notes.contains(&says) {
                    up.notes.push(says);
                }
            }
            Turn::Confirms => {
                up.entry.forget();
                up.eager = false;
                trying.question = None;
                (trying.thinks, trying.yes_no) = (false, true);
            }
            Turn::Right | Turn::HandedOver => {
                up.trying = None;
                up.entry.forget();
                let stamp = if turn == Turn::Right {
                    Stamp::Approved
                } else {
                    Stamp::HandedOver
                };
                up.stamp = Some((stamp, ticks::now()));
                self.sounds.play(Noise::Stamp);
                if let Some(slip) = self.clerk.pile.front() {
                    self.clerk.just = Some((slip.office, slip.request.id));
                }
            }
            Turn::Wrong | Turn::Broken => {
                self.void(match turn {
                    Turn::Wrong => "That is not your signature",
                    _ => "It could not be checked",
                });
            }
        }
    }

    /// This try is over, and the next takes a key.
    fn void(&mut self, why: &str) {
        let Some(up) = &mut self.clerk.up else {
            return;
        };
        up.trying = None;
        up.entry.forget();
        up.eager = false;
        up.stamp = Some((Stamp::Void, ticks::now()));
        if up.notes.is_empty() {
            up.notes.push(why.into());
        }
        self.sounds.play(Noise::Stamp);
        self.sounds.say(Noise::Hm);
    }
}

/// What you do with a slip.
impl App {
    /// Whether one is in front of you, and has the keyboard.
    pub fn slip_up(&self) -> bool {
        self.clerk.up.is_some()
    }

    /// Whether you could take one now.
    fn hands_free(&self) -> bool {
        self.here_for_pam() && !self.doze.closing()
    }

    /// Whether you are anywhere that she could be.
    fn here_for_pam(&self) -> bool {
        let busy = self.ending() || self.trash.busy() || self.trip.is_some();
        !self.outside() && !self.asleep() && !busy
    }

    /// You want to see what there is to sign. If that is nothing you get to see that,
    /// too: an app can look like a slip, but it cannot keep you in front of it.
    pub fn call_pam(&mut self) {
        if self.clerk.pile.is_empty() {
            if self.focused().is_some() {
                self.release();
            }
            self.notice("Nobody needs your signature");
            return;
        }
        if self.hands_free() {
            self.lift_slip();
        } else {
            self.clerk.wanted = self.trip.is_some();
        }
    }

    fn lift_slip(&mut self) {
        // Whatever there is now, and nothing that comes later.
        self.clerk.wanted = false;
        self.clerk.just = None;
        if self.slip_up() {
            return;
        }
        // What you asked for yourself goes before what has waited for longer.
        if let Some(at) = self.clerk.pile.iter().position(|slip| slip.comes)
            && let Some(slip) = self.clerk.pile.remove(at)
        {
            self.clerk.pile.push_front(slip);
        }
        let Some(slip) = self.clerk.pile.front_mut() else {
            return;
        };
        (slip.told, slip.comes) = (true, false);
        self.clerk.up = Some(Up {
            entry: self.guard.entry(true),
            trying: None,
            eager: false,
            notes: Vec::new(),
            given: 0,
            stamp: None,
            signer: 0,
            part: 0,
            layout: None,
        });
        self.notice = None;
        if self.holding_up() {
            self.lower();
        }
        self.snuff();
        self.dismiss_menus();
        self.forget_held();
        self.silence();
        let layout = self.layout();
        if let Some(up) = &mut self.clerk.up {
            up.layout = layout;
        }
        self.sounds.play(Noise::Flatten);
        self.begin_to_sign();
        self.stale = true;
    }

    /// Ask for a new try, if there is none.
    fn begin_to_sign(&mut self) {
        let clerk = &mut self.clerk;
        let (Some(up), Some(slip)) = (&mut clerk.up, clerk.pile.front()) else {
            return;
        };
        let Some(office) = clerk.offices.get(slip.office) else {
            return;
        };
        if up.trying.is_some() {
            return;
        }
        let signer = match &slip.request.form {
            Form::Permission { signers, .. } => match signers.get(up.signer) {
                Some(signer) => signer.as_str(),
                None => return,
            },
            Form::Access(_) => "",
        };
        clerk.tries += 1;
        up.trying = Some(Try {
            number: clerk.tries,
            question: None,
            thinks: false,
            answered: false,
            yes_no: false,
        });
        up.stamp = None;
        up.given = 0;
        up.notes.clear();
        office.begin(slip.request.id, clerk.tries, signer);
    }

    /// Nothing comes of the try that is under way, and nothing is left of what you typed.
    fn end_try(&mut self) {
        let clerk = &mut self.clerk;
        let Some(up) = &mut clerk.up else {
            return;
        };
        up.entry.forget();
        up.eager = false;
        up.given = 0;
        let office = clerk
            .pile
            .front()
            .and_then(|slip| clerk.offices.get(slip.office));
        if let (Some(trying), Some(office)) = (up.trying.take(), office) {
            office.give_up(trying.number);
        }
    }

    /// Give it back to Pam, who goes on waiting. Whatever you had before has the keyboard
    /// again.
    pub fn put_slip_away(&mut self) {
        self.drop_slip();
        self.return_keyboard();
    }

    /// The same as you are on your way out, or fall asleep.
    pub fn drop_slip(&mut self) {
        self.clerk.wanted = false;
        if !self.slip_up() {
            return;
        }
        self.clerk.leaving = self.page().map(|(page, signed, struck)| {
            // She need not wave it about.
            let page = Page {
                answer: None,
                ..page
            };
            (page, signed, struck)
        });
        self.end_try();
        if self.clerk.up.take().is_some_and(|up| up.approved()) {
            self.clerk.pile.pop_front();
        }
        self.forget_held();
        self.stale = true;
    }

    /// You are out, where nothing may tell that she waits.
    pub fn hide_pam(&mut self) {
        self.drop_slip();
        self.clerk.arm.hide();
        self.clerk.leaving = None;
        for slip in &mut self.clerk.pile {
            slip.comes = false;
        }
    }

    /// What there is to hear of her once you are back.
    pub fn pam_news(&mut self) -> Option<String> {
        let closed = self.clerk.untold.take().map(str::to_owned);
        closed.or_else(|| self.tell_of_slips())
    }

    /// Wipe what you typed. It may be somebody else who is there next.
    pub fn forget_signature(&mut self) {
        if let Some(up) = &mut self.clerk.up {
            up.entry.forget();
            up.eager = false;
        }
    }

    /// Nobody is to find half a signature. This goes by the clock and not by pictures.
    pub fn mind_slip(&mut self) {
        let up = self.clerk.up.as_ref();
        if up.is_some_and(|up| up.entry.abandoned(KEPT)) {
            self.forget_signature();
            self.stale = true;
        }
    }

    /// A key went down while a slip is up, and stands for this symbol.
    pub fn slip_key(&mut self, code: u32, key: Option<Keysym>) {
        let layout = self.layout();
        let clerk = &mut self.clerk;
        let (Some(up), Some(slip)) = (&mut clerk.up, clerk.pile.front()) else {
            return;
        };
        up.layout = layout;
        if up.approved() {
            return;
        }
        let parts = match &slip.request.form {
            Form::Permission { message, .. } => wrap(&plain(message, SENTENCE), COLUMNS)
                .len()
                .div_ceil(LINES),
            Form::Access(access) => their_lines(access).len().div_ceil(THEIR_LINES),
        };
        let parts = parts.max(1);
        let signers = match &slip.request.form {
            Form::Permission { signers, .. } => signers.len(),
            Form::Access(_) => 0,
        };
        let question = matches!(
            &slip.request.form,
            Form::Access(Access {
                kind: Kind::Question,
                ..
            })
        );
        match code {
            KEY_ESC if up.entry.begun() => self.forget_signature(),
            KEY_ESC => self.put_slip_away(),
            KEY_DELETE => self.refuse_slip(),
            KEY_ENTER | KEY_KEYPAD_ENTER => self.sign(),
            KEY_BACKSPACE => {
                up.eager = false;
                up.entry.pop();
            }
            KEY_PAGE_DOWN => up.part = (up.part + 1).min(parts - 1),
            KEY_PAGE_UP => up.part = up.part.saturating_sub(1),
            KEY_TAB => {
                let id = slip.request.id;
                let office = slip.office;
                if let Some(slip) = clerk.pile.front_mut()
                    && let Form::Access(Access {
                        choice: Some((_, ticked)),
                        ..
                    }) = &mut slip.request.form
                {
                    *ticked = !*ticked;
                    if let Some(office) = clerk.offices.get(office) {
                        office.tick(id, *ticked);
                    }
                }
            }
            _ if question => {}
            KEY_UP | KEY_DOWN => {
                let all = signers;
                if all > 1 {
                    let by = if code == KEY_DOWN { 1 } else { all - 1 };
                    up.signer = (up.signer + by) % all;
                    self.end_try();
                    self.begin_to_sign();
                }
            }
            _ => {
                let thinks = up.trying.as_ref().is_some_and(|trying| trying.thinks);
                if !thinks && up.entry.types(key) {
                    // You were not done after all.
                    up.eager = false;
                    if up.trying.is_none() {
                        self.begin_to_sign();
                    }
                }
            }
        }
        self.stale = true;
    }

    fn sign(&mut self) {
        let clerk = &mut self.clerk;
        let Some(up) = &mut clerk.up else {
            return;
        };
        let Some(trying) = &mut up.trying else {
            return self.begin_to_sign();
        };
        let office = clerk
            .pile
            .front()
            .and_then(|slip| clerk.offices.get(slip.office));
        // What follows may come before we hear that they have this.
        let handing = (clerk.pile.front())
            .filter(|slip| matches!(slip.request.form, Form::Access(_)))
            .map(|slip| (slip.office, slip.request.id));
        if trying.yes_no && !trying.thinks {
            // Nothing is typed for a yes.
            if let (Ok(yes), Some(office)) = (Secret::new(), office) {
                trying.thinks = true;
                clerk.just = handing;
                office.answer(trying.number, yes);
            }
            self.stale = true;
            return;
        }
        let hidden = match &trying.question {
            _ if trying.thinks => return,
            None => {
                up.eager = up.entry.count() > 0;
                return;
            }
            Some((_, hidden)) => *hidden,
        };
        let count = up.entry.count();
        // That would be a wrong one, unless it is a later question, which may take it.
        if hidden && count == 0 && !trying.answered {
            return;
        }
        let secret = match up.entry.take() {
            Some(secret) => Ok(secret),
            None => Secret::new(),
        };
        let fits = |secret: &Secret| secret.bytes().is_some_and(|bytes| bytes.len() <= LONGEST);
        up.given = if hidden { count } else { 0 };
        match secret {
            Ok(secret) if fits(&secret) => {
                (trying.thinks, trying.answered) = (true, true);
                trying.question = None;
                up.notes.clear();
                if let Some(office) = office {
                    clerk.just = handing;
                    office.answer(trying.number, secret);
                }
            }
            Ok(_) => {
                self.end_try();
                self.void("That is too long for the line");
            }
            Err(error) => {
                tracing::error!("no memory for a password: {error}");
                self.end_try();
                self.void("It could not be checked");
            }
        }
        self.stale = true;
    }

    fn refuse_slip(&mut self) {
        self.put_slip_away();
        if let Some(slip) = self.clerk.pile.pop_front()
            && let Some(office) = self.clerk.offices.get(slip.office)
        {
            office.refuse(slip.request.id);
            self.sounds.say(Noise::OhDear);
        }
    }

    /// The window you type in has the keyboard again, if there is one.
    pub fn return_keyboard(&mut self) {
        if self.outside() || self.slip_up() {
            return;
        }
        if let Some(window) = self.focused() {
            let (id, surface) = (window.id, window.toplevel().wl_surface().clone());
            let keyboard = self.keyboard.clone();
            keyboard.set_focus(self, Some(surface), SERIAL_COUNTER.next_serial());
            self.point();
            // Its app may have asked while you were away.
            self.grant_wish(id);
        }
    }
}

/// How it looks.
impl App {
    fn pam_spot(&self) -> Spot {
        if self.outside() || self.asleep() || self.ending() || self.holding_up() {
            return Spot::Nowhere;
        }
        if self.clerk.pile.is_empty() {
            return Spot::Nowhere;
        }
        if self.filling().is_some() {
            return Spot::Tip;
        }
        match self.room_around_window() {
            // Clear of its frame.
            Some((left, _)) => Spot::Beside(left.x / self.view_size().x - 0.012),
            None => Spot::Edge,
        }
    }

    /// Say who waits, if you do not know yet.
    fn tell_of_slips(&mut self) -> Option<String> {
        let fresh: Vec<_> = (self.clerk.pile.iter_mut())
            .filter(|slip| !slip.told)
            .map(|slip| {
                slip.told = true;
                let what = match &slip.request.form {
                    Form::Permission { .. } => "your signature".to_owned(),
                    Form::Access(access) => format!("a {}", access.asker.secret().0),
                };
                (what, slip.wanted_by.clone())
            })
            .collect();
        let (what, last) = fresh.last()?;
        let signing_only = fresh.iter().all(|(what, _)| what == "your signature");
        self.sounds.play(Noise::Pen);
        // She does not interrupt you as you sign another.
        if !self.slip_up() {
            self.sounds.say(Noise::Pam);
        }
        let key = match (self.focus.on(), self.held.release_key()) {
            (None, _) => "P".to_owned(),
            (Some(_), ReleaseKey::Super) => "Super+P".into(),
            (Some(_), key) => format!("{}, then P,", key.name()),
        };
        Some(match fresh.len() {
            1 => format!("Pam needs {what} for {last}. {key} to read it"),
            n if signing_only => format!("Pam has {n} slips for you to sign. {key} to read them"),
            n => format!("Pam has {n} slips for you. {key} to read them"),
        })
    }

    /// Move her on by `dt` seconds.
    pub fn work_clerk(&mut self, dt: f32) {
        let stamp = self.clerk.up.as_ref().and_then(|up| up.stamp);
        if let Some((Stamp::Approved | Stamp::HandedOver, since)) = stamp
            && ticks::since(since).as_secs_f32() >= STAMPED
        {
            self.put_slip_away();
        }
        let comes = self.clerk.wanted || self.clerk.pile.iter().any(|slip| slip.comes);
        if comes && !self.slip_up() && self.hands_free() {
            self.lift_slip();
        }
        // With your eyes closing you would miss it.
        if self.here_for_pam()
            && self.doze.warning().is_none()
            && let Some(news) = self.tell_of_slips()
            && !self.slip_up()
        {
            let typing = self.focused().is_some();
            self.notice_for(news, if typing { TOLD_LONGER } else { TOLD });
        }
        // She comes along through doors, but not while you are between them.
        let spot = match self.clerk.spot {
            Some(spot) if self.trip.is_some() => spot,
            _ => self.pam_spot(),
        };
        let up = self.slip_up();
        self.clerk.spot = Some(spot);
        self.clerk.arm.work(spot, up, dt);
        if !up && (self.clerk.arm.up() <= 0.0) && !self.clerk.pile.is_empty() {
            self.clerk.leaving = None;
        }
        if !self.clerk.arm.there() {
            self.clerk.leaving = None;
        }
        self.clerk.waited = self.first_waited();
    }

    fn first_waited(&self) -> u64 {
        let first = self.clerk.pile.front();
        first.map_or(0, |slip| ticks::since(slip.since).as_secs() / 60)
    }

    pub fn clerk_moving(&self) -> bool {
        let clerk = &self.clerk;
        let spot = match clerk.spot {
            Some(spot) if self.trip.is_some() => spot,
            _ => self.pam_spot(),
        };
        let stamped = clerk.up.as_ref().is_some_and(Up::approved);
        clerk.arm.moving(spot, clerk.up.is_some())
            || stamped
            || (clerk.arm.there() && clerk.waited != self.first_waited())
    }

    /// The first slip as it is now, how many characters are on its line, and whether
    /// those are crossed out.
    fn page(&self) -> Option<(Page, usize, bool)> {
        let slip = self.clerk.pile.front()?;
        let up = self.clerk.up.as_ref();
        let part = up.map_or(0, |up| up.part);
        let minutes = ticks::since(slip.since).as_secs() / 60;
        let waits = match minutes {
            0 => "less than a minute".into(),
            1 => "1 minute".into(),
            n if n < 120 => format!("{n} minutes"),
            n => format!("{} hours", n / 60),
        };
        let mut rows = vec![("For", slip.wanted_by.clone())];
        rows.extend(slip.by_way_of.clone().map(|by| ("By way of", by)));
        rows.push(("Waiting", waits));
        let signer = up.map_or(0, |up| up.signer);
        let mut page = Page {
            rows,
            ..Page::default()
        };
        let mut question = false;
        match &slip.request.form {
            Form::Permission {
                message,
                action,
                signers,
            } => {
                let lines = wrap(&plain(message, SENTENCE), COLUMNS);
                let parts = lines.len().div_ceil(LINES);
                page.message = lines.into_iter().skip(part * LINES).take(LINES).collect();
                page.part = (parts > 1).then_some((part + 1, parts));
                page.action = plain(action, 2 * NAME);
                let name = signers
                    .get(signer)
                    .map_or(String::new(), |s| plain(s, NAME));
                page.over_line = format!("Signature of {name}");
                page.signers = (signers.len() > 1).then_some((signer + 1, signers.len()));
            }
            Form::Access(access) => {
                page.band = Band::Access;
                page.message = wrap(&access.sentence(), COLUMNS);
                page.action = access.kind_line();
                let lines = their_lines(access);
                let parts = lines.len().div_ceil(THEIR_LINES);
                let by = App::program_named(&slip.request.subject);
                page.theirs = Some(Theirs {
                    by,
                    lines: lines
                        .into_iter()
                        .skip(part * THEIR_LINES)
                        .take(THEIR_LINES)
                        .collect(),
                    warning: wrap(&plain(&access.warning, SENTENCE), THEIR_COLUMNS)
                        .into_iter()
                        .take(2)
                        .collect(),
                });
                page.part = (parts > 1).then_some((part + 1, parts));
                page.choice = (access.choice.as_ref())
                    .map(|(label, ticked)| (plain(label, SENTENCE / 10), *ticked));
                let (secret, of) = access.asker.secret();
                page.over_line = match access.kind {
                    Kind::Password => format!("{} of {of}", crate::app::capital(secret)),
                    Kind::NewPassword => format!("New {secret} of {of}"),
                    Kind::Question => String::new(),
                };
                question = access.kind == Kind::Question;
            }
        }
        let Some(up) = up else {
            return Some((page, 0, false));
        };
        let notes = up.notes.join(". ");
        page.note = wrap(&notes, NOTE_COLUMNS);
        page.stamp = up.stamp.map(|(stamp, _)| stamp);
        let asked = up
            .trying
            .as_ref()
            .and_then(|trying| trying.question.as_ref());
        let waits = up
            .trying
            .as_ref()
            .is_some_and(|t| t.question.is_some() || t.thinks || t.yes_no);
        page.pad = up.trying.is_some() && !waits && !up.notes.is_empty();
        if page.pad {
            // Beside the ink pad there is less room.
            page.note = wrap(&notes, NOTE_COLUMNS * 3 / 4);
        }
        page.note.truncate(NOTE_LINES);
        let void = matches!(up.stamp, Some((Stamp::Void, _)));
        let mut label = match (&up.trying, asked) {
            _ if question => String::new(),
            (_, Some((says, _))) => says.trim_end_matches([':', ' ']).to_owned(),
            (Some(trying), _) if trying.thinks => "Pam is checking".into(),
            (None, _) if void && page.band == Band::Access => "Type to try again".into(),
            (None, _) if void => "Type to sign again".into(),
            _ => String::new(),
        };
        if asked.is_some_and(|(_, hidden)| *hidden) || void {
            if self.keyboard.modifier_state().caps_lock {
                label += ". Caps Lock is on";
            }
            if let Some(layout) = &up.layout {
                label = format!("{label}. Keyboard: {layout}");
            }
        }
        page.label = label;
        let seen = asked.is_some_and(|(_, hidden)| !*hidden);
        page.answer = seen.then(|| up.entry.legible());
        if !up.approved() {
            let first = match page.band {
                _ if question => "Enter says yes, Delete says no",
                Band::Permission => "Enter signs, Delete refuses",
                Band::Access => "Enter hands it over, Delete refuses",
            };
            let later = match &page.choice {
                Some((_, true)) => "Esc puts it away for later, Tab unticks the box",
                Some(_) => "Esc puts it away for later, Tab ticks the box",
                None => "Esc puts it away for later",
            };
            page.hints = vec![first.into(), later.into()];
        }
        let signed = match up.entry.count() {
            _ if seen || question => 0,
            0 => up.given,
            count => count,
        };
        Some((page, signed, void && up.given > 0))
    }

    /// `dim` is how much of the light is left.
    pub fn clerk_contents(&self, contents: &mut Contents, dim: f32) {
        let clerk = &self.clerk;
        if self.outside() || !clerk.arm.there() {
            return;
        }
        let page = clerk.leaving.clone().filter(|_| !self.slip_up());
        let Some((page, signed, struck)) = page.or_else(|| self.page()) else {
            return;
        };
        let below = clerk
            .pile
            .iter()
            .skip(1)
            .map(|slip| match slip.request.form {
                Form::Permission { .. } => Band::Permission,
                Form::Access(_) => Band::Access,
            });
        contents.slip = Some(Board {
            pose: clerk.arm.pose(self.view_size()),
            shade: SHADE * clerk.arm.up(),
            below: below.collect(),
            page,
            signed,
            struck,
            dim,
        });
        if self.slip_up() {
            contents.pointer = None;
        }
    }
}
