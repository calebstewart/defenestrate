//! An app that sends notifications, over the bus that a run of the program
//! made for its apps. It never sees yours: the address comes from a terminal
//! in there.

use std::{
    collections::HashMap,
    fs,
    future::poll_fn,
    path::Path,
    pin::Pin,
    thread::sleep,
    time::{Duration, Instant},
};
use zbus::{
    Connection, MessageStream, Variant, connection::Builder, export::futures_core::Stream,
    message::Type,
};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// Make a terminal that notes down the address, and return its command. Its
/// window is red.
pub fn terminal(tmp: &Path) -> String {
    let script = format!(
        "echo \"$DBUS_SESSION_BUS_ADDRESS\" > '{0}/part'; mv '{0}/part' '{0}/address'
         exec foot --config=/dev/null --override=colors-dark.background=ff0000",
        tmp.display()
    );
    fs::write(tmp.join("terminal"), script).unwrap();
    format!("sh {}/terminal", tmp.display())
}

pub struct Notifier {
    connection: Connection,
    inbox: MessageStream,
}

/// What came of a message: a signal's name, the message's number and the rest.
pub type Heard = (String, u32, String);

impl Notifier {
    /// Once the terminal has started. `None` if it never does.
    pub fn new(tmp: &Path) -> Option<Notifier> {
        // The program may have to wait for its turn.
        let end = Instant::now() + Duration::from_secs(300);
        let address = loop {
            match fs::read_to_string(tmp.join("address")) {
                Ok(address) => break address,
                Err(_) if Instant::now() > end => return None,
                Err(_) => sleep(Duration::from_millis(20)),
            }
        };
        let address = address.trim().to_owned();
        assert!(address.starts_with("unix:path="), "{address:?}");
        let connection =
            zbus::block_on(async { Builder::address(address.as_str()).build().await }).unwrap();
        let inbox = MessageStream::from(&connection);
        Some(Notifier { connection, inbox })
    }

    /// Returns the message's number.
    pub fn notify(
        &self,
        replaces: u32,
        (summary, body): (&str, &str),
        actions: &[&str],
        hints: &[(&str, Variant<'_>)],
        timeout: i32,
    ) -> u32 {
        let hints: HashMap<&str, &Variant<'_>> = hints.iter().map(|(k, v)| (*k, v)).collect();
        let (app, icon) = ("Test", "");
        let body = (app, replaces, icon, summary, body, actions, hints, timeout);
        let reply = zbus::block_on(self.connection.call_method(
            Some(NAME),
            PATH,
            Some(NAME),
            "Notify",
            &body,
        ));
        reply.unwrap().body().deserialize().unwrap()
    }

    /// True if there was such a message.
    pub fn close(&self, id: u32) -> bool {
        let body = (id,);
        let call =
            self.connection
                .call_method(Some(NAME), PATH, Some(NAME), "CloseNotification", &body);
        zbus::block_on(call).is_ok()
    }

    /// Wait for the next signal. `None` once the program has ended.
    pub fn hear(&mut self) -> Option<Heard> {
        loop {
            let next = poll_fn(|cx| Pin::new(&mut self.inbox).poll_next(cx));
            let message = zbus::block_on(next)?.ok()?;
            let header = message.header();
            let ours = header.interface().is_some_and(|i| i.as_str() == NAME);
            if header.message_type() != Type::Signal || !ours {
                continue;
            }
            let name = header.member()?.to_string();
            let body = message.body();
            return Some(match body.deserialize::<(u32, String)>() {
                Ok((id, rest)) => (name, id, rest),
                Err(_) => {
                    let (id, reason) = body.deserialize::<(u32, u32)>().unwrap();
                    (name, id, reason.to_string())
                }
            });
        }
    }
}
