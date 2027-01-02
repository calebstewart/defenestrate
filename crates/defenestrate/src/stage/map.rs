//! The map in your bag, and going where it says.

use super::*;
use crate::render::rolodex::Face;

/// Take it out with the wheel, with nothing else in the bag, and unfold it.
const MAP: &str = "scroll -1; scroll -1; wait 500; right-click; wait 800";
/// Start a terminal and hang it where you look.
const HANG: &str = "key t; wait 900; key e; wait 500";

impl World {
    /// The rooms on the map, as their tags name them.
    fn on_the_map(&self) -> Vec<String> {
        let sheet = self.stage.app.map_sheet();
        let home = defenestrate_world::scan::home();
        let stops = sheet.stops.iter();
        stops.map(|s| path_of(&s.id, home.as_deref())).collect()
    }

    /// Unfold it and wait until it is open.
    fn unfold(&mut self) {
        self.steps(MAP);
        self.until("the map to open", |w| w.stage.app.map_open() >= 1.0);
        assert!(self.stage.app.at_map());
    }

    /// Move the mouse to a room on the open map.
    pub(super) fn point_on_map(&mut self, name: &str) {
        let app = &self.stage.app;
        let sheet = app.map_sheet();
        let home = defenestrate_world::scan::home();
        let stop = sheet
            .stops
            .iter()
            .find(|s| path_of(&s.id, home.as_deref()) == name);
        let stop = stop.unwrap_or_else(|| panic!("{name} is not on the map"));
        let on = app.on_map((stop.at + stop.size / 2).as_vec2());
        let by = (on - app.cursor) * app.view_size();
        self.stage.app.input(Event::Motion {
            x: by.x.into(),
            y: by.y.into(),
        });
        self.frame();
        let app = &self.stage.app;
        let on = app
            .map_sheet()
            .stops
            .iter()
            .position(|s| path_of(&s.id, home.as_deref()) == name);
        assert!(
            on.is_some() && app.map_pointed() == on,
            "{name} is not under the mouse"
        );
    }

    fn shows_map(&self) -> bool {
        let faces = self.seen().1.faces;
        faces
            .iter()
            .any(|(_, face)| matches!(face, Face::Map { .. }))
    }

    /// The portal here is the home gun's, and leads home.
    fn portal_home_here(&self) -> bool {
        let app = &self.stage.app;
        let mouth = app.gate_here();
        let home = RoomId::from(home().canonicalize().unwrap());
        mouth.is_some_and(|mouth| !mouth.back && mouth.to == home)
    }
}

use defenestrate_world::map::path_of;

/// Home is always on it, and so is where you are, but of the other rooms only those with
/// windows. It folds again with Esc, and stays in your hands.
#[test]
fn it_shows_home_and_the_rooms_with_windows() {
    alone(|| {
        for dir in ["a", "b", "a/deep"] {
            fs::create_dir_all(home().join(dir)).unwrap();
        }
        let mut world = World::in_room(&home().join("a/deep")).open();
        world.steps(HANG);
        world.unfold();
        assert_eq!(world.on_the_map(), ["~", "~/a/deep"]);
        assert!(world.shows_map());
        world.steps("key esc");
        world.until("it to fold", |w| w.stage.app.map_open() == 0.0);
        assert!(!world.stage.app.at_map() && !world.shows_map());
        assert_eq!(world.stage.app.hands.held(), Item::Map);
    });
}

/// You come out of a portal home on a side wall, which closes the one that was open. It
/// takes you home, and from there back.
#[test]
fn a_room_on_the_map_is_a_portal_away() {
    alone(|| {
        let far = home().join("far");
        fs::create_dir(&far).unwrap();
        let mut world = World::in_room(&far).open();
        world.steps(HANG);
        world.unfold();
        world.click_on(Target::OnMap("~"));
        world.arrive(&home());
        // Home needs no portal home, and so what was open stays.
        assert!(world.stage.app.gate.is_none());
        world.take_gun(2);
        world.steps("look 60 0");
        world.fire();
        world.steps("scroll -1; scroll -1; scroll -1");
        world.until("the map", |w| w.stage.app.hands.held() == Item::Map);
        world.steps("wait 600; right-click; wait 800");
        world.until("the map to open", |w| w.stage.app.map_open() >= 1.0);
        world.click_on(Target::OnMap("~/far"));
        world.arrive(&far);
        assert!(world.portal_home_here(), "the workspace's portal closed");
        let Some(mouth) = world.stage.app.gate_here() else {
            unreachable!()
        };
        let defenestrate_world::gun::Spot::Wall(wall) = mouth.spot else {
            panic!("{:?} is not on a wall", mouth.spot);
        };
        assert!(wall.normal().x.abs() > 0.99, "on a side wall");
        // Your back is to it.
        let camera = world.stage.app.camera;
        assert!(camera.forward().dot(wall.normal()) > 0.9);
        world.click_on(Target::Portal);
        world.arrive(&home());
    });
}

/// In a workspace too, where its way out stays where it was.
#[test]
fn a_workspace_on_the_map_gets_a_portal_home() {
    alone(|| {
        let mut world = World::at_home().open();
        world.take_gun(3);
        world.steps("look 60 0");
        world.fire();
        world.click_on(Target::Portal);
        world.arrive_in(&RoomId::Workspace(workspace(3)));
        world.steps(HANG);
        world.click_on(Target::WayOut);
        world.arrive(&home());
        // Past the home gun, round to the map.
        world.steps("scroll -1");
        world.unfold();
        assert_eq!(world.on_the_map(), ["~", "Workspace 3"]);
        // The keys get there too: from where you are, the next.
        world.steps("key down; key enter");
        world.arrive_in(&RoomId::Workspace(workspace(3)));
        assert!(world.portal_home_here());
        assert!(world.room().way_out.is_some());
    });
}

/// A room that went meanwhile is struck out, and you stay where you are with the map open.
#[test]
fn a_room_that_is_gone_keeps_you_here() {
    alone(|| {
        let gone = home().join("gone");
        fs::create_dir(&gone).unwrap();
        let mut world = World::in_room(&gone).open();
        world.steps(HANG);
        world.unfold();
        world.click_on(Target::OnMap("~"));
        world.arrive(&home());
        fs::remove_dir(&gone).unwrap();
        world.steps("wait 600; right-click; wait 800");
        world.until("the map to open", |w| w.stage.app.map_open() >= 1.0);
        world.click_on(Target::OnMap("~/gone"));
        world.steps("wait 1000");
        assert_eq!(
            world.room().id,
            RoomId::from(home().canonicalize().unwrap())
        );
        assert!(world.stage.app.at_map() && world.stage.app.trip.is_none());
        let sheet = world.stage.app.map_sheet();
        assert!(sheet.stops.iter().any(|stop| stop.gone));
        assert_ne!(world.notice(), "");
    });
}

/// Outside nobody sees that you had it open, and it is folded when you are back.
#[test]
fn the_porch_shows_nothing_of_it() {
    alone(|| {
        let seen = [false, true].map(|open| {
            let mut world = World::at_home().locked().open();
            world.steps("wait 300");
            if open {
                world.unfold();
            }
            world.steps("lock now; wait 3500; key a; wait 1200; wait 800");
            assert!(world.seen().1.outside);
            assert!(!world.stage.app.at_map());
            world.seen()
        });
        assert!(seen[0] == seen[1]);
    });
}
