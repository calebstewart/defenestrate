//! Finding networks with the antenna on the roof. The radio only pretends, and every
//! password is the same word.

use super::*;
use crate::{
    backend::headless::Airwaves,
    tuner::{Deed, Link, News, Stage as Step, Why},
};
use defenestrate_world::sky::Net;

const KNOWN: &str = "88 known password: Home\n47 known password: Office\n30 known: Café\n";
const STRANGE: &str = "70 password: Theirs\n60: Open\n50 account: Work\n9: Faint\n";

fn heard(sky: &str) -> Setting {
    let file = place().join("sky");
    fs::write(&file, sky).unwrap();
    World::at_home().with(&format!("--sky {}", file.display()))
}

fn everything() -> Setting {
    heard(&format!("{KNOWN}{STRANGE}"))
}

/// Up on the roof, and beside the antenna.
fn beside(setting: Setting) -> World {
    let mut world = setting.open();
    world.click_on(Target::Hatch);
    world.arrive_in(&RoomId::Roof);
    world.face(std::f32::consts::FRAC_PI_2, 0.0);
    world.steps("key w 900; wait 100");
    world
}

/// With its handles in your hands.
fn holding(setting: Setting) -> World {
    let mut world = beside(setting);
    world.click_on(Target::Antenna);
    world.until("its handles", |w| w.stage.app.antenna_turns());
    world.pass(ms(800));
    world
}

impl World {
    fn radio(&self) -> &Airwaves {
        self.stage.cast.airwaves.as_ref().unwrap()
    }

    fn wishes(&self) -> Vec<String> {
        let told = self.radio().told();
        told.into_iter().filter(|what| what != "scan").collect()
    }

    fn net(&self, name: &str) -> Net {
        let all = &self.stage.app.sky().balloons;
        let balloon = all.iter().find(|b| b.net.name() == name);
        balloon.unwrap_or_else(|| panic!("no {name}")).net.clone()
    }

    fn turn_to(&mut self, az: f32, el: f32) {
        self.stage.app.camera.yaw = az.to_radians() + std::f32::consts::FRAC_PI_2;
        self.stage.app.camera.pitch = el.to_radians();
        self.stage.app.turn_antenna();
        self.pass(ms(50));
    }

    fn point_at_net(&mut self, name: &str) {
        let net = self.net(name);
        let balloon = self.stage.app.sky().find_net(&net).unwrap();
        let (az, el) = (balloon.az, balloon.el);
        self.turn_to(az, el);
    }

    fn click_net(&mut self, name: &str) {
        self.point_at_net(name);
        self.click();
        self.pass(ms(400));
    }

    /// What it is on, once it is.
    fn on(&self) -> Option<String> {
        match self.stage.app.link() {
            Link::On { net, .. } => Some(net.name()),
            _ => None,
        }
    }

    fn hint(&self) -> String {
        let captions = self.seen().1.captions;
        let last = captions.last().map(|sign| sign.text.lines[0].0.clone());
        last.unwrap_or_default()
    }

    /// Every word in the picture.
    fn words(&self) -> String {
        let contents = self.seen().1;
        let signs = contents.signs.iter().chain(&contents.captions);
        let words = signs.flat_map(|sign| sign.text.lines.iter().map(|line| line.0.clone()));
        words.collect::<Vec<_>>().join("|")
    }
}

/// One of yours takes a click, the next drops the first, and the empty sky all of them.
#[test]
fn a_click_connects_and_the_empty_sky_disconnects() {
    alone(|| {
        let mut world = holding(everything());
        world.point_at_net("Home");
        assert_eq!(world.hint(), "Click to connect to “Home”");
        world.click_net("Home");
        assert_eq!(world.on().as_deref(), Some("Home"));
        assert_eq!(world.notice(), "You are on “Home”");
        // A second click changes nothing.
        world.click();
        world.click_net("Office");
        assert_eq!(world.on().as_deref(), Some("Office"));
        world.turn_to(0.0, 80.0);
        world.pass(ms(7000));
        assert_eq!(world.hint(), "Click to disconnect from “Office”");
        world.click();
        world.pass(ms(100));
        assert_eq!(world.stage.app.link(), &Link::None);
        assert_eq!(world.notice(), "Disconnected from “Office”");
        world.click();
        world.pass(ms(100));
        let told = ["held", "join Home", "join Office", "leave"];
        assert_eq!(world.wishes(), told);
    });
}

/// Aiming badly never costs you your network, nor does looking at your feet.
#[test]
fn a_near_miss_does_nothing() {
    alone(|| {
        let mut world = holding(everything());
        world.click_net("Home");
        let balloon = world.stage.app.sky().find_net(&world.net("Home")).unwrap();
        let (az, el) = (balloon.az, balloon.el);
        for (at, words) in [
            (el - 5.5, "Point at it, or well away from it"),
            (-5.0, "Point it at the sky"),
        ] {
            world.turn_to(az, at);
            world.click();
            world.pass(ms(100));
            assert_eq!(world.notice(), words);
            assert_eq!(world.on().as_deref(), Some("Home"));
        }
    });
}

/// It says what it is at, and you need not stay for it.
#[test]
fn you_need_not_wait_for_it() {
    alone(|| {
        let mut world = holding(everything());
        world.steps("sky slow 5000");
        world.click_net("Home");
        let home = world.net("Home");
        assert_eq!(world.stage.app.link(), &Link::Joining(home, Step::Knocking));
        assert_eq!(world.hint(), "Connecting to “Home”");
        world.steps("key esc; wait 600");
        world.click_on(Target::Hatch);
        world.until("being down", |w| w.stage.app.room.home.is_some());
        world.until("the network", |w| w.on().is_some());
        world.pass(ms(50));
        assert_eq!(world.notice(), "You are on “Home”");
    });
}

/// Something else means the first counts no more.
#[test]
fn you_may_change_your_mind() {
    alone(|| {
        let mut world = holding(everything());
        world.steps("sky slow 3000");
        world.click_net("Home");
        world.click_net("Office");
        world.until("the second", |w| w.on().is_some());
        assert_eq!(world.on().as_deref(), Some("Office"));
        world.pass(ms(5000));
        assert_eq!(world.on().as_deref(), Some("Office"));
    });
}

/// The words say why, wherever you are by then.
#[test]
fn it_says_why_it_did_not_work() {
    alone(|| {
        let mut world = holding(everything());
        for (how, words) in [
            ("far", "“Home” is too far away now"),
            ("no address", "“Home” let you in but gave you no address"),
            ("broken", "Could not connect to “Home”. The log says why"),
            ("refuses", "You were not allowed to change the network"),
        ] {
            world.steps(&format!("sky {how}"));
            world.click_net("Home");
            assert_eq!(world.notice(), words);
            assert_eq!(world.on(), None);
        }
        world.steps("sky fine; sky on Office");
        world.pass(ms(100));
        world.steps("sky refuses");
        world.turn_to(0.0, 80.0);
        world.click();
        world.pass(ms(100));
        assert_eq!(world.notice(), "You were not allowed to change that");
        assert_eq!(
            world.on().as_deref(),
            Some("Office"),
            "what is so, not what you asked"
        );
    });
}

/// Typed on the tag, which comes back if it is wrong, with what you typed.
#[test]
fn a_new_network_takes_a_password() {
    alone(|| {
        let mut world = holding(everything());
        world.click_net("Theirs");
        assert_eq!(world.stage.app.on_tag(), Some((0, false)));
        assert_eq!(world.wishes(), ["held"], "nothing was asked yet");
        // The mouse does nothing meanwhile.
        let points = world.stage.app.antenna_points();
        world.steps("look 300 100; click");
        assert_eq!(world.stage.app.antenna_points(), points);
        world.steps("type short; key enter; wait 100");
        assert_eq!(world.notice(), "It takes 8 characters or more");
        assert_eq!(
            world.stage.app.on_tag(),
            Some((5, false)),
            "you may type on"
        );
        world.steps("key esc; type balloonz; key enter; wait 600");
        assert_eq!(world.stage.app.on_tag(), Some((8, true)), "it is back");
        assert_eq!(world.on(), None);
        world.steps("key backspace; type s; key enter; wait 600");
        assert_eq!(world.on().as_deref(), Some("Theirs"));
        assert_eq!(world.stage.app.on_tag(), None);
        let balloon = world.stage.app.sky().find_net(&world.net("Theirs"));
        assert!(balloon.unwrap().known, "one of yours now");
        let told = [
            "held",
            "join Theirs with a wrong password",
            "join Theirs with the right password",
        ];
        assert_eq!(world.wishes(), told);
    });
}

/// Only while you hold Tab, and never on a photo.
#[test]
fn you_can_read_what_you_typed() {
    alone(|| {
        let mut world = holding(everything());
        world.click_net("Theirs");
        world.steps("type wxyzwxyz; wait 400");
        let shown = |w: &World| w.words().contains("|w|x|y|z|w|x|y|z");
        assert!(!shown(&world));
        world.stage.app.input(Event::Key {
            code: 15,
            pressed: true,
        });
        assert!(shown(&world));
        let photo = world.stage.app.contents(true);
        let signs = photo.signs.iter().chain(&photo.captions);
        let named = |text: &str| ["Home", "Theirs", "w"].contains(&text);
        assert!(!signs.into_iter().any(|sign| named(&sign.text.lines[0].0)));
        world.stage.app.input(Event::Key {
            code: 15,
            pressed: false,
        });
        assert!(!shown(&world));
    });
}

/// Whatever takes you away from it, and a minute without typing.
#[test]
fn nothing_is_left_of_a_password() {
    alone(|| {
        for (how, stays) in [
            ("wait 61000", true),
            ("key right-ctrl", false),
            ("key esc", true),
        ] {
            let mut world = holding(everything().locked());
            world.click_net("Theirs");
            world.steps("type balloons");
            assert_eq!(world.stage.app.on_tag(), Some((8, false)));
            world.steps(how);
            let left = world.stage.app.on_tag();
            assert_eq!(left, stays.then_some((0, false)), "{how}");
        }
        for how in ["lock now", "nod 12000"] {
            let mut world = holding(everything().locked());
            world.click_net("Theirs");
            world.steps(&format!("type balloons; {how}"));
            world.until("being out", |w| w.stage.app.outside());
            assert_eq!(world.stage.app.on_tag(), None, "{how}");
            assert!(!world.stage.app.holds_antenna());
            assert_eq!(world.wishes(), ["held", "let go"]);
        }
        let mut world = holding(everything());
        world.click_net("Theirs");
        world.steps("type balloons");
        world.stage.app.input(Event::Lost);
        assert_eq!(world.stage.app.on_tag(), Some((0, false)));
    });
}

/// One of yours asks only once it has another password.
#[test]
fn a_password_that_has_changed_is_asked_for() {
    alone(|| {
        let mut world = holding(everything());
        world.steps("sky changes Office");
        world.click_net("Office");
        assert_eq!(world.stage.app.on_tag(), Some((0, true)));
        world.steps("type balloons; key enter; wait 600");
        assert_eq!(world.on().as_deref(), Some("Office"));
        // If you have gone, only the words come after you.
        world.steps("sky changes Home; sky slow 2000");
        world.click_net("Home");
        world.steps("key right-ctrl; wait 2500");
        assert_eq!(world.stage.app.on_tag(), None);
        assert_eq!(world.notice(), "That is not the password of “Home”");
    });
}

#[test]
fn other_networks_say_what_they_want() {
    alone(|| {
        let mut world = holding(everything());
        world.click_net("Work");
        assert!(world.notice().contains("nmcli"));
        assert_eq!(world.wishes(), ["held"]);
        world.click_net("Open");
        assert_eq!(world.on().as_deref(), Some("Open"));
        world.steps("sky page http://sign.in/; wait 100");
        assert_eq!(world.notice(), "“Open” wants you to sign in");
        world.steps("sky page; sky page http://sign.in/; wait 7000");
        assert!(!world.notice().contains("sign in"), "once is enough");
        assert_eq!(world.hint(), "Click again to sign in");
        world.click();
        let asked = world.stage.troupe.asked.borrow();
        let last = asked.last().expect("a browser");
        assert_eq!(last.get_args().last().unwrap(), "http://sign.in/");
        drop(asked);
        // Nothing but a page is opened.
        world.steps("sky page /bin/sh; wait 100");
        let before = world.stage.troupe.asked.borrow().len();
        world.click();
        assert!(world.stage.troupe.asked.borrow().len() <= before);
        assert_eq!(world.notice(), "It did not say where to sign in");
    });
}

/// From beside it, or with its handles in your hands.
#[test]
fn the_lever_turns_the_radio_off_and_on() {
    alone(|| {
        let mut world = beside(everything());
        assert!(!world.stage.app.sky().balloons.is_empty());
        world.click_on(Target::Lever);
        world.pass(ms(1000));
        assert!(world.stage.app.sky().balloons.is_empty());
        world.click_on(Target::Antenna);
        world.until("its handles", |w| w.stage.app.antenna_turns());
        world.turn_to(0.0, 20.0);
        let off = "The radio is off. Click the lever to turn it on";
        assert_eq!(world.hint(), off);
        world.look_down_at_lever();
        assert_eq!(world.hint(), "Click to turn the radio on");
        world.click();
        world.pass(ms(1000));
        assert!(!world.stage.app.sky().balloons.is_empty());
        assert_eq!(world.wishes(), ["radio off", "held", "radio on"]);
    });
}

impl World {
    fn look_down_at_lever(&mut self) {
        let lever = self.middle(Target::Lever);
        let to = (lever - self.stage.app.camera.at).normalize();
        let az = self.stage.app.antenna_points().az;
        self.turn_to(az, to.y.asin().to_degrees());
    }
}

/// The box says what is wrong, and the antenna can be taken all the same.
#[test]
fn without_a_radio_the_box_says_so() {
    alone(|| {
        for (how, sign, words) in [
            (
                "blocked",
                "BLOCKED",
                "A key or a switch on the computer keeps the radio off",
            ),
            ("missing", "", "This computer has no Wi-Fi"),
            ("silent", "OUT OF ORDER", "NetworkManager is not running"),
        ] {
            let mut world = holding(everything());
            world.steps(&format!("sky {how}; wait 1000"));
            assert!(world.stage.app.sky().balloons.is_empty());
            world.click();
            assert_eq!(world.notice(), words);
            assert!(world.words().contains(sign));
            world.look_down_at_lever();
            world.click();
            assert_eq!(world.wishes(), ["held"], "nobody was asked");
        }
        let mut world = holding(World::at_home());
        assert!(world.words().contains("OUT OF ORDER"));
        world.click();
        assert_eq!(world.notice(), "Only a session of its own has the Wi-Fi");
    });
}

/// It listens while you hold it, and only then.
#[test]
fn it_listens_while_you_hold_it() {
    alone(|| {
        let mut world = holding(everything());
        let scans = |w: &World| {
            w.radio()
                .told()
                .iter()
                .filter(|what| *what == "scan")
                .count()
        };
        assert_eq!(scans(&world), 1);
        world.pass(ms(31_000));
        assert_eq!(scans(&world), 3);
        world.steps("sky comes 90: New; wait 1000");
        world.net("New");
        world.steps("sky goes New; wait 20000");
        world.net("New");
        world.turn_to(0.0, 80.0);
        world.pass(ms(12_000));
        let all = &world.stage.app.sky().balloons;
        assert!(all.iter().all(|b| b.net.name() != "New"));
        world.steps("key s; wait 500");
        let before = scans(&world);
        world.pass(ms(40_000));
        assert_eq!(scans(&world), before);
    });
}

/// A world that writes down what it plays, and what that was since the last time.
fn listening() -> (Setting, impl FnMut() -> Vec<String>) {
    let log = place().join("sounds");
    let setting = everything().with(&format!("--sound-log {}", log.display()));
    let mut before = 0;
    let since = move || {
        let all = fs::read_to_string(&log).unwrap();
        let new: Vec<String> = all
            .lines()
            .skip(before)
            .map(|line| {
                line.split_whitespace()
                    .skip(1)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        before += new.len();
        new
    };
    (setting, since)
}

/// It squeaks as you turn it, by hand or with the arrows, and not by itself.
#[test]
fn it_squeaks_as_it_turns() {
    alone(|| {
        let (setting, mut sounds) = listening();
        let mut world = holding(setting);
        let squeaks = |all: Vec<String>| all.iter().filter(|s| s.contains("squeak")).count();
        sounds();
        world.pass(ms(5000));
        assert_eq!(squeaks(sounds()), 0);
        for i in 0..=90 {
            world.turn_to(i as f32, 0.0);
        }
        assert!((2..=4).contains(&squeaks(sounds())));
        world.pass(ms(3000));
        assert_eq!(squeaks(sounds()), 0);
        for _ in 0..8 {
            world.steps("key right; wait 700");
        }
        assert!(squeaks(sounds()) > 1);
    });
}

/// The radio clears where there is a balloon, and plays only as long as you hold it.
#[test]
fn you_hear_what_it_points_at() {
    alone(|| {
        let tuned = |world: &World| world.stage.app.sounds.tuned();
        let mut world = beside(everything().locked());
        assert_eq!(tuned(&world), None);
        let again = |world: &mut World| {
            world.click_on(Target::Antenna);
            world.until("its handles", |w| w.stage.app.antenna_turns());
            world.turn_to(0.0, 80.0);
            assert_eq!(tuned(world), Some(0.0));
        };
        again(&mut world);
        world.point_at_net("Home");
        assert_eq!(tuned(&world), Some(1.0));
        world.steps("key esc; wait 100");
        assert_eq!(tuned(&world), None);

        world.until("your feet", |w| w.stage.app.walking());
        again(&mut world);
        world.look_down_at_lever();
        world.click();
        world.pass(ms(300));
        assert_eq!(tuned(&world), None);
        world.click();
        world.pass(ms(300));
        assert!(tuned(&world).is_some());
        world.steps("lock now; wait 100");
        assert!(world.stage.app.outside());
        assert_eq!(tuned(&world), None);
    });
}

/// What you did yourself never sounds like what went wrong.
#[test]
fn each_end_has_a_sound_of_its_own() {
    alone(|| {
        let (setting, mut sounds) = listening();
        let mut world = holding(setting);
        let mut after = |world: &mut World, what: &str| {
            world.pass(ms(400));
            let names = ["online", "offline", "snap", "fizz", "tag", "lever"];
            let mut all = sounds();
            all.retain(|s| names.iter().any(|name| s.split(' ').next() == Some(name)));
            let all: Vec<&str> = all.iter().map(|s| s.split(' ').next().unwrap()).collect();
            assert_eq!(all.join(" "), what);
        };
        world.click_net("Home");
        after(&mut world, "online");
        world.turn_to(0.0, 80.0);
        world.click();
        after(&mut world, "offline");
        world.click_net("Home");
        after(&mut world, "online");
        world.steps("sky off");
        after(&mut world, "snap");
        world.steps("sky far");
        world.click_net("Home");
        after(&mut world, "snap");
        world.steps("sky fine");
        world.click_net("Theirs");
        after(&mut world, "tag");
        world.steps("key esc; wait 100");
        world.click_net("Home");
        after(&mut world, "online");
        world.look_down_at_lever();
        world.click();
        after(&mut world, "lever");
    });
}

/// The computer may try again before we hear that it was lost, and that may come to nothing.
#[test]
fn it_snaps_though_the_computer_tries_again() {
    alone(|| {
        let (setting, mut sounds) = listening();
        let mut world = holding(setting);
        world.click_net("Home");
        let home = world.net("Home");
        let app = &mut world.stage.app;
        app.sky_news(News::Link(Link::Joining(home, Step::Knocking)));
        app.sky_news(News::Link(Link::None));
        let all = sounds();
        assert_eq!(all.iter().filter(|s| s.contains("snap")).count(), 1);
    });
}

/// Only what was refused does not happen.
#[test]
fn a_refused_lever_is_no_refused_goodbye() {
    alone(|| {
        let (setting, mut sounds) = listening();
        let mut world = holding(setting);
        world.click_net("Home");
        // Both take their time.
        world.steps("sky mute");
        world.look_down_at_lever();
        world.click();
        world.turn_to(0.0, 80.0);
        world.click();
        let app = &mut world.stage.app;
        app.sky_news(News::Refused(Deed::Radio, Why::NotAllowed));
        app.sky_news(News::Link(Link::None));
        assert_eq!(world.notice(), "Disconnected from “Home”");
        let all = sounds().join("|");
        assert!(all.contains("offline") && !all.contains("snap"), "{all}");
    });
}

/// Nobody knows whether it is the password, so you can change it or try it again.
#[test]
fn without_an_answer_you_get_your_tag_back() {
    alone(|| {
        let mut world = holding(everything());
        world.steps("sky no answer");
        for name in ["Theirs", "Home"] {
            world.click_net(name);
            if name == "Theirs" {
                world.steps("type balloons; key enter; wait 400");
            }
            let words = format!("“{name}” did not let you in");
            assert!(world.notice().starts_with(&words), "{}", world.notice());
            world.steps("sky fine");
            // What was typed is still on it. For a saved one there is nothing yet.
            if name == "Home" {
                world.steps("type balloons");
            }
            world.steps("key enter; wait 400");
            assert_eq!(world.on().as_deref(), Some(name));
            world.steps("sky no answer");
        }
    });
}

/// It stays as you left it, and you stand beside it.
#[test]
fn you_let_go_where_you_are() {
    alone(|| {
        for key in ["esc", "s", "right-ctrl"] {
            let mut world = holding(everything());
            world.turn_to(170.0, 30.0);
            world.steps(&format!("key {key}"));
            world.until("your feet", |w| w.stage.app.walking());
            let (at, points) = {
                let app = &world.stage.app;
                (app.camera.at, app.antenna_points())
            };
            assert!((points.az - 170.0).abs() < 0.1 && (points.el - 30.0).abs() < 0.1);
            assert!(at.x > sky::PIVOT.x, "{key}: you turned around it");
            assert_eq!(at.y, defenestrate_world::camera::EYE);
            world.steps("key w 200");
            assert!(world.stage.app.walking());
        }
    });
}

/// The arrows go from one to the next, and Enter is a click.
#[test]
fn it_works_without_a_mouse() {
    alone(|| {
        let mut world = holding(everything());
        let mut seen = Vec::new();
        for _ in 0..6 {
            world.steps("key right; wait 400");
            let hint = world.hint();
            seen.push(hint.split(['“', '”']).nth(1).unwrap().to_owned());
        }
        seen.sort();
        assert_eq!(seen, ["Café", "Home", "Office", "Open", "Theirs", "Work"]);
        while !world.hint().contains("Office") {
            world.steps("key left; wait 400");
        }
        world.steps("key enter; wait 300");
        assert_eq!(world.on().as_deref(), Some("Office"));
    });
}

/// You see it from the hatch on, also if another program did it.
#[test]
fn the_sky_shows_what_is_so() {
    alone(|| {
        let mut world = everything().open();
        world.steps("sky on Faint");
        world.click_on(Target::Hatch);
        world.arrive_in(&RoomId::Roof);
        world.pass(ms(1000));
        assert_eq!(world.on().as_deref(), Some("Faint"));
        world.net("Faint");
        let words = world.words();
        assert!(words.contains("Home") && !words.contains("Theirs"));
        world.steps("sky off; wait 100");
        assert_eq!(world.on(), None);
        assert_eq!(world.notice(), "The roof", "you did not ask for it");
    });
}

/// What came of it while you were out waits for you.
#[test]
fn you_hear_of_it_once_you_are_back() {
    alone(|| {
        let mut world = holding(everything().locked());
        world.steps("sky slow 4000");
        world.click_net("Home");
        world.steps("lock now; wait 6000");
        assert!(world.stage.app.outside());
        assert_eq!(world.on().as_deref(), Some("Home"));
        assert!(!world.words().contains("Home"));
        world.steps(&format!("type {WORD}; key enter; wait 2500"));
        world.until("being back", |w| !w.stage.app.outside());
        assert!(
            world.notice().contains("You are on “Home”"),
            "{}",
            world.notice()
        );
        assert_eq!(world.room().id, RoomId::Roof);
        assert!(!world.stage.app.holds_antenna());
    });
}

/// What becomes of the one before has nothing to do with the one you type for.
#[test]
fn news_of_another_leaves_the_tag_alone() {
    alone(|| {
        for how in ["sky fine", "sky far", "sky changes Home"] {
            let mut world = holding(everything());
            world.steps(&format!("{how}; sky slow 3000"));
            world.click_net("Home");
            world.click_net("Theirs");
            world.steps("type ball; wait 4000");
            assert!(world.notice().contains("“Home”"), "{how}");
            assert_eq!(world.stage.app.on_tag(), Some((4, false)), "{how}");
            world.steps("sky fine; type oons; key enter; wait 600");
            assert_eq!(world.on().as_deref(), Some("Theirs"), "{how}");
        }
    });
}

/// Enter means the balloon it swings to, and not the sky on the way there.
#[test]
fn you_need_not_wait_for_it_to_swing() {
    alone(|| {
        for wait in [0, 50, 150, 250] {
            let mut world = holding(everything());
            world.steps("sky on Home; wait 100");
            world.point_at_net("Home");
            world.steps("key right; wait 400");
            let next = world.hint();
            world.point_at_net("Home");
            world.steps(&format!("key right; wait {wait}; key enter; wait 400"));
            let wishes = world.wishes();
            assert!(!wishes.contains(&"leave".to_owned()), "after {wait} ms");
            let asked = world.stage.app.on_tag().is_some() || world.on().as_deref() != Some("Home");
            assert!(asked || next.contains("account"), "after {wait} ms: {next}");
        }
    });
}

/// It droops without a radio, and is where you see it.
#[test]
fn you_take_it_where_it_is() {
    alone(|| {
        let mut world = beside(World::at_home());
        let points = world.stage.app.antenna_points();
        // From the side, where the one is well above the other.
        world.stage.app.camera.at = sky::PIVOT + sky::way(points.az + 90.0, 0.0) * 1.5;
        let along = |el: f32| sky::PIVOT + sky::way(points.az, el) * 1.0;
        let mut takes = |at: Vec3| {
            let way = (at - world.stage.app.camera.at).normalize();
            world.face(way.x.atan2(-way.z), way.y.asin());
            world.is(Target::Antenna, &world.stage.app.aimed())
        };
        assert!(takes(along(sky::DROOP)));
        assert!(!takes(along(points.el)));
    });
}

/// Also if Pam had the keyboard as you let go of Tab.
#[test]
fn a_slip_does_not_leave_the_password_to_be_read() {
    alone(|| {
        let more = "--signature Pa55 --release-key super";
        let mut world = holding(everything().with(more));
        world.click_net("Theirs");
        world.steps("type wxyzwxyz; wait 400; asks foot | Do it; wait 800");
        let tab = |world: &mut World, pressed| {
            world.stage.app.input(Event::Key { code: 15, pressed });
        };
        let shown = |w: &World| w.words().contains("|w|x|y|z|w|x|y|z");
        tab(&mut world, true);
        assert!(shown(&world));
        world.steps("chord super p; wait 700");
        assert!(world.stage.app.slip_up());
        tab(&mut world, false);
        world.steps("key esc; wait 1600");
        assert!(!world.stage.app.slip_up());
        assert_eq!(world.stage.app.on_tag(), Some((8, false)));
        assert!(!shown(&world));
    });
}
