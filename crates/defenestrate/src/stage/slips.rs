//! Signing Pam's slips, wherever you are, and what nobody but you and her is to learn.

use super::*;
use crate::app::Subject;

/// What counts as your signature, and a slip for it.
const NAME: &str = "Pa55";
const ASKS: &str = "asks foot | Do it; wait 800";
const SUPER_P: &str = "chord super p; wait 700";
/// An app on the wall in front of you, and you in front of it.
const AN_APP: &str = "key t; windows 1; wait 700; key e; wait 700; click; wait 700";

/// As a session has it, where Super leads away from everything.
fn with_pam(setting: Setting) -> World {
    let more = format!("--signature {NAME} --release-key super");
    let mut world = setting.with(&more).open();
    world.steps("wait 300");
    world
}

fn at_home() -> World {
    with_pam(World::at_home())
}

impl World {
    /// What Pam's office was told.
    fn office(&self) -> String {
        self.stage.office().unwrap().told()
    }

    fn slip_up(&self) -> bool {
        self.stage.app.slip_up()
    }

    fn slip(&self) -> crate::render::clerk::Page {
        self.seen().1.slip.expect("no slip").page
    }

    fn sign(&mut self) {
        self.steps(&format!("type {NAME}; key enter; wait 1600"));
    }

    fn keys_heard(&mut self) -> Vec<String> {
        let log = self.stage.troupe.apps[0].log();
        let mut keys: Vec<_> = log.into_iter().filter(|l| l.starts_with("key ")).collect();
        keys.retain(|line| !line.starts_with("key 125 "));
        keys
    }
}

#[test]
fn a_slip_waits_until_you_read_it() {
    alone(|| {
        let mut world = at_home();
        let empty = world.seen().1.slip;
        assert!(empty.is_none());
        world.steps(ASKS);
        assert!(world.seen().1.slip.is_some(), "she holds it out");
        assert!(world.notice().contains("Pam needs your signature for foot"));
        assert!(!world.slip_up());
        assert_eq!(world.office(), "", "nobody asks PAM before you look");
        // It takes nothing from you until then.
        let before = world.stage.app.camera;
        world.steps("key w 300");
        assert!(world.stage.app.camera != before);

        world.steps("key p; wait 700");
        assert!(world.slip_up());
        let page = world.slip();
        assert_eq!(page.message, ["Do it"]);
        assert_eq!(page.action, "org.example.do");
        let before = world.stage.app.camera;
        world.steps("key w 300; look 50 50");
        assert!(world.stage.app.camera == before, "you walk while you sign");
        world.steps("key esc; wait 100");
        assert!(world.slip_up(), "that only wiped the w");
        world.sign();
        assert_eq!(world.office(), "you 1, signed 1");
        assert!(!world.slip_up());
        assert!(world.seen().1.slip.is_none(), "she has gone");
        world.steps("key s 300");
        assert!(world.stage.app.camera != before);
    });
}

#[test]
fn what_you_do_with_a_slip() {
    let long = "x".repeat(511);
    let too_long = format!("type {long}; key enter; wait 300; type {NAME}; key enter");
    let cases: Vec<(&str, &str, &str, bool)> = vec![
        // Esc leaves it with her.
        ("", "key esc", "you 1, gave up", true),
        (
            "",
            "key esc; wait 700; key p",
            "you 1, gave up, you 1",
            true,
        ),
        ("", "type a; key esc; key esc", "you 1, gave up", true),
        ("", "key super", "you 1, gave up", true),
        ("", "key delete", "you 1, gave up, refused 1", false),
        ("", "key enter", "you 1", true),
        // A wrong one takes a new try, and that a key.
        ("", "type no; key enter; wait 3000", "you 1", true),
        (
            "",
            "type no; key enter; wait 100; type Pa55; key enter",
            "you 1, you 1, signed 1",
            false,
        ),
        (
            "",
            "type Pa5; key backspace; type 55; key enter",
            "you 1, signed 1",
            false,
        ),
        ("office broken", "type Pa55; key enter", "you 1", true),
        (
            "office slow 500",
            "type Pa55; key enter; wait 200",
            "you 1, signed 1",
            false,
        ),
        // It was right after all, and polkit waits no more.
        (
            "office slow 500",
            "type Pa55; key enter; wait 200; key esc; wait 900",
            "you 1, signed 1, gave up",
            false,
        ),
        // Somebody else may sign.
        (
            "office signers 3",
            "key down; type Pa55; key enter",
            "you 1, gave up, robin 1, signed 1",
            false,
        ),
        (
            "office signers 3",
            "key up; type Pa55; key enter",
            "you 1, gave up, root 1, signed 1",
            false,
        ),
        // Nobody else can.
        (
            "",
            "key down; type Pa55; key enter",
            "you 1, signed 1",
            false,
        ),
        (
            "office code 12",
            "type Pa55; key enter; wait 100; type 12; key enter",
            "you 1, signed 1",
            false,
        ),
        (
            "office code 12",
            "type Pa55; key enter; wait 100; type 13; key enter",
            "you 1",
            true,
        ),
        (
            "office finger",
            "type Pa55; key enter; wait 100",
            "you 1",
            true,
        ),
        (
            "office mute",
            "type Pa55; key enter; wait 100",
            "you 1",
            true,
        ),
        ("", "office withdraws", "you 1, withdrawn 1, gave up", false),
        ("", &too_long, "you 1, gave up, you 1, signed 1", false),
    ];
    alone(|| {
        each(&cases, |(before, then, wanted, waits)| {
            let mut world = at_home();
            world.steps(before);
            world.steps(&format!("{ASKS}; key p; wait 700; {then}; wait 1600"));
            let about = format!("{before}; {then}");
            assert_eq!(world.office(), *wanted, "{about}");
            assert_eq!(world.seen().1.slip.is_some(), *waits, "{about}");
        });
    });
}

/// What you type before there is a question is the answer, unless everybody could read it.
#[test]
fn a_code_is_never_your_password() {
    alone(|| {
        let mut world = at_home();
        world.steps("office code 12");
        world.steps(&format!(
            "{ASKS}; key p; wait 700; type {NAME}; key enter; wait 100"
        ));
        let page = world.slip();
        assert_eq!(page.answer.as_deref(), Some(""));
        world.steps("type 1; wait 100");
        assert_eq!(world.slip().answer.as_deref(), Some("1"));
        world.steps("key esc; key esc; wait 100");
        assert_eq!(world.slip().answer, None, "she leaves with it");
    });
}

/// Nobody finds half a signature: it goes when nothing happens, and when the keyboard does.
#[test]
fn half_a_signature_is_wiped() {
    alone(|| {
        for how in ["time", "another terminal"] {
            let mut world = at_home();
            world.steps(&format!("{ASKS}; key p; wait 700; type Pa; wait 15000"));
            let count = |world: &World| world.seen().1.slip.expect("no slip").signed;
            assert_eq!(count(&world), 2);
            match how {
                "time" => world.steps("wait 6000"),
                _ => world.stage.app.input(Event::Lost),
            }
            assert_eq!(count(&world), 0, "{how}");
            world.steps("type 55; key enter; wait 500");
            assert_eq!(world.office(), "you 1", "{how}: that is not all of it");
        }
    });
}

/// No key gets to an app while a slip is up, and every key does again after. Super+P is
/// never for an app, whether anybody waits or not.
#[test]
fn no_app_hears_what_you_sign() {
    alone(|| {
        for fills in [false, true] {
            let mut world = at_home();
            world.steps(AN_APP);
            if fills {
                world.steps("chord super f; wait 3700");
            }
            let on = world.stage.app.focus.on().copied();
            assert!(matches!(on, Some(Subject::Window(_))), "{on:?}");
            world.steps("key a");
            let heard = world.keys_heard();
            assert_eq!(heard, ["key 30 on Some(Window)"]);

            world.steps(&format!("{ASKS}; {SUPER_P}"));
            assert!(world.slip_up());
            world.steps("click; scroll 2; right-click; type d");
            world.steps("key esc");
            world.sign();
            assert_eq!(world.office(), "you 1, signed 1");
            assert_eq!(world.keys_heard(), heard, "fills: {fills}");
            assert_eq!(
                world.stage.app.focus.on().copied(),
                on,
                "you are back at it"
            );
            assert_eq!(world.stage.app.filling().is_some(), fills);
            world.steps("key b; wait 100");
            assert_eq!(world.keys_heard().len(), 2);

            // An app that looks like a slip cannot keep you.
            world.steps(SUPER_P);
            assert!(!world.slip_up());
            assert_eq!(world.stage.app.focus.on(), None, "fills: {fills}");
            assert_eq!(world.notice(), "Nobody needs your signature");
            assert_eq!(world.keys_heard().len(), 2);
        }
    });
}

/// A key you still hold as it comes up is no part of it, nor held for an app after.
#[test]
fn an_app_lets_go_of_what_you_held() {
    alone(|| {
        let mut world = at_home();
        world.steps(AN_APP);
        world.steps(ASKS);
        let mut key = |code, pressed| world.stage.app.input(Event::Key { code, pressed });
        key(30, true);
        key(125, true);
        key(crate::clerk::KEY_P, true);
        key(30, false);
        key(crate::clerk::KEY_P, false);
        key(125, false);
        world.steps("wait 700");
        assert!(world.slip_up());
        assert_eq!(world.seen().1.slip.unwrap().signed, 0);
        let keyboard = world.stage.app.keyboard.clone();
        assert!(keyboard.current_focus().is_none());
        world.steps("key esc; wait 300");
        assert!(keyboard.current_focus().is_some());
        let log = world.stage.troupe.apps[0].log();
        assert!(!log.iter().any(|line| line.starts_with("held")), "{log:?}");
    });
}

/// Whatever you are at, she gets to you, and you go on with it after.
#[test]
fn she_finds_you_everywhere() {
    let mail = "notify Signal | Ada | Lunch?; wait 300; key r; wait 900";
    let cases = [
        ("bag", "key tab; wait 700", Some(Subject::Bag)),
        ("beeper", mail, Some(Subject::Beeper)),
        ("walkman", "key v; wait 700", Some(Subject::Walkman)),
        (
            "rolodex",
            "scroll -1; scroll -1; scroll -1; scroll -1; scroll -1; wait 500; right-click; wait 600",
            Some(Subject::Rolodex),
        ),
        ("tablet", "scroll 1; right-click; wait 700", None),
        ("cabinet", "", Some(Subject::Cabinet)),
        ("bed", "", Some(Subject::Bed)),
        ("ladder", "", Some(Subject::Ladder)),
        ("coffee", "coffee 1; wait 300", None),
        ("gun", "key 1; wait 700", None),
        ("nothing", "", None),
    ];
    alone(|| {
        each(&cases, |(name, before, on)| {
            fs::write(home().join("note.txt"), "").unwrap();
            let mut world = with_pam(World::at_home().with("--volume 40"));
            world.steps(before);
            match *name {
                "cabinet" => world.stage.app.open_cabinet(),
                "ladder" => world.stage.app.climb_ladder(),
                "bed" => world.click_on(Target::Bed),
                _ => {}
            }
            world.steps("wait 2000");
            let now = |world: &World| world.stage.app.focus.on().copied();
            if let Some(on) = on {
                assert_eq!(now(&world), Some(*on), "{name}");
            }
            let was = now(&world);
            world.steps(&format!("{ASKS}; {SUPER_P}"));
            assert!(world.slip_up(), "{name}");
            assert_eq!(now(&world), was, "{name}");
            world.steps("key down; key up; key tab; key s");
            world.steps("key esc");
            world.sign();
            assert_eq!(world.office(), "you 1, signed 1", "{name}");
            assert_eq!(now(&world), was, "{name}");
        });
    });
}

/// She comes along through a door. What you ask for on the way comes up behind it.
#[test]
fn she_comes_along() {
    alone(|| {
        let other = home().join("a");
        fs::create_dir(&other).unwrap();
        let mut world = at_home();
        world.steps(ASKS);
        world.click_on(Target::Door);
        world.steps("wait 100");
        assert!(world.stage.app.trip.is_some());
        world.steps("key p");
        assert!(!world.slip_up());
        world.arrive(&other);
        world.steps("wait 700");
        assert!(world.slip_up());
        world.sign();
        assert_eq!(world.office(), "you 1, signed 1");
    });
}

/// Nobody outside sees or hears that somebody waits, nor what you had begun. It is there
/// when you are back.
#[test]
fn slips_are_nobodys_business_outside() {
    let signing = format!("{ASKS}; key p; wait 700; type Pa");
    alone(|| {
        for how in ["porch", "asleep"] {
            for (asks, late) in [(ASKS, ""), (&*signing, ""), ("wait 100", ASKS)] {
                let about = format!("{how}: {asks}; {late}");
                let seen = [false, true].map(|with| {
                    let log = place().join("sounds");
                    let sounds = format!("--sound-log {}", log.display());
                    let mut world = with_pam(World::at_home().locked().with(&sounds));
                    if with {
                        world.steps(asks);
                    }
                    if how == "porch" {
                        if world.slip_up() {
                            world.steps("key esc; key esc; wait 300");
                        }
                        world.click_on(Target::Key);
                        world.steps("wait 2300");
                    } else {
                        world.steps("lock now; wait 3500; key a; wait 1200");
                    }
                    let quiet = fs::read_to_string(&log).unwrap().lines().count();
                    if with {
                        world.steps(late);
                    }
                    world.steps("wait 8000; key p; key esc; wait 900");
                    assert!(world.seen().1.outside && !world.slip_up(), "{about}");
                    let all = fs::read_to_string(&log).unwrap();
                    let since: Vec<_> = all.lines().skip(quiet).collect();
                    assert!(
                        !since
                            .iter()
                            .any(|l| ["pen", "pam", "stamp"].iter().any(|own| l.contains(own))),
                        "{about}: {since:?}"
                    );
                    (world, with)
                });
                let [plain, mut world] = seen.map(|(world, _)| world);
                if late.is_empty() {
                    let same = |w: &World| w.seen().1.slip.is_none() && w.seen().1.outside;
                    assert!(same(&plain) && same(&world), "{about}");
                }
                let told = world.office();
                assert!(!told.contains("signed"), "{about}: {told}");
                world.steps(&format!("type {WORD}; key enter; wait 6000"));
                assert!(!world.stage.app.outside(), "{about}");
                let slip = world.seen().1.slip;
                assert!(slip.is_some_and(|slip| slip.signed == 0), "{about}");
                assert!(!world.slip_up(), "{about}");
                world.steps("key p; wait 700");
                world.sign();
                assert!(world.office().ends_with("signed 1"), "{about}");
            }
        }
    });
}

/// The pictures outside are the same with and without somebody who waits.
#[test]
fn outside_looks_the_same_with_a_slip() {
    alone(|| {
        for how in ["porch", "asleep"] {
            let seen = ["wait 800", ASKS].map(|before| {
                let mut world = with_pam(World::at_home().locked());
                world.steps(before);
                if how == "porch" {
                    world.click_on(Target::Key);
                    world.steps("wait 2300");
                } else {
                    world.steps("lock now; wait 3500; key a; wait 1200");
                }
                world.steps("wait 800");
                assert!(world.seen().1.outside);
                world.seen()
            });
            assert!(seen[0] == seen[1], "{how}");
        }
    });
}

/// What you asked for yourself at the clock needs no P, and you are still up there after.
#[test]
fn the_clocks_own_slip_comes_up_by_itself() {
    alone(|| {
        let log = place().join("time");
        let sounds = place().join("sounds");
        let sets = format!(
            "--time-log {} --sound-log {}",
            log.display(),
            sounds.display()
        );
        let mut world = with_pam(World::at_home().with(&sets));
        // This one has waited for longer, but you did not ask for it.
        world.steps(ASKS);
        world.stage.app.climb_ladder();
        world.steps(
            "wait 2500; timedate sync off; wait 300; timedate slow 20000; key up; key enter; wait 300",
        );
        assert!(!world.slip_up());
        world.steps("asks clock; wait 900");
        assert!(world.slip_up());
        // She only spoke up for the first.
        assert_eq!(heard_of_pam(&sounds), ["pen", "pam"]);
        assert!(
            world
                .slip()
                .rows
                .contains(&("For", "the clock on the wall".into()))
        );
        world.sign();
        assert_eq!(world.office(), "you 2, signed 2");
        assert_eq!(world.stage.app.focus.on(), Some(&Subject::Ladder));
    });
}

/// However many ask, there is an end to the pile.
#[test]
fn the_pile_has_an_end() {
    alone(|| {
        let mut world = at_home();
        world.steps(&"asks foot | Do it;".repeat(10));
        world.steps("wait 800");
        assert_eq!(world.office(), "refused 9, refused 10");
        assert!(world.notice().contains("8 slips"), "{}", world.notice());
        world.steps("key p; wait 700");
        assert_eq!(
            world.seen().1.slip.unwrap().below.len(),
            7,
            "a sheet each below"
        );
        world.sign();
        assert!(!world.slip_up(), "one at a time");
        assert_eq!(world.seen().1.slip.unwrap().below.len(), 6);
        // It closes, and none of them counts.
        world.steps("office closes; wait 800");
        assert!(world.seen().1.slip.is_none());
        assert_eq!(world.notice(), "Pam has gone home. The log says why");
    });
}

/// You do not nod off over your own typing, but over a slip that just lies there.
#[test]
fn you_can_fall_asleep_over_a_slip() {
    alone(|| {
        let mut world = at_home();
        world.steps(&format!("{ASKS}; key p; wait 700; nod 12000; wait 500"));
        assert!(world.stage.app.outside() && !world.slip_up());
        assert_eq!(world.office(), "you 1, gave up");
        world.steps("type x; key enter; wait 6000");
        assert!(!world.stage.app.outside());
        world.steps("key p; wait 700");
        assert!(world.slip_up());
    });
}

/// Once it says APPROVED it is done, however you leave it.
#[test]
fn a_signed_slip_never_comes_back() {
    alone(|| {
        for how in ["key super", "lock now; wait 3000"] {
            let mut world = with_pam(World::at_home().locked());
            world.steps(&format!(
                "{ASKS}; asks foot | Something else; key p; wait 700"
            ));
            world.steps(&format!("type {NAME}; key enter; wait 100; {how}"));
            if world.stage.app.outside() {
                world.steps(&format!(
                    "key a; wait 1200; key backspace; type {WORD}; key enter"
                ));
            }
            world.steps("wait 6000");
            assert!(!world.slip_up());
            assert_eq!(world.slip().message, ["Something else"], "{how}");
        }
    });
}

/// You see it when an app fills the screen, or it could look like the lock.
#[test]
fn nothing_fills_the_screen_behind_a_slip() {
    alone(|| {
        let mut world = at_home();
        world.steps(AN_APP);
        world.steps(&format!("{ASKS}; {SUPER_P}"));
        let app = &mut world.stage.app;
        let toplevel = app.focused().unwrap().toplevel().clone();
        app.wish_fullscreen(&toplevel);
        world.steps("wait 4000");
        assert!(world.stage.app.filling().is_none());
        world.steps("key esc; wait 200");
        assert!(world.stage.app.filling().is_some());
        assert!(world.notice().contains("Super"), "{}", world.notice());
    });
}

/// Enter may come before the question, but what you change after that waits for another.
#[test]
fn an_early_enter_counts_until_you_type_on() {
    use crate::clerk::{News, Office, Turn};
    use smithay::reexports::calloop::channel::Sender;
    use std::{cell::RefCell, rc::Rc};

    type Heard = Rc<RefCell<Vec<Vec<u8>>>>;
    struct Slow(Heard);
    impl Office for Slow {
        fn begin(&self, _: u64, _: u64, _: &str) {}
        fn answer(&self, _: u64, secret: crate::guard::Secret) {
            self.0.borrow_mut().push(secret.bytes().unwrap().to_vec());
        }
        fn give_up(&self, _: u64) {}
        fn refuse(&self, _: u64) {}
    }
    alone(|| {
        for (then, sent) in [("", true), ("type x", false), ("key backspace", false)] {
            let mut world = World::at_home().open();
            let heard = Heard::default();
            let news = RefCell::new(None);
            let events = world.stage.events.handle();
            let slow = Slow(heard.clone());
            let open = |tell: Sender<News>| {
                tell.send(News::Asks(crate::clerk::Request {
                    id: 1,
                    form: crate::clerk::Form::Permission {
                        message: "Do it".into(),
                        action: "org.example.do".into(),
                        signers: vec!["you".into()],
                    },
                    subject: None,
                    caller: None,
                }))?;
                *news.borrow_mut() = Some(tell);
                Ok(Box::new(slow) as Box<dyn Office>)
            };
            world.stage.app.open_office(&events, open).unwrap();
            let ask = |world: &mut World| {
                let says = "Password:".into();
                let turn = Turn::Asks { says, hidden: true };
                let news = news.borrow();
                news.as_ref().unwrap().send(News::Tried(1, turn)).unwrap();
                world.pass(ms(100));
            };
            world.steps(&format!(
                "wait 800; key p; wait 700; type ab; key enter; {then}"
            ));
            ask(&mut world);
            assert_eq!(heard.borrow().len(), usize::from(sent), "{then}");
            if sent {
                // A later question takes an empty answer, and the first does not.
                ask(&mut world);
                world.steps("key enter");
                assert_eq!(*heard.borrow(), [&b"ab"[..], b""]);
            } else {
                world.steps("key backspace; key backspace; key backspace; key enter");
                assert!(heard.borrow().is_empty());
            }
        }
    });
}

/// Also if you never let go of Super in between.
#[test]
fn super_p_is_never_for_an_app() {
    const SUPER: u32 = 125;
    const ESC: u32 = 1;
    const P: u32 = crate::clerk::KEY_P;
    alone(|| {
        let mut world = at_home();
        world.steps(AN_APP);
        world.steps(ASKS);
        let key = |world: &mut World, code, pressed| {
            world.stage.app.input(Event::Key { code, pressed });
            world.frame();
        };
        let tap = |world: &mut World, code| {
            key(world, code, true);
            key(world, code, false);
        };
        key(&mut world, SUPER, true);
        for _ in 0..3 {
            tap(&mut world, P);
            assert!(world.slip_up());
            tap(&mut world, ESC);
            assert!(!world.slip_up());
        }
        key(&mut world, SUPER, false);
        world.steps("wait 300");
        let heard = world.keys_heard();
        assert!(heard.is_empty(), "{heard:?}");
        world.steps("key a; wait 100");
        assert_eq!(world.keys_heard().len(), 1);
    });
}

/// What you asked for on your way is gone with the slip, and no later one comes up for it.
#[test]
fn a_later_slip_does_not_come_up_by_itself() {
    alone(|| {
        let other = home().join("a");
        fs::create_dir(&other).unwrap();
        let mut world = at_home();
        world.steps(ASKS);
        world.click_on(Target::Door);
        world.steps("wait 100; key p; office withdraws");
        world.arrive(&other);
        world.steps("wait 1000");
        world.steps(ASKS);
        assert!(!world.slip_up());
    });
}

/// Everything that Pam, her pen and her stamp were heard to do.
pub fn heard_of_pam(log: &Path) -> Vec<String> {
    let all = fs::read_to_string(log).unwrap();
    let names = all
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1));
    names
        .filter(|name| ["pen", "pam", "stamp", "hm", "oh-dear"].contains(name))
        .map(str::to_owned)
        .collect()
}

/// She speaks up once as she has something new, unless you have a slip in front of you, and
/// has something to say when it is wrong or you refuse. A right one goes without a word.
#[test]
fn pam_speaks_up() {
    let signs = format!("type {NAME}; key enter; wait 1600");
    let cases: Vec<(String, &[&str])> = vec![
        (ASKS.into(), &["pen", "pam"]),
        // She does not nag.
        (format!("{ASKS}; wait 60000"), &["pen", "pam"]),
        (
            format!("asks one | One; asks two | Two; {ASKS}"),
            &["pen", "pam"],
        ),
        (format!("{ASKS}; {ASKS}"), &["pen", "pam", "pen", "pam"]),
        (
            format!("{ASKS}; key p; wait 700; {signs}"),
            &["pen", "pam", "stamp"],
        ),
        (
            format!("{ASKS}; key p; wait 700; type no; key enter; wait 900"),
            &["pen", "pam", "stamp", "hm"],
        ),
        (
            format!("{ASKS}; key p; wait 700; key delete; wait 900"),
            &["pen", "pam", "oh-dear"],
        ),
        // Putting it away is not refusing it.
        (
            format!("{ASKS}; key p; wait 700; key esc; wait 900"),
            &["pen", "pam"],
        ),
        // She does not interrupt you.
        (
            format!("{ASKS}; key p; wait 700; {ASKS}; key esc; wait 900"),
            &["pen", "pam", "pen"],
        ),
    ];
    alone(|| {
        each(&cases, |(steps, wanted)| {
            let log = place().join("sounds");
            let sounds = format!("--sound-log {}", log.display());
            let mut world = with_pam(World::at_home().with(&sounds));
            world.steps(steps);
            assert_eq!(heard_of_pam(&log), *wanted, "{steps}");
        });
    });
}

/// You hear of it once you can.
#[test]
fn a_slip_waits_while_you_nod_off() {
    alone(|| {
        for wakes in [true, false] {
            let log = place().join("sounds");
            let sounds = format!("--sound-log {}", log.display());
            let mut world = with_pam(World::at_home().with(&sounds));
            world.steps("nod 3000");
            world.steps(ASKS);
            let heard = || heard_of_pam(&log);
            assert!(heard().is_empty());
            if wakes {
                world.steps("look 5 0; wait 2500");
            } else {
                world.steps("nod 12000; wait 3000; type x; key enter; wait 6000");
            }
            assert!(!world.stage.app.outside());
            assert_eq!(heard(), ["pen", "pam"], "wakes: {wakes}");
        }
    });
}
