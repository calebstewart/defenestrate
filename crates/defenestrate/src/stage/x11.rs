//! What the world does with the windows of apps that need X11. Wayland apps play the satellite's
//! windows, and the test says what the X server would: whose each of them is, and whether its app is
//! there. That the real ones say so is up to `x11/satellite.rs`.

use super::{cards::*, troupe::Manner, *};
use crate::{
    little_app::Closing,
    x11::{Host, News, Ping, Shown},
};
use smithay::reexports::wayland_server::Resource;
use std::sync::{Arc, Mutex};

/// Hears which windows we ask after, and leaves it to the test to answer.
#[derive(Default)]
struct Server(Mutex<Vec<u32>>);

impl Ping for Server {
    fn ping(&self, window: u32) -> anyhow::Result<()> {
        self.0.lock().unwrap().push(window);
        Ok(())
    }
}

/// One that nobody asks anything.
pub(super) fn server() -> Arc<dyn Ping> {
    Arc::new(Server::default())
}

impl World {
    /// Have every window that opens from now on be that of an app that needs X11.
    fn with_x11(&mut self) -> Arc<Server> {
        let server = Arc::new(Server::default());
        self.stage.app.x11.stand_in(server.clone());
        server
    }

    /// The X server says that this process has a window on its screen.
    fn shown_by(&mut self, window: u32, pid: Option<u32>) {
        self.stage.app.x11_news(News::Shown(Shown {
            window,
            pid,
            class: Some("little-app".into()),
            title: Some("Window".into()),
        }));
    }

    /// The window that this app really opened. Nothing in the world goes by that, as it says
    /// nothing with the real satellite, so here it has to have found out the same.
    fn x11_window_of(&self, name: &str) -> &AppWindow {
        let (app, pid) = (&self.stage.app, self.process(name));
        let window = app.windows.iter().find(|window| {
            let client = window.toplevel().wl_surface().client().unwrap();
            let owner = client.get_credentials(&app.display).unwrap().pid;
            pid == u32::try_from(owner).ok()
        });
        let window = window.unwrap_or_else(|| panic!("{name} has no window"));
        assert_eq!(window.pid, pid, "{name} was mixed up");
        window
    }
}

/// On the wall if you start with it, to your hands if you ask, on the tablet, and from a card.
/// You only hear of it once the X server has said whose it is.
#[test]
fn x11_apps_go_where_others_do() {
    let cases = [
        ("first", ""),
        ("asked", "wait 200; key t; wait 100"),
        ("tablet", "wait 200; scroll 1; right-click; wait 700"),
        ("card", "wait 200"),
    ];
    alone(|| {
        each(&cases, |(what, steps)| {
            let little = install_little("Little", WAITS);
            let setting = World::at_home().with_real_apps().with_terminal(&little);
            let mut world = match *what {
                "first" => setting.and_start_with_it().open(),
                _ => setting.open(),
            };
            world.with_x11();
            world.steps(steps);
            if *what == "card" {
                world.pull_out("Little");
            }
            world.steps("wait 100; cue Little open");
            world.until("a window", |w| !w.stage.app.windows.is_empty());
            world.pass(ms(100));
            let window = &world.stage.app.windows[0];
            assert!(!world.holds(window) && !world.hangs(window), "{what}");
            assert_eq!(window.spot, Spot::Carried, "{what}: nobody knows yet");

            let pid = world.process("Little");
            world.shown_by(1, pid);
            world.steps("windows 1; wait 2500");
            let window = world.x11_window_of("Little");
            assert_eq!(world.hangs(window), *what == "first", "{what}");
            let held = matches!(*what, "asked" | "card");
            assert_eq!(world.holds(window), held, "{what}");
            let typing = world.stage.app.focused().map(|w| w.id) == Some(window.id);
            let on_tablet = window.spot == Spot::Tablet && typing;
            assert_eq!(on_tablet, *what == "tablet", "{what}");
            assert!(!world.bags(window), "{what}: in the bag");
        });
    });
}

/// Started from a terminal it drops into your bag, and knows from which room, as that terminal is
/// its parent.
#[test]
fn x11_apps_know_where_they_came_from() {
    alone(|| {
        let other = home().join("a");
        fs::create_dir(&other).unwrap();
        let terminal = install_little("Terminal", "");
        let setting = World::at_home().with_real_apps().with_terminal(&terminal);
        let mut world = setting.open();
        world.steps("wait 200; key t; windows 1; wait 700; look 40 0; key e; wait 700");
        world.click_on(Target::Door);
        world.arrive(&other);
        world.with_x11();
        world.steps("cue Terminal start other; wait 100");
        let pid = world.process("other");
        world.shown_by(1, pid);
        world.steps("windows 1; wait 600");
        let window = world.x11_window_of("other");
        assert!(world.bags(window));
        assert_eq!(window.from, Some(RoomId::from(home())));
    });
}

/// Where the X server never says whose it is, you get it all the same, a moment later.
#[test]
fn an_x11_app_that_nobody_knows_comes_too() {
    alone(|| {
        let mut world = World::at_home().open();
        world.with_x11();
        world.steps("key t; wait 100");
        let unsure = |world: &World| {
            let behind = world.stage.app.windows[0].behind.as_ref();
            behind.is_some_and(|behind| behind.is_unsure())
        };
        assert!(unsure(&world) && !world.bags(&world.stage.app.windows[0]));
        world.steps("wait 200; windows 1; wait 900");
        let window = &world.stage.app.windows[0];
        assert!(!unsure(&world) && world.bags(window));
    });
}

/// Two that open at the same time, one from a card and one from T. Each goes to
/// whoever asked for it, though they call themselves the same, and whether we hear first of the
/// windows or from the X server.
#[test]
fn x11_apps_do_not_mix_up_their_windows() {
    alone(|| {
        let orders = [["Card", "Terminal"], ["Terminal", "Card"]];
        let cases = orders.map(|order| [(order, false), (order, true)]);
        each(cases.as_flattened(), |(order, server_first)| {
            // A token would tell them apart.
            let set = format!("{WAITS}\nunset XDG_ACTIVATION_TOKEN");
            install_little("Card", &set);
            let terminal = install_little("Terminal", &set);
            let setting = World::at_home().with_real_apps().with_terminal(&terminal);
            let mut world = setting.open();
            world.with_x11();
            world.steps("wait 200");
            // The card hangs on the wall, and the terminal comes up on the tablet.
            world.pull_out("Card");
            world.steps("wait 100; key e; wait 100; scroll -1; right-click; wait 700");
            let windows = |world: &mut World| {
                for name in order {
                    world.steps(&format!("cue {name} open"));
                }
            };
            if !server_first {
                windows(&mut world);
            }
            for (name, window) in order.iter().zip(1..) {
                let pid = world.process(name);
                world.shown_by(window, pid);
            }
            if *server_first {
                windows(&mut world);
            }
            world.steps("windows 2; wait 2000");
            assert_eq!(world.x11_window_of("Terminal").spot, Spot::Tablet);
            world.steps("key right-ctrl; wait 700; scroll -1; wait 700");
            assert!(
                world.hangs(world.x11_window_of("Card")),
                "{order:?} {server_first}"
            );
        });
    });
}

/// The satellite says whose dialog one is, and that counts for more than where it comes from.
#[test]
fn dialogs_of_x11_apps_hang_on_their_windows() {
    alone(|| {
        let mut world = World::at_home().open();
        world.with_x11();
        world.steps("key t; wait 50");
        world.shown_by(1, None);
        // Nobody asked for it that we know of, so it is in the bag.
        world.steps("windows 1; wait 300; scroll -1; wait 700; key e; wait 500; click; wait 500");
        world.steps("type d; wait 400");
        world.steps("windows 2");
        let windows = &world.stage.app.windows;
        assert_eq!(windows[1].spot, Spot::Over(windows[0].id));
        let focused = world.stage.app.focused().map(|window| window.id);
        assert_eq!(focused, Some(windows[1].id));
        world.steps("type d; windows 1; key right-ctrl; wait 900; key q; windows 0");
    });
}

/// The satellite answers for an app that hangs. We ask the app, so that it keeps you in only
/// once. With the satellite hung, no app hears that it should close.
#[test]
fn a_hung_x11_app_is_left_behind_the_second_time() {
    let cases = [
        // What the satellite does, whether the app answers, and what comes of it.
        (Closing::Stays, false, "off"),
        (Closing::Stays, true, ""),
        (Closing::Hangs, true, "off"),
    ];
    alone(|| {
        each(&cases, |(closing, answers, wanted)| {
            let mut world = World::at_home().open();
            let server = world.with_x11();
            world.stage.troupe.manner.closing = *closing;
            world.steps("key t; wait 50");
            world.shown_by(7, None);
            world.steps("windows 1; wait 300; scroll -1; wait 700; key e; wait 700");
            for time in 1..=2 {
                world.click_on(Target::Button);
                world.steps("wait 700; click");
                let asked = || server.0.lock().unwrap().len();
                world.pass(ms(250));
                assert_eq!(
                    asked(),
                    time - 1,
                    "first it has to hear that it should close"
                );
                world.pass(ms(250));
                wait_for("a question for the app", || asked() == time);
                assert_eq!(*server.0.lock().unwrap(), vec![7; time]);
                if *answers {
                    world.stage.app.x11_news(News::Answers(7));
                }
                world.steps("wait 6000");
                if time == 1 {
                    assert_eq!(world.told(), "", "{closing:?}");
                    assert!(!world.stage.app.ending(), "{closing:?}: you stay");
                } else {
                    world.steps("wait 2500");
                }
            }
            assert_eq!(world.told(), *wanted, "{closing:?} {answers}");
        });
    });
}

/// The satellite goes by the scale it knows when it hears of a size. So it hears of a size once
/// more on a display where only the scale is another, and of the scale before that.
#[test]
fn x11_apps_hear_of_a_scale_before_their_size() {
    alone(|| {
        let displays = "--display 990x630 --display 1312x832@2";
        let mut world = World::at_home().with(displays).open();
        world.with_x11();
        world.stage.troupe.manner = Manner {
            noted: true,
            ..Manner::default()
        };
        world.steps("key t; wait 50");
        world.shown_by(1, None);
        world.steps("windows 1; wait 300; scroll -1; wait 900");
        world.look_at(Target::Display(2));
        let before = world.stage.troupe.apps[0].orders();
        world.steps("key e; wait 1500");
        let there = world.stage.troupe.apps[0].orders();
        assert_eq!(there[before.len()..], ["scale 2", "656x416"]);
        assert_eq!(world.stage.app.windows[0].pixels(), vec2(656.0, 416.0));
        world.steps("key e; wait 1500");
        let back = world.stage.troupe.apps[0].orders();
        assert_eq!(back[there.len()..], ["scale 1", "656x416"]);
    });
}
