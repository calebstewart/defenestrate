//! What a session of its own leaves to read when it does not start. Someone who
//! picked it on a login screen sees nothing else.

use std::{
    fs::{self, File},
    path::Path,
    process::Command,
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
