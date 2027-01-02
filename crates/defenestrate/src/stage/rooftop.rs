//! On the roof over your home, and the way there.

use super::{cards::install_little, *};
use crate::{backend::Event, sound::Background};
use defenestrate_world::camera::EYE;
use defenestrate_world::travel::Journey;

/// As the kernel numbers them.
const W: u32 = 17;
const S: u32 = 31;

fn hold(world: &mut World, code: u32, pressed: bool) {
    world.stage.app.input(Event::Key { code, pressed });
}

/// Up there, and out of the hatch.
fn up(world: &mut World) {
    world.click_on(Target::Hatch);
    world.arrive_in(&RoomId::Roof);
}

fn home_room() -> RoomId {
    RoomId::from(home().canonicalize().unwrap())
}

/// With a click or on foot, and you end up below the hatch. The ladder is there only while
/// you are on it.
#[test]
fn the_hatch_leads_up_and_down() {
    alone(|| {
        for way in ["click", "walk"] {
            let mut world = World::at_home().open();
            assert_eq!(world.stage.app.hatch_open(), 0.0);
            world.click_on(Target::Hatch);
            world.pass(ms(600));
            assert_eq!(world.stage.app.hatch_open(), 1.0);
            world.arrive_in(&RoomId::Roof);
            assert_eq!(world.notice(), "The roof");
            world.until("the lid to shut", |w| w.stage.app.hatch_open() == 0.0);
            if way == "click" {
                world.click_on(Target::Hatch);
            } else {
                world.look_at(Target::Hatch);
                world.steps("key w 400");
            }
            world.arrive_in(&home_room());
            let app = &world.stage.app;
            assert_eq!(
                app.camera,
                app.room.home.as_ref().unwrap().below_hatch(),
                "{way}"
            );
            assert!(app.walking());
        }
    });
}

/// Until it gets dark, and with every key that lets go of something else.
#[test]
fn you_can_let_go_of_the_ladder() {
    alone(|| {
        for key in ["esc", "s", "right-ctrl"] {
            let mut world = World::at_home().open();
            world.click_on(Target::Hatch);
            let from = world.stage.app.camera;
            world.pass(ms(1000));
            assert!(world.stage.app.camera.at.y > EYE + 0.1, "{key}");
            world.steps(&format!("key {key} 20"));
            world.until("your feet on the floor", |w| w.stage.app.walking());
            assert_eq!(world.room().id, home_room());
            assert_eq!(world.stage.app.camera, from, "{key}");
        }
    });
}

/// There are no walls, so what you hold stays in your hands unless you throw it.
#[test]
fn windows_come_along_but_do_not_hang() {
    alone(|| {
        let mut world = World::at_home().open();
        world.steps("key t; windows 1; wait 700");
        up(&mut world);
        world.steps("wait 300");
        let held = |w: &World| w.holds(&w.stage.app.windows[0]);
        assert!(held(&world));
        for way in ["key e", "click"] {
            world.face(1.57, 0.2);
            world.steps("look 0 400");
            world.steps(way);
            assert_eq!(world.notice(), "There is no wall up here to hang it on");
            assert!(held(&world), "{way}");
        }
        // It can be used as anywhere, and comes back down.
        world.steps("key g; wait 500");
        assert!(world.stage.app.focused().is_some());
        world.steps("key right-ctrl; wait 500");
        world.click_on(Target::Hatch);
        world.arrive_in(&home_room());
        world.steps("wait 300; key e; wait 300");
        assert!(world.hangs(&world.stage.app.windows[0]));
    });
}

/// Over the railing, wherever you look. An app that would rather stay is in your hands
/// again.
#[test]
fn what_you_throw_goes_over_the_railing() {
    alone(|| {
        let mut world = World::at_home().open();
        world.steps("key t; windows 1; wait 700");
        up(&mut world);
        world.steps("wait 300");
        // Above the lawn at a side.
        world.face(3.1, 0.1);
        assert!(matches!(world.stage.app.aimed(), Some(Aimed::Outside)));
        world.click();
        world.until("it to fly", |w| !w.stage.app.flights.is_empty());
        assert!(world.stage.app.windows.is_empty());
        world.until("it to land", |w| w.stage.app.flights.is_empty());
    });
}

/// What starts up there starts at home, and comes to your hands. What nobody asked for has
/// no wall to hang on, and goes to your bag.
#[test]
fn programs_start_at_home() {
    alone(|| {
        install_little("Little", "");
        let mut world = World::at_home().with_real_apps().open();
        up(&mut world);
        world.pull_out("Little");
        world.steps("windows 1; wait 1500");
        assert!(world.holds(world.window_of("Little")));
        world.steps("cue Little where");
        world.pass(ms(200));
        let log = fs::read_to_string(place().join("Little.log")).unwrap();
        let here = home().canonicalize().unwrap();
        assert!(log.contains(&format!("in {}", here.display())), "{log}");
        world.steps("key right-ctrl; wait 100; cue Little another; windows 2; wait 1000");
        let windows = &world.stage.app.windows;
        assert!(windows.iter().all(|window| window.spot == Spot::Carried));
        assert!(world.stage.app.waiting_here().is_empty());
    });
}

/// You sit down, look around, and get up again where you stood.
#[test]
fn the_chair_is_for_looking_around() {
    alone(|| {
        for key in ["esc", "w", "right-ctrl"] {
            let mut world = World::at_home().open();
            up(&mut world);
            world.look_at(Target::Chair);
            let stood = world.stage.app.camera.at;
            world.click();
            world.until("sitting", |w| w.stage.app.sits());
            let before = world.stage.app.camera;
            assert!(before.at.y < EYE - 0.3);
            world.steps("look 200 -40; click; wait 200");
            let after = world.stage.app.camera;
            assert_eq!(after.at, before.at);
            assert!(after.yaw > before.yaw && after.pitch > before.pitch);
            world.steps(&format!("key {key} 20"));
            world.until("standing", |w| w.stage.app.walking());
            let now = world.stage.app.camera;
            assert!(now.at.distance(stood) < 0.2, "{key}");
            assert!((now.yaw - after.yaw).abs() < 1e-3);
        }
    });
}

/// It is no room of yours for a portal, and nothing up there ends the session.
#[test]
fn nothing_up_there_leads_out() {
    alone(|| {
        let mut world = World::at_home().open();
        world.take_gun(2);
        up(&mut world);
        world.steps("wait 300");
        for i in 0..24 {
            world.face(i as f32 * 0.26, 0.5 - (i % 6) as f32 * 0.2);
            world.steps("right-click; wait 400");
            assert!(world.stage.app.gate.is_none());
            if !matches!(world.stage.app.aimed(), Some(Aimed::Hatch | Aimed::Chair)) {
                world.click();
            }
            assert!(!world.stage.app.outside() && !world.logged_out());
        }
        assert_eq!(world.notice(), "There is no wall up here for a portal");
        // Run into the railing on every side, and hop at it.
        for i in 0..8 {
            world.face(i as f32 * 0.8, 0.0);
            world.steps("key w 900; key space; key w 300");
            let camera = world.stage.app.camera;
            assert!(camera.at.x.abs() <= 5.0 && camera.at.z.abs() <= 6.0);
            if world.stage.app.trip.is_some() {
                // That was the hatch.
                world.arrive_in(&home_room());
                up(&mut world);
            }
        }
    });
}

/// Asleep and locked, nothing of the roof shows, and you are back on it after that.
#[test]
fn nobody_outside_sees_that_you_are_up_there() {
    alone(|| {
        let mut world = World::at_home().locked().open();
        up(&mut world);
        world.click_on(Target::Chair);
        world.until("sitting", |w| w.stage.app.sits());
        world.steps("lock now; wait 1500");
        assert!(world.stage.app.outside());
        let contents = world.seen().1;
        assert!(contents.outside && contents.signs.is_empty());
        world.steps("key w; wait 300; key esc; wait 300");
        for _ in 0..3 {
            world.steps(&format!("type {WORD}; key enter; wait 2500"));
            if !world.stage.app.outside() {
                break;
            }
        }
        world.until("being back", |w| !w.stage.app.outside());
        assert_eq!(world.room().id, RoomId::Roof);
    });
}

/// It is not on the map, which takes you home from there.
#[test]
fn the_map_leads_home_from_there() {
    alone(|| {
        let mut world = World::at_home().open();
        world.steps("key t; windows 1; wait 700; key e; wait 500");
        up(&mut world);
        let sheet = world.stage.app.map_sheet();
        assert_eq!(sheet.stops.len(), 1);
        assert!(!sheet.stops[0].here && sheet.stops[0].home);
        // And from a workspace you come back to your room.
        let room = world.stage.app.look_into(&RoomId::Workspace(workspace(2)));
        let back = room.unwrap().way_out.unwrap().to;
        assert_eq!(RoomId::from(back), home_room());
    });
}

/// With your home gone meanwhile, the hatch leads to what is left above it, and that is
/// where your windows are.
#[test]
fn there_is_a_way_down_without_a_home() {
    alone(|| {
        let mut world = World::at_home().open();
        world.steps("key t; windows 1; wait 700; key e; wait 500");
        assert!(world.hangs(&world.stage.app.windows[0]));
        up(&mut world);
        let (away, here) = (place().join("moved"), home());
        fs::rename(&here, &away).unwrap();
        world.click_on(Target::Hatch);
        world.arrive(&place());
        let app = &world.stage.app;
        assert_eq!(app.windows[0].room, app.room.id);
        assert!(world.hangs(&app.windows[0]));
        fs::rename(&away, &here).unwrap();
    });
}

/// Turning back is not undone by the key that you still hold.
#[test]
fn you_stay_up_there_if_you_turn_back() {
    alone(|| {
        let mut world = World::at_home().open();
        up(&mut world);
        world.look_at(Target::Hatch);
        hold(&mut world, W, true);
        world.until("climbing", |w| w.stage.app.climbing());
        world.steps("wait 100; key esc 20");
        world.until("the rim", |w| w.stage.app.walking());
        world.pass(ms(1000));
        assert!(world.stage.app.walking(), "down again");
        assert_eq!(world.room().id, RoomId::Roof);
        // Once you let go it is a new try.
        hold(&mut world, W, false);
        world.pass(ms(100));
        hold(&mut world, W, true);
        world.arrive_in(&home_room());
    });
}

/// Nor does backing out of the hatch take you down again, whenever you began to.
#[test]
fn you_can_arrive_walking_backwards() {
    alone(|| {
        for there in [false, true] {
            let mut world = World::at_home().open();
            world.click_on(Target::Hatch);
            // Too late to turn back.
            world.until("the dark", |w| {
                let climb = w.stage.app.trip.as_ref().and_then(Journey::climb);
                climb.is_some_and(|climb| climb.darkness() > 0.5) && w.room().is_roof() == there
            });
            hold(&mut world, S, true);
            world.arrive_in(&RoomId::Roof);
            world.pass(ms(1000));
            assert!(world.stage.app.walking(), "{there}");
            assert_eq!(world.room().id, RoomId::Roof);
        }
    });
}

/// Birds by day, and only the leaves by night.
#[test]
fn it_sounds_like_outdoors() {
    alone(|| {
        let mut world = World::at_home().open();
        assert_eq!(world.stage.app.around(), Background::Indoors);
        up(&mut world);
        assert_eq!(world.stage.app.around(), Background::Porch);
        world.steps("time 20:00; wait 100");
        assert_eq!(world.stage.app.around(), Background::Night);
        world.click_on(Target::Hatch);
        world.arrive_in(&home_room());
        assert_eq!(world.stage.app.around(), Background::Indoors);
    });
}
