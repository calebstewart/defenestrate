//! Being locked out: on the porch, and asleep.

use super::*;

/// Whatever was about to let you in, or out, does not once the lid was shut or logind
/// said to lock. An answer that comes late is for a try that is over.
#[test]
fn nothing_opens_a_door_that_was_locked_meanwhile() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum At {
        Clock,
        Porch,
        Inside,
    }
    let try_it = format!("type {WORD}; key enter");
    let late = format!("lock slow 900; {try_it}; wait 500");
    let cases = [
        // At the clock: while it thinks, as it rings, and as you get up.
        (At::Clock, format!("wait 300; {late}"), true, false),
        (
            At::Clock,
            format!("wait 300; {try_it}; wait 300"),
            true,
            true,
        ),
        (
            At::Clock,
            format!("wait 300; {try_it}; wait 1100"),
            true,
            true,
        ),
        // On the porch: before it is locked, while it thinks, and as the door opens.
        (At::Porch, "wait 900".into(), false, true),
        (At::Porch, format!("wait 2300; {late}"), false, false),
        (
            At::Porch,
            format!("wait 2300; {try_it}; wait 700"),
            false,
            true,
        ),
        // Anywhere else you are put to sleep.
        (At::Inside, String::new(), true, true),
        (At::Inside, "button".into(), true, true),
    ];
    alone(|| {
        for how in ["power lid", "lock now", "lock slept"] {
            each(&cases, |(at, before, clock, by_logind)| {
                // Somebody who is locked out already stays where they are.
                if how == "lock now" && !by_logind {
                    return;
                }
                let mut world = World::at_home().locked().open();
                world.steps("wait 300");
                match at {
                    At::Clock => world.steps("nod 12000"),
                    At::Porch => world.click_on(Target::Key),
                    At::Inside => {}
                }
                if before == "button" {
                    world.click_on(Target::Button);
                    world.steps("wait 700; click; wait 800");
                } else {
                    world.steps(before);
                }
                // The rest of that password would open it if it still counted.
                world.steps(how);
                world.steps("wait 1800; key enter; wait 1600; key esc; wait 400");
                let about = format!("{at:?}: {before}; {how}");
                assert!(world.seen().1.outside, "{about}");
                assert_eq!(world.shows_alarm_clock(), *clock, "{about}");
                let shut = world.seen();
                world.steps("key s; key esc; wait 1500");
                assert!(shut == world.seen(), "{about}");
            });
        }
    });
}

/// Nobody outside learns of it, whatever you left there.
#[test]
fn coffee_is_nobodys_business_outside() {
    alone(|| {
        for on_porch in [true, false] {
            let seen = ["wait 100", "coffee 1"].map(|before| {
                let mut world = World::at_home().locked().open();
                world.steps("wait 300");
                let plain = world.seen();
                world.steps(before);
                world.steps("wait 400");
                // Inside there is something to see of it.
                assert_eq!(world.seen() != plain, before == "coffee 1");
                if on_porch {
                    world.click_on(Target::Key);
                    world.steps("wait 2300");
                } else {
                    world.steps("lock now; wait 3500; key a; wait 1200");
                }
                world.steps("wait 800");
                assert!(world.seen().1.outside);
                world.seen()
            });
            assert!(seen[0] == seen[1], "on the porch: {on_porch}");
        }
    });
}
