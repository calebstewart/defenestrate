//! Cards out of the Rolodex, and the apps they stand for. Most of these have real processes,
//! as a card knows its window by the process it started, and stops that if you throw it out.

use super::*;
use crate::{
    render::{
        rolodex::{Face, Note},
        surface::Flat,
    },
    windows::{AppWindow, Spot},
};

/// Take the Rolodex out with the wheel and open it.
const ROLODEX: &str = "scroll -1; scroll -1; scroll -1; wait 500; right-click; wait 600";
/// Opens no window before the cue.
const WAITS: &str = "LITTLE_APP_WAITS=1";

/// Install an application that runs this script.
fn install(name: &str, script: &str) -> String {
    let program = place().join(name);
    fs::write(&program, script).unwrap();
    let all = place().join("share/applications");
    fs::create_dir_all(&all).unwrap();
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName={name}\nExec=sh \"{}\"\n\
         StartupWMClass=little-app\n",
        program.display()
    );
    fs::write(all.join(format!("{name}.desktop")), entry).unwrap();
    format!("sh {}", program.display())
}

/// Install the little app by this name, as a program of its own. Returns what runs it.
fn install_little(name: &str, set: &str) -> String {
    let script = format!(
        "export LITTLE_APP_NAME={name} LITTLE_APP_LOG='{}' {set}\n\
         exec '{}' --exact --ignored stage::little_app",
        place().join(format!("{name}.log")).display(),
        env::current_exe().unwrap().display(),
    );
    install(name, &script)
}

impl World {
    /// Find this application in the Rolodex and pull out its card.
    fn pull_out(&mut self, name: &str) {
        let letters = name[..3].to_lowercase();
        self.steps(&format!("{ROLODEX}; type {letters}; key enter"));
    }

    fn runs(&self, name: &str) -> bool {
        self.process(name).is_some()
    }

    fn process(&self, name: &str) -> Option<u32> {
        self.stage.app.cues.as_ref().expect("real apps").pid(name)
    }

    /// The newest window of a real app.
    fn window_of(&self, name: &str) -> &AppWindow {
        let pid = self.process(name);
        assert!(pid.is_some(), "{name} does not run");
        let mut windows = self.stage.app.windows.iter().rev();
        let window = windows.find(|window| window.pid == pid);
        window.unwrap_or_else(|| panic!("{name} has no window"))
    }

    /// Whether you have it in your hands, and see it there.
    fn holds(&self, window: &AppWindow) -> bool {
        let app = &self.stage.app;
        let held = app.hands.shown() == Item::Window(window.id);
        held && app.in_hand() == Some(window.id) && self.shows_leaf(window)
    }

    /// Whether it sticks out of the bag.
    fn bags(&self, window: &AppWindow) -> bool {
        self.stage.app.bagged().contains(&window.id) && self.shows_leaf(window)
    }

    fn shows_leaf(&self, window: &AppWindow) -> bool {
        let texture = window.picture.as_ref().and_then(Flat::id);
        let contents = self.seen().1;
        texture.is_some() && contents.leaves.iter().any(|leaf| leaf.texture == texture)
    }

    /// Whether it hangs on a wall of this room.
    fn hangs(&self, window: &AppWindow) -> bool {
        let texture = window.picture.as_ref().and_then(Flat::id);
        let shows = self.seen().1.panes.iter().any(|p| p.texture == texture);
        matches!(window.spot, Spot::Wall(_)) && texture.is_some() && shows
    }

    /// What is stamped on the one card you see.
    fn note(&self) -> Option<Note> {
        let notes = self
            .seen()
            .1
            .faces
            .into_iter()
            .filter_map(|(_, face)| match face {
                Face::App { note, .. } if !matches!(note, Note::None | Note::Offer) => Some(note),
                _ => None,
            });
        let notes: Vec<Note> = notes.collect();
        assert!(notes.len() < 2, "{notes:?}");
        notes.into_iter().next()
    }
}

/// Out of the bag, a card becomes a window in your hands, and once that hangs
/// you hold the Rolodex again. Letters there are only letters, also T.
#[test]
fn a_card_becomes_a_window_in_your_hands() {
    alone(|| {
        install("Little", "nobody runs this");
        let mut world = World::at_home().open();
        world
            .steps("wait 200; key tab; wait 700; key 9; wait 500; right-click; wait 600; type lit");
        world.pass(ms(500));
        assert!(
            world.stage.troupe.apps.is_empty(),
            "T is only a letter there"
        );

        world.steps("key enter; windows 1; wait 2500");
        assert!(world.holds(&world.stage.app.windows[0]));
        world.steps("key e; wait 700");
        let window = &world.stage.app.windows[0];
        assert!(world.hangs(window) && !world.holds(window));

        world.steps("right-click; wait 700; key enter; wait 1000");
        let played = world.stage.troupe.apps.len();
        assert_eq!(played, 2, "you held the Rolodex, at the last app");
    });
}

/// You need not wait for the app: hang its card, or put it in your bag.
#[test]
fn a_card_can_be_hung_or_tucked_away_before_its_window_comes() {
    alone(|| {
        install_little("Little", WAITS);
        let pulled_out = || {
            let mut world = World::at_home().with_real_apps().open();
            world.pull_out("Little");
            assert!(world.runs("Little"));
            world
        };

        // Halfway through its way out of the Rolodex.
        let mut world = pulled_out();
        world.steps("wait 300; key e; wait 1000");
        assert!(!world.stage.app.waiting_here().is_empty(), "the card hangs");
        world.steps("cue Little open; windows 1; wait 1500");
        assert!(world.hangs(world.window_of("Little")));

        let mut world = pulled_out();
        world.steps("wait 1200; scroll 1; wait 500; cue Little open; windows 1; wait 1500");
        assert!(world.bags(world.window_of("Little")));
        world.steps("key e; wait 700; key e; wait 700");
        assert!(world.hangs(world.window_of("Little")));

        let mut world = pulled_out();
        world.steps("wait 1200; key q");
        world.frame();
        assert!(!world.runs("Little"), "Q stops the app");
        world.steps("wait 3000");
        assert_eq!(world.note(), None);
        assert!(world.stage.app.windows.is_empty());
    });
}

/// An app that fails says so on its card, which then leaves. One without a
/// window goes on running.
#[test]
fn a_card_says_what_went_wrong() {
    alone(|| {
        install("Broken", "exit 3");
        let mut world = World::at_home().with_real_apps().open();
        world.pull_out("Broken");
        world.steps("wait 1500");
        assert_eq!(world.note(), Some(Note::Failed));
        assert!(world.notice().contains("quit at once with an error"));
        world.steps("wait 6000");
        assert_eq!(world.note(), None);
    });
}

#[test]
fn an_app_without_a_window_keeps_running() {
    alone(|| {
        install_little("Quiet", WAITS);
        let mut world = World::at_home().with_real_apps().open();
        world.pull_out("Quiet");
        world.steps("wait 9000");
        assert!(matches!(world.note(), Some(Note::Starting(_))));
        world.steps("wait 2500");
        assert_eq!(world.note(), Some(Note::NoWindow));
        world.steps("wait 5000");
        assert_eq!(world.note(), None);
        assert!(world.runs("Quiet"), "it was not stopped");
    });
}

/// An app that runs already opens another window from the same process. That
/// comes to your hands, wherever you are, not to the room of the first.
#[test]
fn a_running_app_hands_over_another_window() {
    alone(|| {
        let other = home().join("a");
        fs::create_dir(&other).unwrap();
        install_little("Little", "");
        install_little("Zecond", WAITS);
        let mut world = World::at_home().with_real_apps().open();
        world.pull_out("Little");
        world.steps("windows 1; wait 1500; key e; wait 700; scroll 1; scroll 1; scroll 1");
        let first = world.window_of("Little").id;
        world.click_on(Target::Door);
        world.arrive(&other);
        world.steps("wait 500");
        world.pull_out("Zecond");
        // It only asks the one that runs, and is done.
        world.steps("cue Little another; cue Zecond exit 0; windows 1; wait 2000");
        let another = world.window_of("Little");
        assert!(another.id != first && another.title() == "Another");
        assert!(world.holds(another));
    });
}

/// A card comes to your hands whatever is in your bag, also other cards. Each
/// becomes its own window in there.
#[test]
fn cards_can_wait_in_the_bag() {
    alone(|| {
        install_little("Little", WAITS);
        install_little("Other", WAITS);
        let mut world = World::at_home().with_real_apps().open();
        world.pull_out("Little");
        world.steps("wait 1000");
        world.pull_out("Other");
        world.steps("wait 500; cue Other open; wait 1000; cue Little open; windows 2; wait 1500");
        assert!(world.holds(world.window_of("Other")));
        assert!(world.bags(world.window_of("Little")), "it sticks out");
        world.steps("key e; wait 300; look 104 0; key e; wait 700");
        assert!(world.hangs(world.window_of("Other")));
        assert!(world.holds(world.window_of("Little")));
        assert!(world.stage.app.bagged().is_empty());
    });
}

/// One whose app fails does not stay in your bag.
#[test]
fn a_failed_card_leaves_the_bag() {
    alone(|| {
        install_little("Broken", WAITS);
        let mut world = World::at_home().with_real_apps().open();
        world.pull_out("Broken");
        world.steps("wait 1000; cue Broken exit 3; scroll -1; wait 2000");
        assert_eq!(world.note(), Some(Note::Failed));
        assert_eq!(world.stage.app.bagged().len(), 1);
        world.steps("wait 5000");
        assert!(world.stage.app.bagged().is_empty());
        assert_eq!(world.note(), None);
    });
}

/// Nothing ties this window's process to the card, only what it calls itself.
#[test]
fn a_card_finds_a_window_by_its_name() {
    alone(|| {
        install_little("Zecond", WAITS);
        let mut world = World::at_home().with_real_apps().open();
        world.pull_out("Zecond");
        let card = world.process("Zecond").unwrap();
        world.steps(&format!(
            "cue Zecond start Little {WAITS}; cue Zecond exit 0"
        ));
        let little = world.process("Little").unwrap();
        assert!(!crate::launcher::descends(little, card));
        world.steps("cue Little open; windows 1; wait 1500");
        assert!(world.holds(world.window_of("Little")));
        assert!(world.stage.app.bagged().is_empty());
    });
}

/// With every spot taken, a window hangs in front of the one you look at, and
/// the one behind is still there once it is gone.
#[test]
fn a_full_wall_takes_one_more_in_front() {
    alone(|| {
        install("Little", "nobody runs this");
        let mut world = World::at_home().open();
        // More than there are spots in any room.
        for count in 1..=16 {
            world.steps(&format!("key t; windows {count}; wait 700; key e; wait 50"));
        }
        world.steps("look 60 0; wait 500");
        let aimed = |world: &World| world.stage.app.aimed_window().map(|(id, _)| id);
        let behind = aimed(&world).expect("a window ahead");
        world.pull_out("Little");
        world.steps("windows 17; wait 1500; key e; wait 700");
        let front = aimed(&world).expect("a window ahead");
        assert!(front != behind);
        assert!(world.hangs(world.stage.app.window(front).unwrap()));
        assert!(!world.stage.app.has_card(front));
        world.steps("key q; windows 16; wait 1500");
        assert_eq!(aimed(&world), Some(behind));
        assert!(world.hangs(world.stage.app.window(behind).unwrap()));
    });
}

/// A terminal for the tablet and an app for a card can start at the same time
/// and both end up where they belong.
#[test]
fn the_tablet_and_a_card_do_not_mix_up_their_windows() {
    // Whichever is faster.
    let cases = [["Little", "Terminal"], ["Terminal", "Little"]];
    alone(|| {
        install_little("Little", WAITS);
        let terminal = install_little("Terminal", WAITS);
        each(&cases, |[first, second]| {
            let setting = World::at_home().with_real_apps();
            let mut world = setting.with_terminal(&terminal).open();
            world.pull_out("Little");
            world.steps("wait 100; key e; wait 100; scroll -1; right-click; wait 500");
            world.steps(&format!("cue {first} open; wait 100; cue {second} open"));
            world.steps("windows 2; wait 1500");
            let on_tablet = world.window_of("Terminal");
            assert_eq!(on_tablet.spot, Spot::Tablet, "{first} first");
            assert_eq!(world.stage.app.focused().map(|w| w.id), Some(on_tablet.id));
            world.steps("key right-ctrl; wait 700; scroll -1; wait 700");
            assert!(world.hangs(world.window_of("Little")), "{first} first");
        });
    });
}
