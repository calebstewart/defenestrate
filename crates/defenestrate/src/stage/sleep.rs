//! Nodding off, staying awake and sleeping in the bed.

use super::*;

/// Lie down and choose to sleep.
fn go_to_sleep(world: &mut World) {
    world.click_on(Target::Bed);
    world.click_on(Target::Sign(Choice::Sleep));
}

/// The bed suspends the computer once you have snored, and nodding off only on
/// battery. Whoever asked, the clock is there after.
#[test]
fn sleeping_suspends_the_computer() {
    /// What happens before, whether you lie down yourself, what happens then, and what the
    /// computer was told first and whether the clock shows at the end.
    type Case = (&'static str, bool, &'static str, &'static str, bool);
    let slept = "sleep ready";
    let cases: [Case; 9] = [
        ("", true, "wait 6500", slept, true),
        // Not while the clock is there, but once it has gone.
        ("", true, "wait 3000; key esc; wait 15000", "", true),
        ("", true, "wait 3000; key esc; wait 23500", slept, true),
        (
            "",
            true,
            "wait 2000; type x; key enter; wait 7200",
            "",
            false,
        ),
        ("power refuses A lock", true, "wait 6500", "", false),
        ("power restless", true, "wait 6500", slept, true),
        ("nod 12000", false, "wait 5000", "", false),
        ("power battery; nod 12000", false, "wait 5000", slept, true),
        ("wait 300; power lid", false, "wait 1000", "ready", true),
    ];
    alone(|| {
        each(&cases, |case| {
            let (before, lies_down, then, wanted, clock) = *case;
            let mut world = World::at_home().with("--suspend-after 2s").open();
            world.steps(before);
            if lies_down {
                go_to_sleep(&mut world);
            }
            world.steps(then);
            // Again on battery, as nobody touches anything.
            let told = world.told();
            let first = told.split(' ').take(2).collect::<Vec<_>>().join(" ");
            assert_eq!(first, wanted, "{case:?}");
            assert_eq!(world.shows_alarm_clock(), clock, "{case:?}");
        });
    });
}

/// Left alone you nod off, and then it is locked: a click only shows the clock. Not in a
/// headless run, unless it is told when.
#[test]
fn doing_nothing_locks() {
    let cases = [
        ("--sleep-after 1s", "wait 14500", true),
        ("--sleep-after 1s", "wait 7000; look 1 0; wait 7500", false),
        ("--sleep-after never", "wait 14500", false),
        ("", "wait 14500", false),
        ("", "nod; wait 12700", true),
    ];
    alone(|| {
        each(&cases, |case| {
            let (after, then, asleep) = *case;
            let mut world = World::at_home().with(after).open();
            world.steps(then);
            assert_eq!(world.is_dark(), asleep, "{case:?}");
            assert!(!world.shows_alarm_clock(), "{case:?}");
            world.steps("click; wait 600");
            assert_eq!(world.shows_alarm_clock(), asleep, "{case:?}");
        });
    });
}

/// Pour yourself some from the thermos in your bag, and drink it.
const COFFEE: &str = "key tab; wait 700; key 0; wait 600; right-click; wait 2700";

/// It keeps you from nodding off until it wears off or you throw it out, and then you
/// may do nothing for as long as ever.
#[test]
fn coffee_keeps_you_awake() {
    const NOD: &str = "nod 11000; wait 1500";
    let cases = [
        ("5m", format!("{COFFEE}; {NOD}"), false),
        ("5m", format!("coffee 59; {NOD}"), false),
        ("5m", format!("coffee 60; {NOD}"), true),
        ("5m", format!("{COFFEE}; key c; wait 300; {NOD}"), true),
        // There is nothing to throw.
        ("5m", format!("key c; {NOD}"), true),
        ("1s", "coffee 1; wait 14500".into(), false),
        // Also when nobody says how old it is.
        ("1s", "coffee 59; wait 59000".into(), false),
        ("1s", "coffee 59; wait 75000".into(), true),
        // It wears off, and only then does the time begin.
        (
            "2s",
            "coffee 1; wait 5000; coffee 60; wait 9000".into(),
            false,
        ),
        (
            "2s",
            "coffee 1; wait 5000; coffee 60; wait 15500".into(),
            true,
        ),
    ];
    alone(|| {
        each(&cases, |(after, then, asleep)| {
            let after = format!("--sleep-after {after}");
            let mut world = World::at_home().with(&after).open();
            world.steps("wait 300");
            world.steps(then);
            assert_eq!(world.is_dark(), *asleep, "{after}: {then}");
            assert_eq!(world.stage.app.outside(), *asleep, "{after}: {then}");
        });
    });
}
