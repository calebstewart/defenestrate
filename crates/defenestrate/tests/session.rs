//! What a session of its own leaves to read when it does not start. Someone who
//! picked it on a login screen sees nothing else.

use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

/// Fail to start, and return the log.
fn log_of(state: &Path, args: &[&str], desktop: Option<&str>) -> String {
    let mut command = Command::new(env!("CARGO_BIN_EXE_defenestrate"));
    command
        .arg("--session")
        .args(args)
        .env("HOME", state)
        .env("XDG_STATE_HOME", state)
        .env_remove("WAYLAND_DISPLAY");
    if let Some(desktop) = desktop {
        command.env("WAYLAND_DISPLAY", desktop);
    }
    let out = command.output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let log = fs::read_to_string(state.join("defenestrate/session.log")).unwrap();
    // Whoever started it from a terminal reads it there.
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(said.contains("The log is in"), "{said}");
    log
}

#[test]
fn a_desktop_that_is_there_already_is_in_the_log() {
    let state = tempfile::tempdir().unwrap();
    let log = log_of(state.path(), &[], Some("wayland-7"));
    assert!(log.contains("there is a desktop here already"), "{log}");
}

#[test]
fn a_mistake_in_the_arguments_is_in_the_log() {
    let state = tempfile::tempdir().unwrap();
    // The desktop is only there so that it can never really start.
    let log = log_of(state.path(), &["--skale", "2"], Some("wayland-7"));
    assert!(log.contains("unexpected argument '--skale'"), "{log}");
}

#[test]
fn asking_for_help_is_no_mistake() {
    let state = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_defenestrate"))
        .args(["--session", "--help"])
        .env("XDG_STATE_HOME", state.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(!state.path().join("defenestrate").exists());
}

#[test]
fn a_running_session_keeps_its_log() {
    let state = tempfile::tempdir().unwrap();
    let dir = state.path().join("defenestrate");
    fs::create_dir(&dir).unwrap();
    let path = dir.join("session.log");
    fs::write(&path, "still running").unwrap();
    // As the session does.
    let session = File::open(&path).unwrap();
    session.try_lock().unwrap();
    for args in [&["--session"][..], &["--session", "--skale"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_defenestrate"))
            .args(args)
            .env("XDG_STATE_HOME", state.path())
            .env("WAYLAND_DISPLAY", "wayland-7")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stderr.starts_with(b"Error: "));
        assert_eq!(fs::read_to_string(&path).unwrap(), "still running");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    }
}

/// Start one of the processes that a session has beside it, and give it this to read.
fn beside(part: &str, input: &[u8]) -> Output {
    let nobody = tempfile::tempdir().unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_defenestrate"))
        .arg(part)
        .env("HOME", nobody.path())
        .env("XDG_STATE_HOME", nobody.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = process.stdin.take().unwrap();
    pipe.write_all(input).unwrap();
    drop(pipe);
    let output = process.wait_with_output().unwrap();
    // Neither of them has a log of its own.
    assert_eq!(fs::read_dir(nobody.path()).unwrap().count(), 0);
    output
}

/// What it does with that is in the tests of `userbus.rs`.
#[test]
fn the_program_is_its_own_broom() {
    let idle = beside("--sweep-up", b"");
    assert!(idle.status.success());
    assert!(idle.stdout.is_empty() && idle.stderr.is_empty());
    let lost = beside("--sweep-up", b"unix:path=/nowhere\nwayland-77");
    let said = String::from_utf8(lost.stderr).unwrap();
    assert!(said.contains("reaching your bus"), "{said}");
}

/// What it does with one that PAM would take is in the tests of `pam.rs`. This one is too
/// long, so that it never asks the PAM of this computer.
#[test]
fn the_program_checks_passwords_when_told_to() {
    let output = beside("--check-password", &[b'x'; 600]);
    assert_eq!(output.status.code(), Some(12));
    let said = String::from_utf8(output.stdout).unwrap();
    assert!(said.contains("reading the password"), "{said}");
    assert!(output.stderr.is_empty());
}

/// It is read once there is a world, after the screens in a session. Without a desktop
/// around it, the same goes wrong in a headless run.
#[test]
fn a_wrong_keyboard_layout_is_named() {
    let home = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_defenestrate"))
        .args(["--headless", "--no-terminal", "--clock", "steps"])
        .env("HOME", home.path())
        .env("XDG_DATA_HOME", home.path())
        .env("XDG_CACHE_HOME", home.path())
        .env("XDG_RUNTIME_DIR", home.path())
        .env("XKB_DEFAULT_LAYOUT", "nonsense")
        .env("LP_NUM_THREADS", "1")
        .output()
        .unwrap();
    let said = String::from_utf8(output.stderr).unwrap();
    let must = std::env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_some();
    if said.contains("EGL without a display") && !must {
        return eprintln!("skipped: {said}");
    }
    assert_eq!(output.status.code(), Some(1), "{said}");
    assert!(said.contains("loading the keyboard layout"), "{said}");
}
