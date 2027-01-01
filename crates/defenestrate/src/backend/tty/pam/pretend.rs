//! The real PAM and the real helper, by a directory with a service and a module that were
//! made for it. None of this is in the program, which has no way to name a directory.

use super::{Answer, Checker, Conversation, Pam, SERVICE, Verdict, Way, help_by};
use crate::guard::Secret;
use rustix::process::{Pid, test_kill_process};
use smithay::reexports::calloop::{EventLoop, channel};
use std::{
    env,
    ffi::{CString, c_char, c_int, c_void},
    fs,
    os::unix::ffi::OsStrExt,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};
use tempfile::TempDir;

/// Where the helper finds its service.
const DIRECTORY: &str = "DEFENESTRATE_PAM";
/// Each byte of a password is mixed with this in the service file.
pub const SCRAMBLE: u8 = 0x55;
/// Long enough for a busy computer, where nothing hangs.
const PATIENT: Duration = Duration::from_secs(20);

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start_confdir(
        service: *const c_char,
        user: *const c_char,
        conversation: *const Conversation,
        directory: *const c_char,
        handle: *mut *mut c_void,
    ) -> c_int;
}

/// A directory with a service, or without one.
pub struct Service(TempDir);

impl Service {
    /// None of it knows a password.
    pub fn none() -> Service {
        Service(tempfile::tempdir().unwrap())
    }

    /// One that opens for this, which is scrambled already.
    pub fn new(mood: &str, scrambled: &[u8]) -> Service {
        let service = Service::none();
        let dir = service.0.path();
        let module = dir.join("module.so");
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pam_module/module.rs");
        let built = Command::new("rustc")
            .args(["--edition", "2024", "--crate-type", "cdylib"])
            .args(["--crate-name", "module", "-o"])
            .args([&module, &source])
            .current_dir(dir)
            .output()
            .expect("there is no rustc");
        let said = String::from_utf8_lossy(&built.stderr);
        assert!(built.status.success(), "{said}");
        let word: String = scrambled.iter().map(|byte| format!("{byte:02x}")).collect();
        let text = format!("auth required {} {mood} {word}\n", module.display());
        let name = SERVICE.to_str().unwrap();
        fs::write(dir.join(name), text).unwrap();
        service
    }

    fn be(&self, mood: &str) {
        let file = self.0.path().join(SERVICE.to_str().unwrap());
        let text = fs::read_to_string(&file).unwrap();
        let mut words: Vec<_> = text.split_whitespace().collect();
        words[3] = mood;
        fs::write(file, words.join(" ") + "\n").unwrap();
    }

    pub fn pam(&self, answers: channel::Sender<Answer>) -> Pam {
        self.pam_within(PATIENT, answers)
    }

    fn pam_within(&self, patience: Duration, answers: channel::Sender<Answer>) -> Pam {
        let dir = self.0.path().to_owned();
        let (theirs, helper) = (dir.clone(), env::current_exe().unwrap());
        let helper = move || {
            let (_, here) = module_path!().split_once("::").unwrap();
            let mut command = Command::new("/bin/sh");
            // It gets no environment from us. What the tests say of themselves goes
            // nowhere, and what the helper says to where it should.
            let script = format!(
                "{DIRECTORY}=$1; export {DIRECTORY}; \
                 exec \"$0\" --exact {here}::be_the_helper --nocapture 3>&1 >/dev/null"
            );
            command.args(["-c", &script]).arg(&helper).arg(&theirs);
            command
        };
        let way = Way {
            helper: Box::new(helper),
            directories: vec![dir],
            patience,
        };
        Pam::by(way, answers).unwrap()
    }
}

fn start_here(
    user: *const c_char,
    conversation: *const Conversation,
    handle: *mut *mut c_void,
) -> c_int {
    let dir = env::var_os(DIRECTORY).unwrap();
    for real in super::DIRECTORIES {
        assert!(!Path::new(&dir).starts_with(real));
    }
    let dir = CString::new(dir.as_bytes()).unwrap();
    // SAFETY: as in `start`, and PAM reads the directory before it returns.
    unsafe { pam_start_confdir(SERVICE.as_ptr(), user, conversation, dir.as_ptr(), handle) }
}

/// Does nothing in a usual run of the tests.
#[test]
fn be_the_helper() {
    let Some(dir) = env::var_os(DIRECTORY) else {
        return;
    };
    fs::write(Path::new(&dir).join("pid"), std::process::id().to_string()).unwrap();
    // SAFETY: the shell made that one for us.
    let out = unsafe { std::os::fd::BorrowedFd::borrow_raw(3) };
    rustix::stdio::dup2_stdout(out).unwrap();
    std::process::exit(help_by(start_here).into());
}

fn secret(word: &str) -> Secret {
    let (theirs, ours) = rustix::pipe::pipe().unwrap();
    rustix::io::write(&ours, word.as_bytes()).unwrap();
    drop(ours);
    Secret::read(theirs).unwrap()
}

fn scrambled(word: &str) -> Vec<u8> {
    word.bytes().map(|byte| byte ^ SCRAMBLE).collect()
}

/// Try this, and wait for what comes of it.
fn try_it(pam: &Pam, answers: &mut EventLoop<Vec<Answer>>, word: &str) -> Verdict {
    assert!(pam.ready());
    assert!(pam.check(7, secret(word)));
    let mut heard = Vec::new();
    let end = Instant::now() + 2 * PATIENT;
    while heard.is_empty() && Instant::now() < end {
        answers
            .dispatch(Duration::from_millis(50), &mut heard)
            .unwrap();
    }
    assert_eq!(heard.len(), 1, "no answer");
    let (number, verdict) = heard.remove(0);
    assert_eq!(number, 7);
    verdict
}

fn mailbox() -> (channel::Sender<Answer>, EventLoop<'static, Vec<Answer>>) {
    let (answers, inbox) = channel::channel();
    let events: EventLoop<Vec<Answer>> = EventLoop::try_new().unwrap();
    let hear = |event, _: &mut _, heard: &mut Vec<Answer>| {
        if let channel::Event::Msg(answer) = event {
            heard.push(answer);
        }
    };
    events.handle().insert_source(inbox, hear).unwrap();
    (answers, events)
}

#[test]
fn only_the_password_is_right() {
    const WORD: &str = "né Wind0w pane";
    let wrong = || Verdict::Wrong(String::new());
    let service = Service::new("plain", &scrambled(WORD));
    let (answers, mut events) = mailbox();
    let pam = service.pam(answers);
    for (mood, word, verdict) in [
        ("plain", WORD, Verdict::Right),
        ("plain", "né Wind0w pan", wrong()),
        ("plain", "", wrong()),
        // It says something besides.
        ("talks", WORD, Verdict::Right),
        ("talks", "no", Verdict::Wrong("Two tries left".into())),
        // Whatever it wants more, there is nobody to answer.
        ("asks-again", WORD, Verdict::Broken),
        ("shows", WORD, Verdict::Broken),
        ("cannot-tell", WORD, Verdict::Broken),
        // That ends the helper, and not us.
        ("crashes", WORD, Verdict::Broken),
        ("plain", WORD, Verdict::Right),
    ] {
        service.be(mood);
        assert_eq!(try_it(&pam, &mut events, word), verdict, "{mood}: {word}");
    }
}

/// A module that waits for good is stopped, and the next try counts again.
#[test]
fn a_module_that_hangs_is_stopped() {
    let service = Service::new("hangs", &scrambled("word"));
    let (answers, mut events) = mailbox();
    let pam = service.pam_within(Duration::from_secs(2), answers);
    assert_eq!(try_it(&pam, &mut events, "word"), Verdict::Broken);
    let pid = fs::read_to_string(service.0.path().join("pid")).unwrap();
    let pid = Pid::from_raw(pid.parse().unwrap()).unwrap();
    assert!(test_kill_process(pid).is_err(), "the helper is still there");
    service.be("plain");
    assert_eq!(try_it(&pam, &mut events, "word"), Verdict::Right);
}

/// Then it pretends, as PAM would refuse everybody.
#[test]
fn without_a_service_it_is_not_ready() {
    let (answers, _events) = mailbox();
    assert!(!Service::none().pam(answers).ready());
}
