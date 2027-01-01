//! A D-Bus session bus for the apps in a nested run, apart from that of the desktop
//! outside. On it their notifications come to the beeper, and an app that runs
//! outside as well does not open its next window there.
//!
//! It starts no services when apps ask for them. The usual ones, such as a
//! keyring, are not made to run twice for the same user.
//!
//! A session of its own has yours instead: see `backend/tty/userbus.rs`.

#[cfg(test)]
pub mod fake;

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
    use super::{fake::Fake, *};
    use std::{
        collections::HashMap, future::poll_fn, pin::Pin, sync::mpsc, thread, time::Duration,
    };
    use zbus::{
        Connection, Message, OwnedFd,
        connection::Builder,
        export::futures_core::Stream,
        fdo::{DBusProxy, ReleaseNameReply, RequestNameFlags, RequestNameReply},
        interface,
        message::Type,
    };

    const NAME: &str = "art.calebstew.Name";
    const PATH: &str = "/here";

    #[test]
    fn escapes_what_an_address_cannot_hold() {
        assert_eq!(escaped(Path::new("/run/user/1000")), "/run/user/1000");
        assert_eq!(escaped(Path::new("/a b,<é>")), "/a%20b%2c%3c%c3%a9%3e");
    }

    /// The name of an error, without what it says.
    fn named(error: impl ToString) -> String {
        let error = error.to_string();
        error.split(':').next().unwrap().to_owned()
    }

    /// Somebody on the bus, and what has come in for them.
    struct Guest {
        bus: Connection,
        inbox: mpsc::Receiver<Message>,
    }

    struct Service;

    #[interface(name = "art.calebstew.Service")]
    impl Service {
        fn twice(&self, number: u32) -> u32 {
            number * 2
        }

        fn file(&self) -> OwnedFd {
            let mut file = tempfile::tempfile().unwrap();
            file.write_all(b"as it is").unwrap();
            std::os::fd::OwnedFd::from(file).into()
        }

        /// It never says anything.
        async fn stall(&self) {
            std::future::pending().await
        }
    }

    impl Guest {
        fn new(address: &str) -> Guest {
            let builder = Builder::address(address).serve_at(PATH, Service);
            // One that is made later could miss the first thing that the bus says.
            let stream = zbus::block_on(async { builder.build_message_stream().await });
            let mut stream = stream.unwrap();
            let bus = Connection::from(&stream);
            let (tell, inbox) = mpsc::channel();
            thread::spawn(move || {
                let mut next = || zbus::block_on(poll_fn(|cx| Pin::new(&mut stream).poll_next(cx)));
                while let Some(Ok(message)) = next() {
                    let _ = tell.send(message);
                }
            });
            Guest { bus, inbox }
        }

        fn name(&self) -> String {
            self.bus.unique_name().unwrap().to_string()
        }

        fn ask<T>(&self, ask: impl AsyncFnOnce(DBusProxy<'_>) -> T) -> T {
            zbus::block_on(async { ask(DBusProxy::new(&self.bus).await.unwrap()).await })
        }

        fn request(&self, flags: RequestNameFlags) -> RequestNameReply {
            let name = NAME.try_into().unwrap();
            self.ask(async |bus| bus.request_name(name, flags).await)
                .unwrap()
        }

        fn release(&self) -> ReleaseNameReply {
            let name = NAME.try_into().unwrap();
            self.ask(async |bus| bus.release_name(name).await).unwrap()
        }

        fn owner(&self) -> Result<String, String> {
            let name = NAME.try_into().unwrap();
            let owner = self.ask(async |bus| bus.get_name_owner(name).await);
            owner.map(|name| name.to_string()).map_err(named)
        }

        fn listen(&self, rule: &str) {
            let rule = rule.try_into().unwrap();
            self.ask(async |bus| bus.add_match_rule(rule).await)
                .unwrap();
        }

        /// What the bus says when one asks somebody this, or the name of the error.
        fn call(&self, to: &str, what: &str, body: &[u32]) -> Result<Message, String> {
            let (to, from) = (Some(to), Some("art.calebstew.Service"));
            let reply = zbus::block_on(async {
                match body {
                    [number] => self.bus.call_method(to, PATH, from, what, number).await,
                    _ => self.bus.call_method(to, PATH, from, what, &()).await,
                }
            });
            reply.map_err(named)
        }

        fn signal(&self, to: Option<&str>, path: &str, word: &str) {
            let body = (word,);
            let sent = (self.bus).emit_signal(to, path, "art.calebstew.News", "Word", &body);
            zbus::block_on(sent).unwrap();
        }

        /// The next signal: its name, and the words in it.
        fn hear(&self) -> Vec<String> {
            loop {
                let message = self.inbox.recv_timeout(Duration::from_secs(20));
                let message = message.expect("nothing comes");
                if message.message_type() != Type::Signal {
                    continue;
                }
                let header = message.header();
                let mut all = vec![header.member().unwrap().to_string()];
                let body = message.body();
                match body.deserialize::<(String, String, String)>() {
                    Ok((name, old, new)) => all.extend([name, old, new]),
                    Err(_) => all.push(body.deserialize::<(String,)>().unwrap().0),
                }
                return all;
            }
        }
    }

    /// What we rely on, of any bus. The real one keeps the other honest, and is asked with the
    /// configuration that we give it.
    fn converse(address: &str) {
        let (ada, bob, cat) = (
            Guest::new(address),
            Guest::new(address),
            Guest::new(address),
        );
        let none = String::new;
        let error = |name: &str| format!("org.freedesktop.DBus.Error.{name}");
        // Everybody is told their own name.
        for guest in [&ada, &bob, &cat] {
            assert_eq!(guest.hear(), ["NameAcquired", &guest.name()]);
        }
        cat.listen(&format!(
            "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{NAME}'"
        ));
        let passes = |old: &str, new: &str| {
            assert_eq!(cat.hear(), ["NameOwnerChanged", NAME, old, new]);
        };

        // One has it, and the next waits for it.
        assert_eq!(ada.owner(), Err(error("NameHasNoOwner")));
        let waits = RequestNameFlags::empty();
        assert_eq!(ada.request(waits), RequestNameReply::PrimaryOwner);
        assert_eq!(ada.hear(), ["NameAcquired", NAME]);
        passes("", &ada.name());
        assert_eq!(ada.request(waits), RequestNameReply::AlreadyOwner);
        let now = RequestNameFlags::DO_NOT_QUEUE;
        assert_eq!(bob.request(now), RequestNameReply::Exists);
        assert_eq!(bob.request(waits), RequestNameReply::InQueue);
        // Nobody takes what is not to be taken.
        let takes = RequestNameFlags::REPLACE_EXISTING;
        assert_eq!(bob.request(takes), RequestNameReply::InQueue);
        assert_eq!(cat.owner(), Ok(ada.name()));
        assert_eq!(cat.release(), ReleaseNameReply::NotOwner);
        assert_eq!(ada.release(), ReleaseNameReply::Released);
        assert_eq!(ada.hear(), ["NameLost", NAME]);
        assert_eq!(bob.hear(), ["NameAcquired", NAME]);
        passes(&ada.name(), &bob.name());

        // And one that lets it be taken has it back later.
        assert_eq!(
            bob.request(RequestNameFlags::ALLOW_REPLACEMENT),
            RequestNameReply::AlreadyOwner
        );
        assert_eq!(ada.request(takes), RequestNameReply::PrimaryOwner);
        assert_eq!(bob.hear(), ["NameLost", NAME]);
        assert_eq!(ada.hear(), ["NameAcquired", NAME]);
        passes(&bob.name(), &ada.name());

        // Calls go to a name or to a number, with who it was, and with files.
        for to in [NAME, &ada.name()] {
            let reply = cat.call(to, "Twice", &[21]).unwrap();
            assert_eq!(reply.body().deserialize::<u32>().unwrap(), 42);
            assert_eq!(reply.header().sender().unwrap().as_str(), ada.name());
        }
        let reply = cat.call(NAME, "File", &[]).unwrap();
        let file: OwnedFd = reply.body().deserialize().unwrap();
        let mut file = File::from(std::os::fd::OwnedFd::from(file));
        let mut text = none();
        std::io::Seek::rewind(&mut file).unwrap();
        std::io::Read::read_to_string(&mut file, &mut text).unwrap();
        assert_eq!(text, "as it is");
        let refused = |to: &str, what: &str| cat.call(to, what, &[]).unwrap_err();
        assert_eq!(refused(NAME, "Nothing"), error("UnknownMethod"));
        assert_eq!(refused("no.such.Service", "Twice"), error("ServiceUnknown"));
        assert_eq!(refused(":1.99999", "Twice"), error("ServiceUnknown"));
        assert_eq!(
            refused("org.freedesktop.DBus", "Twice"),
            error("UnknownInterface")
        );

        // Who is behind a name.
        let pid = async |bus: DBusProxy<'_>| {
            let name = NAME.try_into().unwrap();
            bus.get_connection_unix_process_id(name).await.unwrap()
        };
        assert_eq!(cat.ask(pid), std::process::id());

        // Signals go to those who listen for them, or to one alone.
        bob.listen(&format!("type='signal',sender='{NAME}',path='/a'"));
        ada.signal(None, "/b", "not for that path");
        cat.signal(None, "/a", "not from that one");
        ada.signal(None, "/a", "for who listens");
        ada.signal(Some(&bob.name()), "/b", "for you");
        assert_eq!(bob.hear(), ["Word", "for who listens"]);
        assert_eq!(bob.hear(), ["Word", "for you"]);

        // What is for services.
        let all = HashMap::from([("WAYLAND_DISPLAY", "wayland-7")]);
        cat.ask(async |bus| bus.update_activation_environment(all).await)
            .unwrap();

        // Whoever goes loses it, and whoever waits for their answer hears that.
        cat.listen("type='signal',member='NameOwnerChanged',arg2=''");
        let (to, asks) = (ada.name(), cat.bus.clone());
        let gone = thread::spawn(move || {
            let (to, from) = (Some(to.as_str()), Some("art.calebstew.Service"));
            let reply = asks.call_method(to, PATH, from, "Stall", &());
            zbus::block_on(reply).unwrap_err()
        });
        // It is there once it answers what came after it.
        while !gone.is_finished() && ada.stalls() == 0 {
            thread::yield_now();
        }
        let left = ada.name();
        zbus::block_on(ada.bus.close()).unwrap();
        assert_eq!(named(gone.join().unwrap()), error("NoReply"));
        assert_eq!(bob.hear(), ["NameAcquired", NAME]);
        passes(&left, &bob.name());
        assert_eq!(cat.hear(), ["NameOwnerChanged", &left, &left, ""]);
    }

    impl Guest {
        /// How many calls have come in that it never answers.
        fn stalls(&self) -> usize {
            let stall = |m: &Message| m.header().member().is_some_and(|name| name == "Stall");
            self.inbox.try_iter().filter(stall).count()
        }
    }

    #[test]
    fn our_bus_does_what_we_rely_on() {
        let bus = match Bus::start() {
            Ok(bus) => bus,
            // Elsewhere than in `nix develop` there may be no dbus-daemon.
            Err(_) if env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_none() => return,
            Err(error) => panic!("{error:#}"),
        };
        converse(&bus.address);
    }

    #[test]
    fn the_bus_for_tests_does_the_same() {
        let bus = Fake::start();
        converse(&bus.address);
        assert_eq!(bus.environment()["WAYLAND_DISPLAY"], "wayland-7");
    }
}
