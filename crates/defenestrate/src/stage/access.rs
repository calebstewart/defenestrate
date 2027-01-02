//! Access requests: the passwords that the keyring, the SSH agent and GnuPG want of you,
//! which Pam asks for on a slip of their own.

use super::{slips::heard_of_pam, *};
use crate::{
    app::Subject,
    render::clerk::{Band, Stamp},
};

/// The keyring's password.
const WORD: &str = "hunter2";
const SUPER_P: &str = "chord super p; wait 700";
/// An app on the wall in front of you, and you in front of it.
const AN_APP: &str = "key t; windows 1; wait 700; key e; wait 700; click; wait 700";

/// As a session has it, where Super leads away from everything.
fn with_keyring(setting: Setting) -> World {
    let more = format!("--keyring {WORD} --signature Pa55 --release-key super");
    let mut world = setting.with(&more).open();
    world.steps("wait 300");
    world
}

fn at_home() -> World {
    with_keyring(World::at_home())
}

impl World {
    /// What the keyring was given, and what came of it.
    fn keyring(&self) -> String {
        self.stage.keyring().unwrap().told()
    }

    fn page(&self) -> crate::render::clerk::Page {
        self.seen().1.slip.expect("no slip").page
    }

    fn app_heard(&mut self) -> Vec<String> {
        let log = self.stage.troupe.apps[0].log();
        let mut keys: Vec<_> = log.into_iter().filter(|l| l.starts_with("key ")).collect();
        keys.retain(|line| !line.starts_with("key 125 "));
        keys
    }
}

#[test]
fn an_access_request_waits_until_you_read_it() {
    alone(|| {
        let mut world = at_home();
        world.steps("prompt keyring; wait 800");
        assert!(world.seen().1.slip.is_some(), "she holds it out");
        let notice = world.notice();
        assert!(
            notice.contains("Pam needs a password for gnome-keyring-daemon"),
            "{notice}"
        );
        assert!(!world.stage.app.slip_up());

        world.steps(SUPER_P);
        assert!(world.stage.app.slip_up());
        let page = world.page();
        assert_eq!(page.band, Band::Access);
        assert_eq!(page.message, ["The keyring wants a password"]);
        let theirs = page.theirs.expect("their note");
        assert_eq!(theirs.by, "gnome-keyring-daemon");
        assert!(
            theirs.lines.join(" ").contains("“Login”"),
            "{:?}",
            theirs.lines
        );
        assert!(theirs.warning.is_empty());
        let (label, ticked) = page.choice.expect("a box");
        assert!(label.starts_with("Automatically unlock") && !ticked);

        world.steps(&format!("key tab; type {WORD}; key enter; wait 100"));
        assert_eq!(world.page().stamp, Some(Stamp::HandedOver));
        world.steps("wait 3000");
        assert_eq!(world.keyring(), "given, ticked 1");
        assert!(!world.stage.app.slip_up());
        assert!(world.seen().1.slip.is_none(), "she has gone");
    });
}

/// It goes where a signature would, and no app hears of it.
#[test]
fn no_app_hears_what_you_hand_over() {
    alone(|| {
        let mut world = at_home();
        world.steps(AN_APP);
        let on = world.stage.app.focus.on().copied();
        assert!(matches!(on, Some(Subject::Window(_))), "{on:?}");
        world.steps("key a");
        let heard = world.app_heard();
        assert_eq!(heard.len(), 1);

        world.steps(&format!("prompt ssh; wait 800; {SUPER_P}"));
        assert!(world.stage.app.slip_up());
        assert_eq!(
            world.page().message,
            ["The SSH agent wants the", "passphrase of a key"]
        );
        world.steps(&format!("type {WORD}; key enter; wait 3000"));
        assert_eq!(world.keyring(), "given 1");
        assert_eq!(world.app_heard(), heard);
        assert_eq!(
            world.stage.app.focus.on().copied(),
            on,
            "you are back at it"
        );
    });
}

/// The keyring says only that it was wrong by asking again, and the same comes up by itself
/// if you did nothing else meanwhile.
#[test]
fn a_wrong_password_is_asked_for_again() {
    alone(|| {
        let log = place().join("sounds");
        let sounds = format!("--sound-log {}", log.display());
        let mut world = with_keyring(World::at_home().with(&sounds));
        world.steps(&format!("prompt keyring; wait 800; {SUPER_P}"));
        world.steps("type wrong; key enter; wait 3000");
        assert_eq!(world.keyring(), "given 1");
        assert!(world.stage.app.slip_up(), "it is back");
        let page = world.page();
        assert_eq!(page.stamp, None);
        let warning = page.theirs.unwrap().warning;
        assert_eq!(warning, ["The unlock password was incorrect"]);
        // You are looking at it already.
        assert_eq!(heard_of_pam(&log), ["pen", "pam", "stamp"]);

        world.steps(&format!("type {WORD}; key enter; wait 3000"));
        assert_eq!(world.keyring(), "given 1, given 2");
        assert!(!world.stage.app.slip_up());

        // Once you are on to something else, it waits for you to ask.
        world.steps("prompt again; wait 800");
        assert!(world.stage.app.slip_up(), "nothing happened since");
        world.steps(&format!("type {WORD}; key enter; wait 3000; key w 300"));
        world.steps("prompt again; wait 800");
        assert!(!world.stage.app.slip_up(), "you walked");
        assert!(world.seen().1.slip.is_some());
    });
}

#[test]
fn a_new_password_is_typed_twice_the_same() {
    alone(|| {
        let mut world = at_home();
        world.steps(&format!("prompt new; wait 800; {SUPER_P}"));
        assert_eq!(world.page().label, "New password");
        world.steps("type one; key enter; wait 100");
        assert_eq!(world.page().label, "The same again");
        world.steps("type two; key enter; wait 100");
        let page = world.page();
        assert_eq!(page.stamp, Some(Stamp::Void));
        assert_eq!(page.note, ["The two are not the same"]);
        assert_eq!(world.keyring(), "");

        world.steps("type one; key enter; wait 100; type one; key enter; wait 100");
        assert_eq!(world.page().stamp, Some(Stamp::HandedOver));
        world.steps("wait 3000");
        assert_eq!(world.keyring(), "given 1");
    });
}

#[test]
fn a_question_is_yes_or_no() {
    alone(|| {
        for (key, told) in [("enter", "given 1"), ("delete", "refused 1")] {
            let mut world = at_home();
            world.steps(&format!("prompt question; wait 800; {SUPER_P}"));
            let page = world.page();
            assert_eq!(page.over_line, "", "nothing to sign");
            assert_eq!(page.hints[0], "Enter says yes, Delete says no");
            world.steps("type yes");
            assert_eq!(world.page().answer, None, "nothing goes on it");
            world.steps(&format!("key {key}; wait 3000"));
            assert_eq!(world.keyring(), told);
            assert!(!world.stage.app.slip_up());
        }
    });
}

/// You see how many wait, and what kind, without a word of it.
#[test]
fn the_stack_shows_what_waits() {
    alone(|| {
        let mut world = at_home();
        world.steps("prompt gpg; wait 100; asks foot | Do it; wait 100; prompt keyring; wait 800");
        let below = world.seen().1.slip.unwrap().below;
        assert_eq!(below, [Band::Permission, Band::Access]);
        world.steps(SUPER_P);
        let page = world.page();
        assert_eq!(page.band, Band::Access);
        assert_eq!(page.theirs.unwrap().by, "pinentry-gnome3");
        assert_eq!(page.choice, None);
        world.steps("key delete; wait 3000");
        assert_eq!(world.keyring(), "refused 1");
        assert_eq!(world.seen().1.slip.unwrap().below, [Band::Access]);
    });
}

#[test]
fn what_gives_up_is_gone() {
    alone(|| {
        let mut world = at_home();
        world.steps(&format!("prompt keyring; wait 800; {SUPER_P}; type hun"));
        world.steps("prompt gives-up; wait 800");
        assert!(!world.stage.app.slip_up());
        assert!(world.seen().1.slip.is_none());
        assert!(
            world.notice().contains("no longer needs a password"),
            "{}",
            world.notice()
        );
    });
}

/// Pam says so once, and there is nothing to sign.
#[test]
fn a_stranger_is_refused() {
    alone(|| {
        let mut world = at_home();
        world.steps("prompt stranger; wait 800");
        assert_eq!(
            world.notice(),
            "Pam will not ask for a password for seahorse"
        );
        assert!(world.seen().1.slip.is_none());
        world.steps("wait 8000; prompt stranger; wait 800");
        assert_ne!(
            world.notice(),
            "Pam will not ask for a password for seahorse"
        );
    });
}

/// Nobody outside learns that something waits.
#[test]
fn locked_it_waits_unseen() {
    alone(|| {
        let seen = ["wait 800", "prompt keyring; wait 800"].map(|before| {
            let mut world = with_keyring(World::at_home().locked());
            world.steps(before);
            world.steps("lock now; wait 3500; key a; wait 1200; wait 800");
            assert!(world.seen().1.outside);
            world.seen()
        });
        assert!(seen[0] == seen[1]);
    });
}
