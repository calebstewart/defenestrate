//! What apps are told, and what becomes of their pictures.

use super::{troupe::Manner, *};
use crate::little_app::Closing;

/// An app in a workspace you left is not asked to draw. Logging out asks it to close
/// all the same, once, and it can keep you in.
#[test]
fn an_app_in_a_workspace_rests_until_you_log_out() {
    alone(|| {
        let mut world = World::at_home().open();
        world.stage.troupe.manner = Manner {
            closing: Closing::Asks,
            draws: true,
            ..Manner::default()
        };
        world.take_gun(2);
        world.steps("look 60 0");
        world.fire();
        world.click_on(Target::Portal);
        world.arrive_in(&RoomId::Workspace(workspace(2)));
        world.steps("key t; windows 1; wait 700; key e; wait 700");
        let frames = |world: &World| world.stage.troupe.apps[0].frames();
        let before = frames(&world);
        for _ in 0..30 {
            world.frame();
        }
        assert_eq!(frames(&world) - before, 30, "one for every picture");

        world.click_on(Target::WayOut);
        world.arrive(&home());
        let before = frames(&world);
        world.pass(ms(3000));
        assert_eq!(frames(&world), before, "it rests");

        world.click_on(Target::FrontDoor);
        world.pass(ms(7000));
        assert!(!world.logged_out() && !world.stage.app.outside());
        assert_eq!(world.stage.app.windows_shown(), 0);
        let log = world.stage.troupe.apps[0].log();
        let asked = log.iter().filter(|line| *line == "asked to close Window");
        assert_eq!(asked.count(), 1, "{log:?}");
    });
}

/// An app that has hung keeps you in once, and the next time no more.
#[test]
fn a_hung_app_is_left_behind_the_second_time() {
    // One that came to its senses in between gets another warning.
    let cases = [
        (Closing::Hangs, 1, ""),
        (Closing::Hangs, 2, "off"),
        (Closing::Naps, 2, ""),
    ];
    alone(|| {
        each(&cases, |(closing, times, wanted)| {
            let mut world = World::at_home().open();
            world.stage.troupe.manner.closing = *closing;
            world.steps("key t; windows 1; wait 700; key e; wait 700");
            for time in 1..=*times {
                world.click_on(Target::Button);
                world.steps("wait 700; click; wait 5500");
                if time == 1 {
                    assert!(!world.stage.app.ending(), "{closing:?}: you stay");
                    let notice = world.notice();
                    assert!(notice.contains("is not answering"), "{notice}");
                    assert_eq!(world.told(), "", "{closing:?}");
                    world.steps("wait 1000");
                } else {
                    world.steps("wait 2500");
                }
            }
            assert_eq!(world.told(), *wanted, "{closing:?}");
        });
    });
}

/// It goes on there while you are in another room: each picture of its app is the next that
/// the display shows.
#[test]
fn a_display_is_live_from_other_rooms() {
    alone(|| {
        let other = home().join("a");
        fs::create_dir(&other).unwrap();
        let displays = "--display 990x630 --display 656x416";
        let mut world = World::at_home().with(displays).open();
        world.stage.troupe.manner.draws = true;
        world.steps("key t; windows 1; wait 900");
        world.look_at(Target::Display(2));
        world.steps("key e; wait 700");
        world.click_on(Target::Door);
        world.arrive(&other);
        assert_eq!(world.stage.app.windows_shown(), 0);
        world.steps("wait 300");

        let frames = |world: &World| world.stage.troupe.apps[0].frames();
        let before = frames(&world);
        let mut pictures = Vec::new();
        for _ in 0..30 {
            world.frame();
            let show = world.shown_on(2);
            assert!(!show.black());
            let [sheet] = &show.sheets[..] else {
                panic!("{show:?}");
            };
            pictures.push((sheet.texture, sheet.version));
        }
        assert_eq!(frames(&world) - before, 30, "one for every picture");
        pictures.dedup();
        assert_eq!(pictures.len(), 30, "each of them shows");
    });
}
