//! The server room. Its units are made up.

use super::*;
use crate::servers::{News, Watcher, Wish, made_up};
use crate::{app::Subject, luggage::Program, render::rolodex::Face, sound::Background};
use defenestrate_world::{
    front::Part,
    units::{STEP, Side, State, Unit},
};
use jiff::civil::DateTime;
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

    /// Step up to this unit's server and wait until you may press something.
    fn step_up(&mut self, name: &'static str) {
        self.go_to(name);
        self.click();
        assert!(self.stage.app.at_server(), "{name}");
        self.pass(ms(700));
        assert!(!self.stage.app.focus.gliding());
    }

    /// Press the button for its log, and wait until the drawer is out.
    fn read_log(&mut self, name: &'static str) {
        self.step_up(name);
        self.press_on(name, Part::Log);
        assert!(self.stage.app.at_console());
        self.until("the drawer", |w| w.stage.app.drawer_open() == Some(1.0));
        assert!(!self.stage.app.focus.gliding());
        self.frame();
    }

    fn log(&self) -> Vec<String> {
        self.stage.app.console_says()
    }

    /// Whether anything on the screen has this in it.
    fn reads(&self, what: &str) -> bool {
        self.log().iter().any(|line| line.contains(what))
    }

    fn bar(&self) -> String {
        let log = self.log();
        log[log.len() - 2..].join(" | ")
    }

    /// Whether the picture has the screen of a console in it.
    fn has_console(&self) -> bool {
        let faces = self.seen().1.faces;
        faces
            .iter()
            .any(|(_, face)| matches!(face, Face::Console(_)))
    }

    /// Put the mouse on part of a front.
    fn point_on(&mut self, name: &str, part: Part) {
        let app = &self.stage.app;
        let at = app.on_blade(name, part).expect("no such server");
        let view = app.camera.view_projection(app.view_size());
        let ndc = view.project_point3(at);
        let at = vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0;
        let by = (at - app.cursor) * app.view_size();
        self.stage.app.input(Event::Motion {
            x: by.x.into(),
            y: by.y.into(),
        });
        self.frame();
    }

    fn press_on(&mut self, name: &str, part: Part) {
        self.point_on(name, part);
        self.click();
        self.frame();
    }

    fn state_of(&self, name: &str) -> State {
        self.stage.app.state_of(name).expect("no such unit")
    }

    fn display(&self) -> String {
        self.stage.app.display()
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
        assert!(world.stage.app.at_server(), "found");
        world.steps("key esc; wait 900");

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

    fn look(&self, _: &Unit) {}

    fn ask(&self, _: Wish) {}

    fn read(&self, _: &Unit, _: u32, _: DateTime) {}

    fn read_older(&self, _: &str) {}

    fn read_no_more(&self) {}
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

const KETTLE: &str = "kettle.service";

/// You read its display, switch it off and on again, and come back to where you stood.
#[test]
fn a_server_is_switched_by_its_buttons() {
    alone(|| {
        let mut world = World::with_units(60);
        world.go_to(KETTLE);
        let stood = world.stage.app.camera;
        world.step_up(KETTLE);
        assert!(world.display().starts_with("Running Demonstration"));
        world.point_on(KETTLE, Part::Again);
        assert_eq!(world.caption(), "Restart kettle.service");
        world.point_on(KETTLE, Part::Power);
        assert_eq!(world.caption(), "Power off kettle.service");
        world.click();
        world.frame();
        // It is what systemd says, not what you asked for.
        world.until("it to change", |w| w.state_of(KETTLE) == State::Changing);
        assert!(world.display().starts_with("Changing Asked to stop"));
        world.click();
        world.until("off", |w| w.state_of(KETTLE) == State::Off);
        world.pass(ms(600));
        assert!(world.display().starts_with("Off Demonstration"));
        world.press_on(KETTLE, Part::Again);
        assert_eq!(world.caption(), "kettle.service is off");
        assert_eq!(world.state_of(KETTLE), State::Off);
        world.press_on(KETTLE, Part::Power);
        world.until("on", |w| w.state_of(KETTLE) == State::Running);
        world.steps("key esc; wait 900");
        assert!(world.stage.app.walking());
        let back = world.stage.app.camera;
        assert!(back.at.distance(stood.at) < 0.01 && (back.yaw - stood.yaw).abs() < 0.01);
    });
}

/// The click that brings you there, and a second by mistake, switch nothing.
#[test]
fn a_double_click_switches_nothing() {
    alone(|| {
        let mut world = World::with_units(60);
        world.go_to(KETTLE);
        world.click();
        world.press_on(KETTLE, Part::Power);
        world.pass(ms(2000));
        assert_eq!(world.state_of(KETTLE), State::Running);
        assert!(world.stage.app.at_server());

        world.steps("unit kettle.service covered; unit kettle.service running; wait 100");
        world.point_on(KETTLE, Part::Power);
        world.click();
        world.click();
        world.pass(ms(2000));
        assert_eq!(world.stage.app.cover_lifted(), Some(true));
        assert_eq!(world.state_of(KETTLE), State::Running);
    });
}

/// Even if it is off before you click again.
#[test]
fn a_double_click_does_not_undo_itself() {
    alone(|| {
        let mut world = World::with_units(60);
        world.steps("systemd slow 20");
        world.step_up(KETTLE);
        world.press_on(KETTLE, Part::Power);
        world.until("off", |w| w.state_of(KETTLE) == State::Off);
        for _ in 0..3 {
            world.pass(ms(50));
            world.click();
        }
        world.pass(ms(400));
        assert_eq!(world.state_of(KETTLE), State::Off);
        world.click();
        world.until("on", |w| w.state_of(KETTLE) == State::Running);
    });
}

/// What your session hangs on has a cover. Lifting it says what would end, and it falls shut
/// once you step back.
#[test]
fn a_cover_has_to_be_lifted_first() {
    alone(|| {
        let mut world = World::with_units(60);
        world.steps("unit kettle.service covered");
        world.step_up(KETTLE);
        world.press_on(KETTLE, Part::Power);
        assert_eq!(world.stage.app.cover_lifted(), Some(true));
        assert!(world.display().starts_with("Your session hangs on this"));
        assert_eq!(world.state_of(KETTLE), State::Running);
        world.steps("key esc; wait 900");
        world.step_up(KETTLE);
        assert_eq!(world.stage.app.cover_lifted(), Some(false));
        world.point_on(KETTLE, Part::Again);
        assert!(world.caption().starts_with("Lift the cover"));
        world.click();
        world.pass(ms(600));
        world.press_on(KETTLE, Part::Power);
        assert_eq!(world.stage.app.cover_lifted(), Some(false));
        world.until("off", |w| w.state_of(KETTLE) == State::Off);

        // One that came on since you last heard is on all the same.
        world.steps("unit kettle.service bare; unit kettle.service running; wait 600");
        world.steps("unit kettle.service covered");
        world.press_on(KETTLE, Part::Power);
        world.pass(ms(1000));
        assert_eq!(world.state_of(KETTLE), State::Running);
        assert!(world.display().contains("It has a cover"));
    });
}

#[test]
fn what_nobody_should_press_has_no_button() {
    alone(|| {
        let mut world = World::with_units(60);
        for (name, says) in [
            ("bedtime.target", "cannot be switched from here"),
            ("dev-teapot.device", "Unplug it"),
            ("vacuum.service", "is masked"),
        ] {
            let before = world.state_of(name);
            world.step_up(name);
            world.press_on(name, Part::Power);
            assert!(world.caption().contains(says), "{}", world.caption());
            world.pass(ms(1000));
            assert_eq!(world.state_of(name), before);
            world.steps("key esc; wait 900");
        }
    });
}

/// Whatever goes wrong, its display says so, or a notice once you have walked on.
#[test]
fn it_says_why_it_was_not_done() {
    alone(|| {
        let mut world = World::with_units(60);
        world.step_up(KETTLE);
        for (mood, says) in [
            ("refuses", "You were not allowed to stop kettle"),
            (
                "no agent",
                "Nothing here can ask for your password, so kettle goes on",
            ),
            ("fails", "kettle took too long to stop, so systemd ended it"),
        ] {
            world.steps(&format!("systemd {mood}"));
            world.press_on(KETTLE, Part::Power);
            world.pass(ms(1300));
            assert!(world.display().starts_with(says), "{}", world.display());
        }
        world.press_on(KETTLE, Part::Power);
        world.pass(ms(1300));
        let says = "kettle did not start: its program ended with error 1";
        assert!(world.display().starts_with(says), "{}", world.display());
        assert_eq!(world.state_of(KETTLE), State::Failed);

        world.steps("systemd slow 3000");
        world.press_on(KETTLE, Part::Power);
        world.steps("key esc; wait 900");
        world.until("the news", |w| w.notice() == "kettle has started");

        world.steps("systemd silent; unit kettle.service running");
        world.step_up(KETTLE);
        assert!(world.display().starts_with("systemd does not answer"));
        world.press_on(KETTLE, Part::Power);
        world.pass(ms(1000));
        assert_eq!(world.state_of(KETTLE), State::Running);
    });
}

/// A socket starts its service again, which you should know.
#[test]
fn it_says_what_will_start_it_again() {
    alone(|| {
        let mut world = World::with_units(60);
        world.step_up("doorbell.service");
        world.press_on("doorbell.service", Part::Power);
        world.pass(ms(1000));
        let says = "doorbell is off, but doorbell.socket starts it again when somebody calls";
        assert!(world.display().starts_with(says), "{}", world.display());
    });
}

/// The display has more to say than fits, for the wheel, the keys and two small buttons.
#[test]
fn the_display_can_be_gone_through() {
    alone(|| {
        let mut world = World::with_units(60);
        world.steps("systemd fails");
        // That one has three lines.
        let name = "doorbell.socket";
        world.step_up(name);
        world.press_on(name, Part::Power);
        world.pass(ms(1000));
        let pictures = |w: &World| {
            let faces = w.seen().1.faces;
            let front = faces.into_iter().rev().find_map(|(_, face)| match face {
                Face::Bay(bay) => Some(bay),
                _ => None,
            });
            front.expect("no front")
        };
        world.point_on(name, Part::Later);
        let first = pictures(&world);
        world.steps("key down; wait 50");
        let second = pictures(&world);
        assert_ne!(first, second);
        world.steps("key up; wait 50");
        assert_eq!(first, pictures(&world));
        world.click();
        world.frame();
        assert_eq!(second, pictures(&world));
        // And no further than it goes.
        world.steps("key page-down; key page-down; key page-down; key page-down; wait 50");
        let last = pictures(&world);
        world.steps("key down; wait 50");
        assert_eq!(last, pictures(&world));
    });
}

/// From one to the next without stepping back in between, and then back to where you stood.
#[test]
fn a_click_on_the_next_one_takes_you_there() {
    const FAN: &str = "attic-fan.service";
    alone(|| {
        let mut world = World::with_units(60);
        world.go_to(FAN);
        let stood = world.stage.app.camera.at;
        world.step_up(FAN);
        let next = world.stage.app.below(FAN).expect("nothing below it");
        world.press_on(&next, Part::Power);
        world.pass(ms(700));
        assert!(world.stage.app.at_server());
        let front = world.stage.app.blade(&next).unwrap().centre;
        assert!((world.stage.app.camera.at.y - front.y).abs() < 0.01);
        world.steps("key esc; wait 900");
        assert!(world.stage.app.camera.at.distance(stood) < 0.01);
    });
}

/// One that fails sticks out of its rack, and you stay as far away from it. One that is gone
/// leaves you nothing to stand in front of.
#[test]
fn you_follow_the_server_in_front_of_you() {
    alone(|| {
        let mut world = World::with_units(60);
        world.step_up(KETTLE);
        let before = world.stage.app.camera.at;
        world.steps("unit kettle.service failed; wait 900");
        let moved = world.stage.app.camera.at.distance(before);
        assert!((moved - 0.05).abs() < 0.001, "{moved}");
        world.steps("unit kettle.service gone; wait 900");
        assert!(world.stage.app.walking());
        assert_eq!(world.notice(), "kettle.service is gone");
    });
}

/// Pam comes by herself with the slip for what you have just pressed, and what you do not
/// see because the computer is locked you hear of later.
#[test]
fn pam_comes_for_what_you_pressed() {
    alone(|| {
        let setting = World::at_home().with("--units 60 --signature hunter2");
        let mut world = setting.locked().open();
        world.click_on(Target::ServerRoom);
        world.arrive_in(&RoomId::Servers);
        world.step_up(KETTLE);
        world.steps("systemd slow 9000");
        let asks = |world: &mut World| {
            let who = crate::clerk::Who::Process(std::process::id());
            let action = "org.freedesktop.systemd1.manage-units";
            let says = "Authentication is required to stop 'kettle.service'.";
            let step = Step::Asks(who, says.into(), action.into());
            world.stage.step(&step).unwrap();
        };
        // Nobody asked for that one.
        asks(&mut world);
        world.pass(ms(500));
        assert!(!world.stage.app.slip_up());
        world.press_on(KETTLE, Part::Power);
        asks(&mut world);
        world.until("Pam", |w| w.stage.app.slip_up());
        world.steps("lock now; wait 100");
        assert!(world.stage.app.outside() && !world.stage.app.at_server());
        world.pass(ms(10_000));
        assert_eq!(world.state_of(KETTLE), State::Off);
        world.steps(&format!("type {WORD}; key enter"));
        world.pass(ms(1500));
        assert!(
            world.notice().contains("kettle is off"),
            "{}",
            world.notice()
        );
    });
}

/// It follows, stands still once you scroll up, and follows again from the end.
#[test]
fn the_console_shows_a_log_and_follows_it() {
    alone(|| {
        let mut world = World::with_units(60);
        assert!(!world.has_console());
        world.read_log(KETTLE);
        assert!(world.has_console());
        assert_eq!(world.background(), Some(Background::Servers));
        assert!(world.log()[0].contains(KETTLE) && world.log()[1].starts_with("Demonstration"));
        assert!(world.bar().starts_with("FOLLOWING"));
        world.steps("log kettle.service says It boils; wait 50");
        assert!(world.reads("kettle[") && world.reads("It boils"));
        // Another's is none of its business.
        world.steps("log toaster.service says Toast; wait 50");
        assert!(!world.reads("Toast"));

        world.stage.app.input(Event::Scroll { x: 0.0, y: -2.0 });
        world.pass(ms(50));
        assert!(!world.reads("It boils") && world.bar().starts_with("PAUSED |"));
        world.steps("log kettle.service fails It is empty; wait 50");
        assert!(!world.reads("It is empty"));
        assert!(world.bar().starts_with("PAUSED, 1 new"), "{}", world.bar());
        world.steps("key end; wait 50");
        assert!(world.reads("It is empty") && world.bar().starts_with("FOLLOWING"));

        // All the way back, through what has to be fetched first.
        for _ in 0..3 {
            world.steps("key home; wait 50");
        }
        assert!(world.reads("December 2026") && world.reads("Started kettle.service."));
        assert!(world.stage.app.at_console());
    });
}

/// However you leave, the drawer slides back in and nobody reads any more.
#[test]
fn leaving_the_console_puts_it_away() {
    alone(|| {
        let mut world = World::with_units(60);
        world.go_to(KETTLE);
        let stood = world.stage.app.camera.at;
        world.read_log(KETTLE);
        world.steps("key esc; wait 50");
        assert!(world.stage.app.at_server());
        assert!(world.stage.app.drawer_open().unwrap() < 1.0);
        world.pass(ms(1000));
        assert_eq!(world.stage.app.drawer_open(), None);
        assert!(world.display().starts_with("Running"));
        assert!(!world.has_console());
        world.steps("key esc; wait 900");
        assert!(world.stage.app.walking() && world.stage.app.camera.at.distance(stood) < 0.01);

        // The next time it follows from the newest again.
        world.read_log(KETTLE);
        world.steps("key home; wait 50; key esc; wait 900");
        world.press_on(KETTLE, Part::Log);
        world.pass(ms(900));
        assert!(world.bar().starts_with("FOLLOWING"));

        // Locking is quicker than that.
        world.stage.app.take_key();
        assert_eq!(world.stage.app.drawer_open(), None);
        assert!(!world.stage.app.at_console());
    });
}

/// A shut drawer shows what it showed last, and from there you go back to the aisle.
#[test]
fn a_shut_drawer_can_be_pulled_out() {
    alone(|| {
        let mut world = World::with_units(60);
        let rack = world.stage.app.rack_of(KETTLE);
        world.stage.app.pull_drawer(rack);
        world.pass(ms(900));
        let first = world.log()[0].clone();
        world.steps("key right; wait 50");
        let second = world.log()[0].clone();
        assert!(first != second && world.bar().starts_with("FOLLOWING"));
        world.steps("key left; key left; wait 50");
        assert_eq!(world.log()[0], first, "there is none before the first");
        world.steps("key right; key esc; wait 900");
        assert!(world.stage.app.walking());
        world.stage.app.pull_drawer(rack);
        world.pass(ms(900));
        assert_eq!(world.log()[0], second);
        world.steps("key esc; wait 900");
        assert!(world.stage.app.walking());
    });
}

#[test]
fn the_log_can_be_searched() {
    alone(|| {
        let mut world = World::with_units(60);
        world.read_log(KETTLE);
        world.steps("log kettle.service says Nobody has a Spoon; wait 50; type /spo");
        world.pass(ms(50));
        assert!(
            world.bar().starts_with("/spo   1 of 1 |"),
            "{}",
            world.bar()
        );
        world.steps("key enter; wait 50");
        assert!(world.bar().contains("/spo   1 of 1   n N: next"));
        // Of these there is only one, and it is the oldest line of all.
        world.steps("key esc; type /started; key enter; key n; key n; wait 50");
        assert!(world.bar().contains("/started   1 of 2"), "{}", world.bar());
        world.steps("type /xyzzy; wait 50");
        assert!(world.bar().contains("not found"), "{}", world.bar());
        // The first only ends the search.
        world.steps("key esc; wait 50");
        assert!(world.stage.app.at_console() && !world.bar().contains("xyzzy"));
        world.steps("key esc; wait 50");
        assert!(!world.stage.app.at_console());
    });
}

#[test]
fn it_says_if_you_may_not_read_it() {
    alone(|| {
        let mut world = World::with_units(60);
        world.steps("log barred");
        world.read_log(KETTLE);
        assert!(world.reads("Your account may not read"));
        world.steps("key esc; wait 900; key esc; wait 900");
        world.read_log("diary.service");
        assert!(!world.reads("Your account may not read"));
        // It goes while you read it, and what it has written stays.
        world.steps("unit diary.service gone; wait 50");
        assert!(world.stage.app.at_console() && world.reads("Gone") && world.reads("diary["));
        world.steps("key esc; wait 900");
        assert!(world.stage.app.walking());
    });
}

/// Nothing runs for these, so they have no such button.
#[test]
fn a_device_has_no_log() {
    alone(|| {
        let mut world = World::with_units(60);
        world.step_up("dev-teapot.device");
        world.press_on("dev-teapot.device", Part::Log);
        world.pass(ms(100));
        assert!(world.stage.app.at_server());
        assert!(!world.caption().contains("log"));
    });
}

/// A click on another server goes there, and the drawer shuts behind you.
#[test]
fn from_the_console_you_can_go_on_to_a_server() {
    alone(|| {
        let mut world = World::with_units(60);
        world.read_log(KETTLE);
        // On the screen nothing happens.
        world.click();
        world.pass(ms(50));
        assert!(world.stage.app.at_console());
        // Nor on its keys, which are below it. There are servers behind them.
        for y in [0.94, 0.97, 1.0] {
            world.stage.app.cursor = vec2(0.5, y);
            world.frame();
            assert!(!world.caption().contains("Click"), "{}", world.caption());
            world.click();
            assert!(world.stage.app.at_console());
        }
        let servers = (0..40).flat_map(|x| (0..40).map(move |y| vec2(x as f32, y as f32) / 40.0));
        let found = servers.into_iter().any(|at| {
            world.stage.app.cursor = at;
            world.frame();
            world.caption().contains("Click to step up")
        });
        assert!(found, "no other server to be seen");
        world.click();
        assert!(world.stage.app.at_server());
        world.pass(ms(1000));
        assert_eq!(world.stage.app.drawer_open(), None);
    });
}
