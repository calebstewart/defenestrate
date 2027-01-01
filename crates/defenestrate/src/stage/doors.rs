//! Ways in and out.

use super::*;

/// From one workspace into another, and out of that to the directory you were
/// in before both. If that is gone, to the nearest one above it.
#[test]
fn workspaces_lead_back_to_the_last_directory() {
    alone(|| {
        let far = home().join("far");
        let deep = far.join("deep");
        for removed in [false, true] {
            fs::create_dir_all(&deep).unwrap();
            let mut world = World::in_room(&deep).open();
            // The portal gun home, both guns, back, and in with the second.
            world.steps("look 60 0");
            world.fire();
            world.click_on(Target::Portal);
            world.arrive(&home());
            world.take_gun(2);
            world.take_gun(3);
            world.click_on(Target::Portal);
            world.arrive(&deep);
            for number in [2, 3] {
                world.steps(&format!("key {number}"));
                world.until("the gun", |w| w.holds_gun(number));
                if number == 3 {
                    // You come out of a portal with your back to the wall.
                    world.steps("look 60 0");
                }
                world.fire();
                world.click_on(Target::Portal);
                world.arrive_in(&RoomId::Workspace(workspace(number)));
            }
            if removed {
                fs::remove_dir(&deep).unwrap();
            }
            world.click_on(Target::WayOut);
            world.arrive(if removed { &far } else { &deep });
        }
    });
}

/// By a click or on foot. If you step back in time you stay, can do whatever you like, and
/// can still leave later.
#[test]
fn the_front_door_logs_you_out_unless_you_step_back() {
    alone(|| {
        for way in ["click", "key w 700"] {
            let mut world = World::at_front_door().open();
            world.look_at(Target::FrontDoor);
            world.steps(way);
            assert!(world.stage.app.outside() && !world.logged_out(), "{way}");
            world.until("logging out", World::logged_out);
        }

        let mut world = World::at_front_door().open();
        world.look_at(Target::FrontDoor);
        world.steps("key w 700; key s 400; wait 2500");
        assert!(!world.stage.app.outside() && !world.logged_out());
        world.steps("key t; windows 1");
        world.click_on(Target::FrontDoor);
        world.until("logging out", World::logged_out);
        let log = world.stage.troupe.apps[0].log();
        assert_eq!(log, ["asked to close Window"]);
    });
}
