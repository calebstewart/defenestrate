//! A D-Bus session bus for the apps in a nested run, apart from that of the desktop
//! outside. On it their notifications come to the beeper, and an app that runs
//! outside as well does not open its next window there.
//!
//! It starts no services when apps ask for them. The usual ones, such as a
//! keyring, are not made to run twice for the same user.
//!
//! A session of its own has yours instead: see `backend/tty/userbus.rs`.

use anyhow::{Context, Result, bail};
use rustix::{
    fs::{MemfdFlags, memfd_create},
    io::{FdFlags, fcntl_setfd},
    process::{Pid, Signal, kill_process, set_parent_process_death_signal},
};
use std::{
    env,
    fs::File,
    io::{BufRead, BufReader, Write},
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, process::CommandExt},
    },
    path::Path,
    process::{Child, Command, Stdio},
};

/// Which bus the apps in here talk to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Which {
    /// Yours. In a session it has the beeper, portals and your keyring. In a window it
    /// is that of the desktop outside, which then shows their notifications.
    #[value(alias = "outside")]
    User,
    /// One of their own, with the beeper but no portals or keyring.
    Own,
    /// None at all.
    None,
}

/// An address that no library can reach. Without any, they look for the usual
/// one.
pub const NOWHERE: &str = "disabled:";

pub struct Bus {
    daemon: Child,
    pub address: String,
}

/// A path as it goes into an address. None of it means anything to XML either.
pub fn escaped(path: &Path) -> String {
    let mut out = String::new();
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'-' | b'_' | b'/' | b'.' | b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' => {
                out.push(char::from(*byte));
            }
            _ => out.push_str(&format!("%{byte:02x}")),
        }
    }
    out
}

/// As open as session buses are: it is only for one user, who trusts their apps.
fn config(dir: &Path) -> String {
    let dir = escaped(dir);
    format!(
        r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:dir={dir}</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
  <limit name="max_connections_per_user">10000</limit>
  <limit name="max_match_rules_per_connection">50000</limit>
  <limit name="max_names_per_connection">50000</limit>
</busconfig>
"#
    )
}

/// However we end, this program does too. Start it from the main thread, as it goes
/// with the thread that did.
pub fn with_us(command: &mut Command) {
    // SAFETY: this is a plain system call, which is fine after a fork.
    unsafe {
        command.pre_exec(|| Ok(set_parent_process_death_signal(Some(Signal::TERM))?));
    }
}

impl Bus {
    pub fn start() -> Result<Bus> {
        let dir = env::var_os("XDG_RUNTIME_DIR").map(Into::into);
        let dir = dir.unwrap_or_else(env::temp_dir);
        // In memory, so that there is no file to leave behind.
        let mut file = File::from(memfd_create("bus.conf", MemfdFlags::CLOEXEC)?);
        file.write_all(config(&dir).as_bytes())?;

        let mut command = Command::new("dbus-daemon");
        command
            .arg(format!("--config-file=/proc/self/fd/{}", file.as_raw_fd()))
            .args(["--nofork", "--nopidfile", "--print-address=1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        with_us(&mut command);
        // SAFETY: this is a plain system call, which is fine after a fork.
        unsafe {
            command.pre_exec(move || Ok(fcntl_setfd(&file, FdFlags::empty())?));
        }
        let mut daemon = command.spawn().context("starting dbus-daemon")?;
        let mut address = String::new();
        if let Some(out) = daemon.stdout.take() {
            BufReader::new(out).read_line(&mut address)?;
        }
        let bus = Bus {
            daemon,
            address: address.trim().to_owned(),
        };
        if bus.address.is_empty() {
            bail!("dbus-daemon ended at once");
        }
        Ok(bus)
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        // Asked nicely, it removes its socket.
        if let Some(pid) = Pid::from_raw(self.daemon.id() as i32) {
            let _ = kill_process(pid, Signal::TERM);
        }
        let _ = self.daemon.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_what_an_address_cannot_hold() {
        assert_eq!(escaped(Path::new("/run/user/1000")), "/run/user/1000");
        assert_eq!(escaped(Path::new("/a b,<é>")), "/a%20b%2c%3c%c3%a9%3e");
    }
}
