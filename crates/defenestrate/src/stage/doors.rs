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

/// A directory made while you stand in the room gets a door that works, and
/// one that is deleted under you puts you in the room above, with your windows.
#[test]
fn keeps_up_with_the_disk() {
    alone(|| {
        let new = home().join("new");
        let mut world = World::at_home().open();
        world.steps("key t; windows 1; wait 700; key e; wait 500");
        fs::create_dir(&new).unwrap();
        world.steps("wait 600");
        world.click_on(Target::Door);
        world.arrive(&new);
        world.steps("windows 0; key t; windows 1; wait 700; key e; wait 500");
        fs::remove_dir(&new).unwrap();
        world.arrive(&home());
        world.steps("windows 2");
    });
}

/// A seventh directory swaps the doors for a lift around you. Windows stay.
#[test]
fn a_lift_appears_when_the_doors_run_out() {
    alone(|| {
        let top = home().join("top");
        for n in 0..6 {
            fs::create_dir_all(top.join(format!("d{n}"))).unwrap();
        }
        let mut world = World::in_room(&top).open();
        world.steps("key t; windows 1; wait 700; look -90 0; key e; wait 500; click; wait 500");
        assert!(world.stage.app.focused().is_some());
        fs::create_dir(top.join("new")).unwrap();
        world.steps("wait 600; key right-ctrl; wait 500; windows 1");
        world.steps("look -101 0; click; wait 500; type new; key enter");
        world.arrive(&top.join("new"));
        world.steps("windows 0");
    });
}

/// If the directory you fired from goes while you are at home, the portal closes
/// when you try it, and you stay where you are.
#[test]
fn a_portal_to_a_deleted_directory_closes() {
    alone(|| {
        let far = home().parent().unwrap().join("far");
        fs::create_dir(&far).unwrap();
        let mut world = World::in_room(&far).open();
        world.steps("wait 200; look 60 0");
        world.fire();
        world.click_on(Target::Portal);
        world.arrive(&home());
        world.steps("wait 500");
        world.look_at(Target::Portal);
        fs::remove_dir(&far).unwrap();
        world.steps("wait 500; click; wait 800");
        assert!(world.stage.app.gate_here().is_none(), "it is still open");
        assert_eq!(world.room().id.dir(), Some(&*home()));
        world.steps("key w 1200");
        assert_eq!(world.room().id.dir(), Some(&*home()));
    });
}
