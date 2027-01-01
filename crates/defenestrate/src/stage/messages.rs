//! Notifications, as apps send them over a bus and hear what became of them. The bus is the one
//! for tests, and the app is played right here.

use super::*;
use crate::{app::Aimed, bus::fake::Fake};
use std::{collections::HashMap, future::poll_fn, pin::Pin, sync::mpsc, thread};
use zbus::{
    Connection, MessageStream, Variant, connection::Builder, export::futures_core::Stream,
    message::Type,
};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// Read the first message, and take its first or its second choice.
const GO: &str = "key enter; key enter";
const FETCH: &str = "key enter; key down; key enter";

/// What came of a message: a signal's name, the message's number and the rest.
type Heard = (String, u32, String);

/// An app that sends notifications.
struct Notifier {
    connection: Connection,
    inbox: mpsc::Receiver<Heard>,
}

impl Notifier {
    fn new(bus: &Fake) -> Notifier {
        let builder = Builder::address(&*bus.address);
        let connection = zbus::block_on(async { builder.build().await }).unwrap();
        let mut stream = MessageStream::from(&connection);
        let (tell, inbox) = mpsc::channel();
        thread::spawn(move || {
            let mut next = || zbus::block_on(poll_fn(|cx| Pin::new(&mut stream).poll_next(cx)));
            while let Some(Ok(message)) = next() {
                let header = message.header();
                let ours = header.interface().is_some_and(|name| name == NAME);
                if header.message_type() != Type::Signal || !ours {
                    continue;
                }
                let name = header.member().unwrap().to_string();
                let body = message.body();
                let heard = match body.deserialize::<(u32, String)>() {
                    Ok((id, rest)) => (name, id, rest),
                    Err(_) => {
                        let (id, reason) = body.deserialize::<(u32, u32)>().unwrap();
                        (name, id, reason.to_string())
                    }
                };
                let _ = tell.send(heard);
            }
        });
        Notifier { connection, inbox }
    }

    /// Returns the message's number.
    fn notify(
        &self,
        replaces: u32,
        summary: &str,
        actions: &[&str],
        hints: &[(&str, Variant<'_>)],
        timeout: i32,
    ) -> u32 {
        let hints: HashMap<&str, &Variant<'_>> = hints.iter().map(|(k, v)| (*k, v)).collect();
        let (app, icon, text) = ("Test", "", "");
        let body = (app, replaces, icon, summary, text, actions, hints, timeout);
        let (to, connection) = (Some(NAME), &self.connection);
        let reply = zbus::block_on(connection.call_method(to, PATH, to, "Notify", &body));
        reply.unwrap().body().deserialize().unwrap()
    }

    /// Send one from the app whose windows are here.
    fn notify_done(&self) -> u32 {
        let entry = [("desktop-entry", "little-app".into())];
        self.notify(0, "Done", &[], &entry, -1)
    }

    /// True if there was such a message.
    fn close(&self, id: u32) -> bool {
        let (to, connection) = (Some(NAME), &self.connection);
        let body = (id,);
        let call = connection.call_method(to, PATH, to, "CloseNotification", &body);
        zbus::block_on(call).is_ok()
    }

    fn hear(&self) -> Heard {
        let heard = self.inbox.recv_timeout(PATIENCE);
        heard.expect("the app hears nothing")
    }

    fn quit(self) {
        zbus::block_on(self.connection.close()).unwrap();
    }
}

fn closed(id: u32, why: &str) -> Heard {
    ("NotificationClosed".into(), id, why.into())
}

impl World {
    /// Put the beeper on a bus.
    fn plug_in(&mut self) -> Fake {
        let bus = Fake::start();
        self.stage.app.belt.answer_on(&bus.address);
        bus
    }

    /// Hear what threads and the bus have to say until this is so. The clock stands still.
    fn hear(&mut self, what: &str, is: impl Fn(&World) -> bool) {
        wait_for(what, || {
            self.stage.listen().unwrap();
            is(self)
        });
    }

    /// Have an app send a message from its window here, and quit.
    fn hear_from_window(&mut self, bus: &Fake) {
        let app = Notifier::new(bus);
        let id = app.notify_done();
        self.hear("the message", |w| w.stage.app.messages() == 1);
        app.quit();
        self.hear("the app to leave", |w| w.stage.app.belt.is_over(id));
    }
}

/// The whole protocol.
#[test]
fn apps_hear_what_becomes_of_their_messages() {
    alone(|| {
        let mut world = World::at_home().open();
        let bus = world.plug_in();
        let app = Notifier::new(&bus);

        let first = app.notify(0, "One", &[], &[], -1);
        assert_eq!(app.notify(first, "Two", &[], &[], -1), first);
        world.hear("one message", |w| w.stage.app.messages() == 1);
        assert!(app.close(first));
        assert_eq!(app.hear(), closed(first, "3"));
        assert!(!app.close(first), "it is gone");
        world.hear("no message", |w| w.stage.app.messages() == 0);

        let short = app.notify(0, "Passing", &[], &[("transient", true.into())], 50);
        world.hear("a short one", |w| w.stage.app.messages() == 1);
        world.pass(ms(40));
        assert_eq!(world.stage.app.messages(), 1);
        world.pass(ms(40));
        assert_eq!(app.hear(), closed(short, "1"));

        let actions = ["default", "", "reply", "Reply", "later", "Later"];
        let ada = app.notify(0, "Ada", &actions, &[], -1);
        let bob = app.notify(0, "Bob", &[], &[], 0);
        assert!(first < short && short < ada && ada < bob);
        world.hear("two messages", |w| w.stage.app.messages() == 2);

        // You delete the newest and choose the first action of the other.
        world.steps("key r; wait 600; key delete; wait 100");
        assert_eq!(app.hear(), closed(bob, "2"));
        world.steps("key down; wait 100; key enter; wait 500");
        let (signal, id, token) = app.hear();
        assert_eq!((signal.as_str(), id), ("ActivationToken", ada));
        assert!(!token.is_empty());
        assert_eq!(app.hear(), ("ActionInvoked".into(), ada, "reply".into()));
        assert_eq!(app.hear(), closed(ada, "2"));
    });
}

/// From another room, a message takes you to its app's window, or brings that
/// to you. That the app has gone by then changes nothing.
#[test]
fn a_message_leads_to_its_window() {
    alone(|| {
        let other = home().join("a");
        fs::create_dir(&other).unwrap();
        for (choose, goes) in [(GO, true), (FETCH, false)] {
            let mut world = World::at_home().open();
            let bus = world.plug_in();
            world.steps("key t; windows 1; wait 700; look 40 0; key e; wait 700");
            world.hear_from_window(&bus);
            world.click_on(Target::Door);
            world.arrive(&other);
            world.steps("windows 0");
            world.steps(&format!("key r; wait 700; {choose}; wait 100"));
            world.arrive(&if goes { home() } else { other.clone() });
            world.steps("windows 1; wait 1200");

            let app = &world.stage.app;
            let window = &app.windows[0];
            // Right in front of you, or only in the corner where you hold it.
            let ahead = matches!(app.aimed(), Some(Aimed::Window(id, _)) if id == window.id);
            assert_eq!((ahead, world.hangs(window)), (goes, goes));
            assert_eq!(world.holds(window), !goes);
        }
    });
}

/// Also to a workspace whose gun is back on the rack.
#[test]
fn a_message_leads_into_a_workspace() {
    alone(|| {
        let second = RoomId::Workspace(workspace(2));
        let mut world = World::at_home().open();
        let bus = world.plug_in();
        world.take_gun(2);
        world.steps("look 60 0");
        world.fire();
        world.click_on(Target::Portal);
        world.arrive_in(&second);
        world.steps("key t; windows 1; wait 700; key e");
        world.hear_from_window(&bus);
        world.steps("wait 700");
        world.click_on(Target::WayOut);
        world.arrive(&home());
        world.click_on(Target::Gun(2));
        world.steps("wait 700");
        assert!(!world.holds_gun(2));
        world.steps(&format!("key r; wait 700; {GO}"));
        world.arrive_in(&second);
        world.steps("windows 1; wait 500");
        world.click_on(Target::WayOut);
        world.arrive(&home());
    });
}

/// The window on a monitor stays there while you are elsewhere. A message
/// from its app takes you behind the chair, or brings you the window.
#[test]
fn a_message_leads_to_a_monitor() {
    alone(|| {
        let other = home().join("a");
        fs::create_dir(&other).unwrap();
        for (choose, goes) in [(GO, true), (FETCH, false)] {
            let displays = "--display 990x630 --display 656x416";
            let mut world = World::at_home().with(displays).open();
            let bus = world.plug_in();
            world.steps("key t; windows 1; wait 900");
            world.look_at(Target::Display(2));
            world.steps("key e; wait 700");
            world.hear_from_window(&bus);
            world.click_on(Target::Door);
            world.arrive(&other);
            world.steps("windows 0");
            world.steps(&format!("key r; wait 700; {choose}; wait 100"));
            world.arrive(&if goes { home() } else { other.clone() });
            world.steps("windows 1; wait 1200");

            let app = &world.stage.app;
            let window = &app.windows[0];
            let ahead = matches!(app.aimed(), Some(Aimed::Window(id, _)) if id == window.id);
            assert_eq!((ahead, world.holds(window)), (goes, !goes));
            let on_display = matches!(window.spot, Spot::Display(_));
            assert_eq!(on_display, goes);
            if goes {
                world.steps("click; wait 900");
                let focused = world.stage.app.focused().map(|window| window.id);
                assert_eq!(focused, Some(world.stage.app.windows[0].id));
            }
        }
    });
}

/// What the program itself has to say comes among those of apps, and is taken back alone.
#[test]
fn a_low_battery_warns_among_messages_of_apps() {
    alone(|| {
        let log = place().join("log");
        let log = log.to_str().unwrap();
        let mut world = World::at_home()
            .with(&format!("--battery 16 --sound-log {log}"))
            .open();
        let bus = world.plug_in();
        world.steps(
            "wait 300; messages 0; battery 15; messages 1; battery 14; wait 200; messages 1;
             battery 5; wait 200; messages 1; battery 4; wait 200; messages 1",
        );
        let app = Notifier::new(&bus);
        app.notify(0, "Hello", &[], &[("suppress-sound", true.into())], -1);
        world.hear("the app's", |w| w.stage.app.messages() == 2);
        world.steps(
            "battery 4 charging; wait 200; messages 1; battery 4; wait 200; messages 2;
             battery 80; wait 200; messages 1",
        );
        let sounds = fs::read_to_string(log).unwrap();
        let beeps = sounds.lines().filter(|line| line.contains("beep"));
        assert_eq!(beeps.count(), 2, "{sounds}");
    });
}
