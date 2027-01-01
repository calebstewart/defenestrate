//! Whether something is your password, by way of PAM.
//!
//! This is the only code that asks. It takes the seat of a real terminal to make a
//! [`Pam`], so nothing nested or headless can have one. Tests have one that goes by a
//! directory of their own, and never by what the computer has (`pam/pretend.rs`).
//!
//! PAM loads modules that others wrote, may take seconds, and leaves copies of the
//! password behind. So for every try we start ourselves once more, as a helper that
//! gets the password through a pipe, asks PAM and is gone. If a module crashes or
//! hangs, only the helper does.

#[cfg(test)]
pub mod pretend;

use crate::guard::{Answer, Checker, Secret, Verdict, plain};
use anyhow::{Context, Result, bail};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    process::{DumpableBehavior, Pid, PidfdFlags, pidfd_open, set_dumpable_behavior},
};
use smithay::{backend::session::libseat::LibSeatSession, reexports::calloop::channel};
use std::{
    ffi::{CStr, c_char, c_int, c_void},
    io::Write,
    os::{fd::AsFd, unix::process::ExitStatusExt},
    path::PathBuf,
    process::{Child, Command, Stdio},
    ptr::null_mut,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

/// The file that tells PAM how to check. Without it PAM goes by `other`, which as a
/// rule refuses everybody.
const SERVICE: &CStr = c"defenestrate";
/// Where Linux-PAM looks for it: yours, and what came with a package.
const DIRECTORIES: [&str; 2] = ["/etc/pam.d", "/usr/lib/pam.d"];

/// The only argument of the helper. Not among those of `--help`: it is not for you.
pub const HELPER: &str = "--check-password";
/// How it says what came of it. Not 0, which might be anything.
const RIGHT: u8 = 10;
const WRONG: u8 = 11;
const BROKEN: u8 = 12;

/// How long the helper may take. PAM itself waits some seconds after a wrong one.
const PATIENCE: Duration = Duration::from_secs(30);

/// Where to ask. There is one way for the program, and another for tests.
struct Way {
    /// Starts the helper.
    helper: Box<dyn Fn() -> Command + Send>,
    /// Where the service may be.
    directories: Vec<PathBuf>,
    patience: Duration,
}

impl Way {
    fn usual() -> Way {
        Way {
            helper: Box::new(|| {
                let mut command = Command::new("/proc/self/exe");
                command.arg(HELPER);
                command
            }),
            directories: DIRECTORIES.map(PathBuf::from).to_vec(),
            patience: PATIENCE,
        }
    }
}

pub struct Pam {
    tries: mpsc::Sender<(u64, Secret)>,
    directories: Vec<PathBuf>,
}

impl Pam {
    /// The session is proof that this is one.
    pub fn new(_: &LibSeatSession, answers: channel::Sender<Answer>) -> Result<Pam> {
        Pam::by(Way::usual(), answers)
    }

    fn by(way: Way, answers: channel::Sender<Answer>) -> Result<Pam> {
        let directories = way.directories.clone();
        let (tries, inbox) = mpsc::channel::<(u64, Secret)>();
        // One at a time, so that nobody gets around PAM's delays.
        thread::Builder::new().name("lock".into()).spawn(move || {
            while let Ok((number, secret)) = inbox.recv() {
                let verdict = ask(&way, secret).unwrap_or_else(|error| {
                    tracing::error!("the password could not be checked: {error:#}");
                    Verdict::Broken
                });
                if answers.send((number, verdict)).is_err() {
                    return;
                }
            }
        })?;
        let pam = Pam { tries, directories };
        if !pam.ready() {
            tracing::warn!(
                "the lock only pretends: there is no {} in {}",
                SERVICE.to_string_lossy(),
                DIRECTORIES.join(" or ")
            );
        }
        Ok(pam)
    }
}

impl Checker for Pam {
    fn ready(&self) -> bool {
        let service = SERVICE.to_str().unwrap_or_default();
        let mut directories = self.directories.iter();
        directories.any(|directory| directory.join(service).is_file())
    }

    fn check(&self, number: u64, secret: Secret) -> bool {
        self.tries.send((number, secret)).is_ok()
    }
}

/// Have a helper ask.
fn ask(way: &Way, secret: Secret) -> Result<Verdict> {
    let mut helper = (way.helper)()
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("starting the helper")?;
    let verdict = converse(&mut helper, secret, way.patience);
    // Whatever went wrong, none is left.
    let _ = helper.kill();
    let _ = helper.wait();
    verdict
}

fn converse(helper: &mut Child, secret: Secret, patience: Duration) -> Result<Verdict> {
    let mut pipe = helper.stdin.take().context("no way to tell the helper")?;
    // A pipe has room for all of it, so this does not wait.
    let sent = pipe.write_all(secret.bytes().context("it is too long")?);
    drop((pipe, secret));
    sent.context("telling the helper")?;

    let pid = Pid::from_child(helper);
    let ended = pidfd_open(pid, PidfdFlags::empty()).context("watching the helper")?;
    if !readable(&ended, patience)? {
        bail!("PAM did not answer for {patience:?}");
    }
    let status = helper.wait()?;
    let verdict = match status.code().and_then(|code| u8::try_from(code).ok()) {
        Some(RIGHT) => Verdict::Right,
        Some(WRONG) => Verdict::Wrong(said(helper)),
        Some(BROKEN) => bail!("PAM said: {}", said(helper)),
        _ => bail!(
            "the helper ended with {:?}, {:?}",
            status.code(),
            status.signal()
        ),
    };
    Ok(verdict)
}

/// What the helper has to say, once it is gone. Something that a module started may
/// still have the pipe, so do not wait for its end.
fn said(helper: &Child) -> String {
    let mut words = [0; 1024];
    let Some(pipe) = &helper.stdout else {
        return String::new();
    };
    match readable(pipe, Duration::ZERO) {
        Ok(true) => {
            let count = rustix::io::read(pipe, &mut words).unwrap_or(0);
            plain(&String::from_utf8_lossy(&words[..count]))
        }
        _ => String::new(),
    }
}

/// Whether there is something to read within this time.
fn readable(what: impl AsFd, within: Duration) -> Result<bool> {
    let until = Instant::now() + within;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let mut all = [PollFd::new(&what, PollFlags::IN)];
        match poll(&mut all, Some(&Timespec::try_from(left)?)) {
            Ok(count) => return Ok(count > 0),
            Err(rustix::io::Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
}

// From <security/pam_appl.h> and <security/_pam_types.h>. Linux-PAM keeps them so.
const PAM_SUCCESS: c_int = 0;
const PAM_PERM_DENIED: c_int = 6;
const PAM_AUTH_ERR: c_int = 7;
const PAM_USER_UNKNOWN: c_int = 10;
const PAM_MAXTRIES: c_int = 11;
const PAM_CONV_ERR: c_int = 19;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;

#[repr(C)]
struct Message {
    style: c_int,
    text: *const c_char,
}

#[repr(C)]
struct Response {
    text: *mut c_char,
    /// Always 0.
    code: c_int,
}

type Converse = extern "C" fn(c_int, *mut *const Message, *mut *mut Response, *mut c_void) -> c_int;

#[repr(C)]
struct Conversation {
    converse: Converse,
    data: *mut c_void,
}

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start(
        service: *const c_char,
        user: *const c_char,
        conversation: *const Conversation,
        handle: *mut *mut c_void,
    ) -> c_int;
    fn pam_authenticate(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
}

/// Begins a conversation with PAM: with whom, how, and what to call it from then on.
type Start = fn(*const c_char, *const Conversation, *mut *mut c_void) -> c_int;

/// By the files of the computer.
fn start(
    user: *const c_char,
    conversation: *const Conversation,
    handle: *mut *mut c_void,
) -> c_int {
    // SAFETY: `authenticate` says what these are.
    unsafe { pam_start(SERVICE.as_ptr(), user, conversation, handle) }
}

/// Our side of the conversation with PAM.
struct Talk {
    /// Good for one answer.
    secret: Option<Secret>,
    /// PAM wanted more than a password.
    more: bool,
    said: String,
}

impl Talk {
    /// Something to answer with, which is PAM's to wipe and free.
    fn answer(&mut self) -> Option<*mut c_char> {
        let secret = self.secret.take()?;
        let bytes = secret.bytes()?;
        // SAFETY: that is as long as the password and a zero, which is there already.
        unsafe {
            let copy = libc::calloc(bytes.len() + 1, 1).cast::<u8>();
            if copy.is_null() {
                return None;
            }
            copy.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            Some(copy.cast())
        }
    }

    /// What to say to this. None if there is nothing we could.
    fn reply(&mut self, style: c_int, text: &CStr) -> Option<*mut c_char> {
        match style {
            PAM_PROMPT_ECHO_OFF => {
                let answer = self.answer();
                self.more |= answer.is_none();
                answer
            }
            PAM_ERROR_MSG | PAM_TEXT_INFO => {
                self.said += &text.to_string_lossy();
                self.said.push(' ');
                Some(null_mut())
            }
            PAM_PROMPT_ECHO_ON => {
                self.more = true;
                None
            }
            _ => None,
        }
    }
}

/// PAM has something to say or to ask.
extern "C" fn talk(
    count: c_int,
    messages: *mut *const Message,
    responses: *mut *mut Response,
    data: *mut c_void,
) -> c_int {
    let Some(count) = usize::try_from(count).ok().filter(|count| *count > 0) else {
        return PAM_CONV_ERR;
    };
    // SAFETY: PAM gives us back the `Talk` we gave it, which nobody else uses
    // meanwhile, and as many messages as it says.
    unsafe {
        let talk = &mut *data.cast::<Talk>();
        let all = libc::calloc(count, size_of::<Response>()).cast::<Response>();
        if all.is_null() {
            return PAM_CONV_ERR;
        }
        for i in 0..count {
            let message = &**messages.add(i);
            let text = if message.text.is_null() {
                c""
            } else {
                CStr::from_ptr(message.text)
            };
            match talk.reply(message.style, text) {
                Some(reply) => (*all.add(i)).text = reply,
                None => {
                    // PAM only frees what comes with a success.
                    for response in std::slice::from_raw_parts(all, count) {
                        if !response.text.is_null() {
                            libc::explicit_bzero(response.text.cast(), libc::strlen(response.text));
                            libc::free(response.text.cast());
                        }
                    }
                    libc::free(all.cast());
                    return PAM_CONV_ERR;
                }
            }
        }
        *responses = all;
    }
    PAM_SUCCESS
}

/// What this helper is to end with.
fn verdict(status: c_int, more: bool) -> u8 {
    match status {
        PAM_SUCCESS => RIGHT,
        // It may call that a wrong password.
        _ if more => BROKEN,
        PAM_AUTH_ERR | PAM_PERM_DENIED | PAM_USER_UNKNOWN | PAM_MAXTRIES => WRONG,
        _ => BROKEN,
    }
}

/// Ask PAM whether what comes in is the password of whoever runs this.
///
/// Only that: it does not matter here whether the account has expired since.
fn authenticate(start: Start) -> Result<(u8, String)> {
    let secret = Secret::read(std::io::stdin()).context("reading the password")?;
    // SAFETY: nothing else runs here that could change what this points to.
    let user = unsafe {
        let user = libc::getpwuid(rustix::process::getuid().as_raw());
        user.as_ref().context("you have no name")?.pw_name
    };
    let mut talking = Talk {
        secret: Some(secret),
        more: false,
        said: String::new(),
    };
    let conversation = Conversation {
        converse: talk,
        data: (&raw mut talking).cast(),
    };
    let mut handle = null_mut();
    // SAFETY: all of it outlives the handle, and PAM copies the names.
    let status = unsafe {
        let mut status = start(user, &conversation, &mut handle);
        if status == PAM_SUCCESS {
            status = pam_authenticate(handle, 0);
            pam_end(handle, status);
        }
        status
    };
    let code = verdict(status, talking.more);
    let said = match code {
        BROKEN if talking.more => "it wants more than a password".to_owned(),
        BROKEN => format!("error {status}"),
        _ => talking.said,
    };
    Ok((code, said))
}

/// Be the helper, and nothing else.
pub fn help() -> u8 {
    help_by(start)
}

fn help_by(start: Start) -> u8 {
    // Nobody looks into this one, not even with a debugger.
    if set_dumpable_behavior(DumpableBehavior::NotDumpable).is_err() {
        return BROKEN;
    }
    let (code, said) = authenticate(start).unwrap_or_else(|error| (BROKEN, format!("{error:#}")));
    print!("{}", plain(&said));
    let _ = std::io::stdout().flush();
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Say all this to our side, as PAM would. Gives the answers, if there are any.
    fn say(talking: &mut Talk, messages: &[(c_int, &CStr)]) -> Option<Vec<Option<String>>> {
        let messages: Vec<_> = messages
            .iter()
            .map(|(style, text)| Message {
                style: *style,
                text: text.as_ptr(),
            })
            .collect();
        let mut all: Vec<*const Message> = messages.iter().map(|m| &raw const *m).collect();
        let mut responses = null_mut();
        let status = talk(
            all.len() as c_int,
            all.as_mut_ptr(),
            &mut responses,
            (&raw mut *talking).cast(),
        );
        if status != PAM_SUCCESS {
            assert_eq!(status, PAM_CONV_ERR);
            assert!(responses.is_null());
            return None;
        }
        let responses = unsafe { std::slice::from_raw_parts(responses, all.len()) };
        let texts = responses.iter().map(|response| {
            let text = (!response.text.is_null()).then(|| unsafe { CStr::from_ptr(response.text) });
            text.map(|text| text.to_str().unwrap().to_owned())
        });
        // The test leaves them where they are, for it is soon over.
        Some(texts.collect())
    }

    fn talking(password: &str) -> Talk {
        let (theirs, ours) = rustix::pipe::pipe().unwrap();
        rustix::io::write(&ours, password.as_bytes()).unwrap();
        drop(ours);
        Talk {
            secret: Some(Secret::read(theirs).unwrap()),
            more: false,
            said: String::new(),
        }
    }

    #[test]
    fn it_answers_one_question() {
        let mut talk = talking("né");
        let password = (PAM_PROMPT_ECHO_OFF, c"Password: ");
        let info = (PAM_TEXT_INFO, c"Hello");
        let answers = say(&mut talk, &[info, password]).unwrap();
        assert_eq!(answers, [None, Some("né".to_owned())]);
        assert_eq!(talk.said, "Hello ");
        assert!(!talk.more);
        assert_eq!(say(&mut talk, &[password]), None);
        assert!(talk.more);
    }

    #[test]
    fn it_answers_nothing_that_would_be_seen() {
        let mut talk = talking("secret");
        let code = (PAM_PROMPT_ECHO_ON, c"Code: ");
        // Nor is the password left lying about when that comes second.
        let password = (PAM_PROMPT_ECHO_OFF, c"Password: ");
        assert_eq!(say(&mut talk, &[password, code]), None);
        assert!(talk.more);
        assert_eq!(say(&mut talking(""), &[(99, c"?")]), None);
    }

    #[test]
    fn only_a_success_is_right() {
        assert_eq!(verdict(PAM_SUCCESS, false), RIGHT);
        for status in 1..40 {
            assert_ne!(verdict(status, false), RIGHT);
            assert_eq!(verdict(status, true), BROKEN);
        }
        assert_eq!(verdict(PAM_AUTH_ERR, false), WRONG);
        assert_eq!(verdict(PAM_MAXTRIES, false), WRONG);
        // It could not find out.
        assert_eq!(verdict(9, false), BROKEN);
    }

    /// The helper cannot be reached by mistake.
    #[test]
    fn nothing_that_a_program_ends_with_is_right() {
        for code in [RIGHT, WRONG, BROKEN] {
            assert!(![0, 1, 2, 101, 127, 134].contains(&code));
        }
    }
}
