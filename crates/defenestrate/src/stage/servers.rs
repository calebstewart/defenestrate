//! The server room. Its units are made up.

use super::*;
use crate::servers::{News, Watcher, made_up};
use crate::{app::Subject, luggage::Program, render::rolodex::Face, sound::Background};
use defenestrate_world::units::{STEP, Side, State, Unit};
use std::{cell::RefCell, rc::Rc};

impl World {
    /// At home, by the bed, with so many made-up units behind the steel door.
    fn with_units(count: usize) -> World {
        let mut world = World::at_home().with(&format!("--units {count}")).open();
        world.click_on(Target::ServerRoom);
        world.arrive_in(&RoomId::Servers);
        world
    }

    /// Walk up to the plan and wait until it has grown.
    fn read_plan(&mut self) {
        self.click_on(Target::Placard);
        self.until("the plan to grow", |w| w.stage.app.placard_open() >= 1.0);
        self.until("standing still", |w| !w.stage.app.focus.gliding());
    }

    /// Stand in front of this unit's server and look at it.
    fn go_to(&mut self, name: &'static str) {
        let front = self.stage.app.blade(name).expect("no such server");
        let camera = &mut self.stage.app.camera;
        camera.at = (front.centre + front.normal() * 0.8).with_y(camera.at.y);
        self.look_at(Target::Blade(name));
    }

    fn marks(&self) -> Option<&str> {
        self.stage.app.marked().map(|id| &*id.name)
    }

    fn caption(&self) -> String {
        let captions = self.seen().1.captions;
        let lines = captions.iter().flat_map(|sign| &sign.text.lines);
        lines.map(|line| &*line.0).collect::<Vec<_>>().join(" ")
    }

    fn background(&self) -> Option<Background> {
        self.stage.app.sounds.surrounded_by()
    }
}

/// And you come back out of the same door.
#[test]
fn a_door_at_home_leads_to_the_racks_and_back() {
    alone(|| {
        let mut world = World::with_units(590);
        let faces = world.seen().1.faces;
        let bays = faces
            .iter()
            .filter(|(_, face)| matches!(face, Face::Bay(_)));
        assert!(bays.count() > 8, "there are racks");
        world.click_on(Target::Door);
        world.arrive(&home());
        let servers = world.room().home.as_ref().unwrap().servers.centre;
        assert!(world.stage.app.camera.at.distance(servers) < 2.0);
    });
}

#[test]
fn without_any_units_the_door_stays_shut() {
    alone(|| {
        let mut world = World::at_home().open();
        world.click_on(Target::ServerRoom);
        assert!(world.stage.app.trip.is_none());
        assert!(
            world.notice().contains("not connected"),
            "{}",
            world.notice()
        );
    });
}

/// Type a part of its name, and its server sticks out of its rack with arrows leading there,
/// until you click it or leave.
#[test]
fn the_plan_finds_a_server_and_arrows_lead_to_it() {
    alone(|| {
        let mut world = World::with_units(60);
        let plain = world.seen().1.props.vertices.len();
        world.read_plan();
        world.steps("type toas; wait 50");
        let caption = world.caption();
        assert!(
            caption.contains("toaster.service: Running. Enter"),
            "{caption}"
        );
        world.steps("key down; wait 50");
        let caption = world.caption();
        assert!(caption.contains("dev-toaster.device"), "{caption}");
        world.steps("key up; key enter");
        assert_eq!(world.marks(), Some("toaster.service"));
        assert!(world.notice().contains("Follow the arrows"));
        world.until("you to step back", |w| w.stage.app.walking());
        assert!(world.seen().1.props.vertices.len() > plain, "arrows");
        world.go_to("toaster.service");
        world.click();
        assert_eq!(world.marks(), None);

        world.stage.app.camera = defenestrate_world::camera::Camera::entering(world.room());
        world.read_plan();
        world.steps("type goldfish; key enter; wait 500");
        assert_eq!(world.marks(), Some("goldfish-feeder.service"));
        world.click_on(Target::Door);
        world.arrive(&home());
        assert_eq!(world.marks(), None);
    });
}

/// Esc clears what you typed first, and a lock puts it back on the wall.
#[test]
fn the_plan_shrinks_when_you_are_done_with_it() {
    alone(|| {
        let mut world = World::with_units(60);
        world.read_plan();
        world.steps("type nothinglikethis; wait 50");
        assert!(world.caption().contains("No server is called that"));
        world.steps("key enter; key esc; wait 50");
        assert!(world.stage.app.at_placard());
        world.steps("key esc; wait 900");
        assert!(!world.stage.app.at_placard() && world.stage.app.placard_open() == 0.0);
        world.read_plan();
        world.steps("lock now; wait 100");
        assert!(world.stage.app.outside() && !world.stage.app.at_placard());
        assert_eq!(world.stage.app.placard_open(), 0.0);
    });
}

/// Pointing at a rack enlarges it, and a click on a name in there marks that one.
#[test]
fn a_rack_on_the_plan_can_be_read() {
    alone(|| {
        let mut world = World::with_units(590);
        world.read_plan();
        let app = &world.stage.app;
        let at = app.listed_on_screen("toaster.service");
        let [rack, row] = at.map(|at| (at - app.cursor) * app.view_size());
        let input = |world: &mut World, by: Vec2| {
            world.stage.app.input(Event::Motion {
                x: by.x.into(),
                y: by.y.into(),
            });
            world.frame();
        };
        input(&mut world, rack);
        let lists = |w: &World| {
            let faces = w.seen().1.faces;
            faces
                .iter()
                .any(|(_, face)| matches!(face, Face::Listing(_)))
        };
        assert!(lists(&world));
        input(&mut world, row - rack);
        assert!(lists(&world), "it stays while you read it");
        world.click();
        assert_eq!(world.marks(), Some("toaster.service"));
    });
}

#[test]
fn a_server_says_how_its_unit_is() {
    alone(|| {
        let mut world = World::with_units(60);
        // Until it no longer says where you are.
        world.pass(ms(3000));
        world.go_to("kettle.service");
        assert!(world.caption().contains("kettle.service: Running"));
        world.steps("unit kettle.service failed; wait 50");
        assert!(world.caption().contains("kettle.service: Failed"));
        // What sticks out is a picture of its own.
        let bays = |w: &World| {
            let faces = w.seen().1.faces;
            let bays = faces
                .iter()
                .filter(|(_, face)| matches!(face, Face::Bay(_)));
            bays.count()
        };
        let failed = bays(&world);
        world.steps("unit kettle.service off; wait 50");
        assert_eq!(bays(&world), failed - 1);
        world.steps("unit kettle.service gone; wait 50");
        assert!(world.stage.app.blade("kettle.service").is_none());
        world.steps("unit kettle.service running; wait 50");
        world.look_at(Target::Blade("kettle.service"));
    });
}

/// It is a real server room: only ear buds help, whatever you look at in there.
#[test]
fn the_fans_go_on_until_you_put_your_ear_buds_in() {
    alone(|| {
        let mut world = World::at_home().with("--units 60").open();
        world.pass(ms(100));
        assert_eq!(world.background(), Some(Background::Indoors));
        world.click_on(Target::ServerRoom);
        world.arrive_in(&RoomId::Servers);
        world.pass(ms(100));
        assert_eq!(world.background(), Some(Background::Servers));
        world.read_plan();
        assert_eq!(world.background(), Some(Background::Servers), "at the plan");
        world.steps("type toaster; key enter; wait 900");
        world.go_to("toaster.service");
        world.click();
        world.pass(ms(500));
        assert_eq!(world.background(), Some(Background::Servers), "at a server");
        world.stage.app.use_buds();
        world.pass(ms(100));
        assert_eq!(world.background(), None);
        world.stage.app.use_buds();
        world.pass(ms(100));
        assert_eq!(world.background(), Some(Background::Servers));
    });
}

/// What you carry stays with you, and a new terminal comes to your hands.
#[test]
fn no_windows_hang_in_there() {
    alone(|| {
        let mut world = World::at_home().with("--units 60").open();
        world.steps("key t; wait 900");
        let held = |w: &World| w.stage.app.in_hand();
        let id = held(&world).expect("a terminal");
        world.click_on(Target::ServerRoom);
        world.arrive_in(&RoomId::Servers);
        world.steps("key e; wait 500");
        assert_eq!(held(&world), Some(id));
        assert!(world.notice().contains("No windows hang"));
        world.steps("key t; wait 900");
        let windows = &world.stage.app.windows;
        assert_eq!(windows.len(), 2);
        assert!(windows.iter().all(|window| window.spot == Spot::Carried));
        world.click_on(Target::Door);
        world.arrive(&home());
        assert!(
            world
                .stage
                .app
                .windows
                .iter()
                .all(|w| w.room == world.room().id)
        );
    });
}

/// Flashing lights ask for a picture at each of their steps and not in between, and for none
/// at all from another room.
#[test]
fn the_lights_ask_for_four_pictures_a_second() {
    alone(|| {
        let mut world = World::with_units(60);
        world.pass(ms(4000));
        let pictures = |world: &mut World| {
            let mut count = 0;
            for _ in 0..20 {
                // Without drawing, unless it is asked for.
                ticks::pass(ms(STEP / 5));
                if world.stage.app.wants_redraw() {
                    world.stage.app.skip().unwrap();
                    count += 1;
                }
            }
            count
        };
        world.stage.app.skip().unwrap();
        assert_eq!(pictures(&mut world), 4);
        // None of them in view.
        world.face(std::f32::consts::PI, 0.0);
        world.stage.app.skip().unwrap();
        assert!(!world.stage.app.lights_flash());
        assert_eq!(pictures(&mut world), 0);
        world.click_on(Target::Door);
        world.arrive(&home());
        world.pass(ms(4000));
        assert!(!world.stage.app.hall_moving());
    });
}

/// More racks come while you are in there, and nothing else moves.
#[test]
fn the_room_grows_around_you() {
    alone(|| {
        let mut world = World::with_units(3);
        let before = world.stage.app.blade("toaster.service");
        let small = world.room().floor.size();
        for i in 0..400 {
            let name = format!("late-{i}.service");
            world
                .stage
                .app
                .unit_is(&name, Some(State::Running))
                .unwrap();
        }
        world.pass(ms(100));
        assert!(world.room().floor.size().y > small.y);
        assert_eq!(world.stage.app.blade("toaster.service"), before);
        assert_eq!(world.stage.app.focus.on(), None::<&Subject>);
    });
}

/// With nowhere to hang, the terminal that you start with goes to your bag. The map then has
/// nothing to draw on a wall that is not there.
#[test]
fn a_late_first_terminal_comes_to_your_bag() {
    alone(|| {
        let mut world = World::at_home().with("--units 60").open();
        // As when the program starts.
        let app = &mut world.stage.app;
        app.luggage.first = app.open_terminal().map(Program::new);
        assert!(app.luggage.first.is_some() && app.windows.is_empty());
        let room = world.stage.app.server_room().unwrap();
        world.stage.app.enter(room, &home_room()).unwrap();
        world.until("the terminal", |w| !w.stage.app.windows.is_empty());
        assert_eq!(world.stage.app.windows[0].spot, Spot::Carried);
        world.stage.app.map_sheet();
    });
}

#[test]
fn a_way_out_from_beyond_the_racks_leads_home() {
    alone(|| {
        let mut world = World::in_room(Path::new("/")).with("--units 60").open();
        // As if you had been in there from a workspace.
        let landing = world.stage.app.camera;
        world.stage.app.remember(landing);
        let room = world.stage.app.look_into(&home_room()).unwrap();
        world
            .stage
            .app
            .enter(room, &RoomId::Workspace(workspace(1)))
            .unwrap();
        world.click_on(Target::ServerRoom);
        world.arrive_in(&RoomId::Servers);
        let beyond = world.stage.app.look_into(&RoomId::Workspace(workspace(2)));
        let back = beyond.unwrap().way_out.unwrap().to;
        assert_eq!(RoomId::from(back), home_room());
    });
}

/// A portal on a wall that moves away closes, rather than hang in the aisle.
#[test]
fn no_portal_hangs_in_the_air_once_the_room_has_grown() {
    alone(|| {
        let mut world = World::with_units(3);
        world.face(0.0, 0.0);
        world.fire();
        let gate = world.stage.app.gate.as_ref().expect("a portal");
        let wall = world.room().walls()[0].centre;
        assert!((gate.spot.quad().centre.z - wall.z).abs() < 0.1);
        for i in 0..400 {
            let name = format!("late-{i}.service");
            let app = &mut world.stage.app;
            app.unit_is(&name, Some(State::Running)).unwrap();
        }
        assert!(world.room().walls()[0].centre.z < wall.z);
        assert!(world.stage.app.gate.is_none());
    });
}

/// Or it would cover what you want to read.
#[test]
fn a_window_in_your_hands_goes_down_at_the_plan() {
    alone(|| {
        let mut world = World::at_home().with("--units 60").open();
        world.steps("key t; wait 900");
        world.click_on(Target::ServerRoom);
        world.arrive_in(&RoomId::Servers);
        assert!(world.stage.app.in_hand().is_some());
        world.read_plan();
        world.pass(ms(1000));
        assert!(world.stage.app.arms.away());
        world.steps("key esc; wait 1500");
        assert!(!world.stage.app.arms.away() && world.stage.app.in_hand().is_some());
    });
}

/// The door then leads to what is left above it, and so does one in a room that has grown.
#[test]
fn there_is_a_way_out_without_a_home() {
    alone(|| {
        let mut world = World::at_home().with("--units 3").open();
        world.steps("key t; windows 1; wait 700; key e; wait 500");
        assert!(world.hangs(&world.stage.app.windows[0]));
        world.click_on(Target::ServerRoom);
        world.arrive_in(&RoomId::Servers);
        let (away, here) = (place().join("moved"), home());
        fs::rename(&here, &away).unwrap();
        for i in 0..400 {
            let name = format!("late-{i}.service");
            let app = &mut world.stage.app;
            app.unit_is(&name, Some(State::Running)).unwrap();
        }
        world.click_on(Target::Door);
        world.arrive(&place());
        let app = &world.stage.app;
        assert_eq!(app.windows[0].room, app.room.id);
        assert!(world.hangs(&app.windows[0]));
        fs::rename(&away, &here).unwrap();
    });
}

/// Somebody who tells of both sides, and writes down when to.
struct Pretend(Rc<RefCell<Vec<bool>>>);

impl Watcher for Pretend {
    fn sides(&self) -> Vec<Side> {
        Side::ALL.to_vec()
    }

    fn watch(&self, on: bool) {
        self.0.borrow_mut().push(on);
    }
}

fn of(side: Side) -> Vec<Unit> {
    let mut units = made_up(590);
    units.retain(|unit| unit.id.side == side);
    units
}

/// As in a session: the door opens at once, and the racks fill up as each of the two answers.
/// Nothing that stands there moves for the other.
#[test]
fn the_racks_fill_up_once_systemd_answers() {
    alone(|| {
        let mut world = World::at_home().open();
        let asked = Rc::<RefCell<Vec<bool>>>::default();
        let handle = world.stage.events.handle();
        let watcher = Box::new(Pretend(asked.clone()));
        let app = &mut world.stage.app;
        app.mind_units(&handle, |_| Ok(watcher)).unwrap();
        assert_eq!(*asked.borrow(), [true]);
        world.click_on(Target::ServerRoom);
        world.arrive_in(&RoomId::Servers);
        let note = |w: &World| w.stage.app.servers.note();
        assert_eq!(note(&world), Some("Waiting for systemd"));
        let small = world.room().floor.size().y;

        world
            .stage
            .app
            .unit_news(News::Are(Side::System, of(Side::System)));
        world.pass(ms(100));
        assert_eq!(note(&world), Some("Waiting for systemd"));
        assert!(world.room().floor.size().y > small);
        let toaster = world.stage.app.blade("toaster.service").unwrap();
        world
            .stage
            .app
            .unit_news(News::Are(Side::Yours, of(Side::Yours)));
        world.pass(ms(100));
        assert_eq!(note(&world), None);
        assert_eq!(world.stage.app.blade("toaster.service"), Some(toaster));
        assert!(world.stage.app.blade("tea.service").is_some());

        // Hung, it takes nothing away.
        world.stage.app.unit_news(News::Silent(Side::System));
        assert_eq!(note(&world), Some("systemd does not answer"));
        assert!(world.stage.app.blade("toaster.service").is_some());
        world
            .stage
            .app
            .unit_news(News::Are(Side::System, of(Side::System)));
        assert_eq!(note(&world), None);

        world.click_on(Target::Door);
        world.arrive(&home());
        world.stage.app.skip().unwrap();
        let before = world.stage.app.stale;
        let mut units = of(Side::System);
        units[0].state = State::Failed;
        world.stage.app.unit_news(News::Are(Side::System, units));
        assert_eq!(world.stage.app.stale, before, "you cannot see it from here");
        assert!(asked.borrow().iter().all(|on| *on));
        let room = world
            .stage
            .app
            .look_into(&RoomId::Workspace(workspace(1)))
            .unwrap();
        world.stage.app.enter(room, &home_room()).unwrap();
        assert_eq!(asked.borrow().last(), Some(&false));
    });
}

/// Units come and go while you read the plan, and what you picked is still the same.
#[test]
fn your_pick_stays_when_others_come_and_go() {
    alone(|| {
        let mut world = World::at_home().open();
        let handle = world.stage.events.handle();
        let watcher = Box::new(Pretend(Rc::default()));
        let app = &mut world.stage.app;
        app.mind_units(&handle, |_| Ok(watcher)).unwrap();
        let scopes = |names: &[&str]| {
            let unit = |name| Unit::new(Side::Yours, format!("app-{name}.scope"), State::Running);
            News::Are(
                Side::Yours,
                names.iter().copied().filter_map(unit).collect(),
            )
        };
        app.unit_news(scopes(&["b", "c", "d"]));
        world.click_on(Target::ServerRoom);
        world.arrive_in(&RoomId::Servers);
        world.read_plan();
        world.steps("type app-; key down; wait 50");
        assert!(world.caption().contains("app-c.scope"));
        for others in [&["a", "b", "c", "d"][..], &["c"], &["b", "c"]] {
            world.stage.app.unit_news(scopes(others));
            world.pass(ms(50));
            assert!(world.caption().contains("app-c.scope"), "{others:?}");
        }
        // It has gone itself, and there is another to pick.
        world.stage.app.unit_news(scopes(&["b"]));
        world.pass(ms(50));
        assert!(world.caption().contains("app-b.scope"));
        world.steps("key enter");
        assert_eq!(world.marks(), Some("app-b.scope"));
    });
}
