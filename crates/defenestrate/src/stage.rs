//! Worlds to test in: real ones, in the same process, that draw nothing and go by a clock
//! that only moves when a test says so. Apps are played by the little app in `tests/`.
//!
//! A test does things by name, like `world.click_on(Target::Bed)`, and then looks at the
//! world itself, or at what it gives the renderer to draw. `render/tests.rs` is about
//! whether that is drawn. What needs real programs or a whole run is in `tests/`.

mod access;
mod apps;
mod cards;
mod clipboard;
mod doors;
mod locks;
mod map;
mod messages;
mod networks;
mod rooftop;
mod secrets;
mod servers;
mod session;
mod sleep;
mod slips;
mod troupe;
mod x11;

use crate::{
    Args,
    antenna::Part,
    app::Aimed,
    backend::{
        Event,
        headless::{self, Stage, Step},
    },
    input::TURN,
    rehearse,
    render::{Contents, clock, display::Show, mesh::rgb, surface::Flat},
    ticks,
    windows::{AppWindow, Spot},
};
use clap::Parser;
use defenestrate_world::{
    camera::Camera,
    hands::Item,
    home::Choice,
    roof,
    room::Room,
    sky,
    travel::{Exit, Kind},
    workspace::{RoomId, Workspace},
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
pub use troupe::Troupe;

/// Where a test has all of its files, and so what makes its process one of ours.
const PLACE: &str = "DEFENESTRATE_STAGE";
/// How long something may take by the clock on the stage.
const LONG: Duration = Duration::from_secs(20);
/// And how long something real may, such as a thread.
const PATIENCE: Duration = Duration::from_secs(20);
/// What opens a real lock. It takes Shift, and a space.
const WORD: &str = "Pa55 word";

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Run a test in a process of its own, with a home of its own, so that it never gets near
/// yours. Everything in a `#[test]` that opens a `World` goes in here.
pub fn alone<T: FnOnce()>(test: T) {
    if env::var_os(PLACE).is_some() {
        fs::write(place().join("begun"), "").unwrap();
        return test();
    }
    let name = std::any::type_name::<T>();
    let name = name.trim_end_matches("::{{closure}}");
    let (_, name) = name.split_once("::").expect("a closure in a test");
    let tmp = tempfile::tempdir().unwrap();
    let at = |name: &str| {
        let dir = tmp.path().join(name);
        fs::create_dir(&dir).unwrap();
        dir
    };
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env(PLACE, tmp.path())
        .env("HOME", at("home"))
        .env("XDG_DATA_HOME", at("share"))
        .env("XDG_DATA_DIRS", at("system"))
        .env("XDG_CACHE_HOME", at("cache"))
        .env("XDG_CONFIG_HOME", at("config"))
        .env("XDG_STATE_HOME", at("state"))
        .env("XDG_RUNTIME_DIR", at("run"))
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        // Drawing without a GPU would take a thread for every core, each time.
        .env("LP_NUM_THREADS", "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(tmp.path().join("begun").exists(), "there is no {name}");
    eprint!("{said}");
}

/// The directory of this test, with its home and everything else.
fn place() -> PathBuf {
    let place = env::var_os(PLACE).expect("this must be in alone(..)");
    let home = Path::new(&place).join("home");
    assert_eq!(env::home_dir(), Some(home), "that is not your own home");
    place.into()
}

fn home() -> PathBuf {
    place().join("home")
}

fn home_room() -> RoomId {
    RoomId::from(home().canonicalize().unwrap())
}

/// The same for several worlds, one after another.
fn each<T>(cases: &[T], check: impl Fn(&T)) {
    cases.iter().for_each(check);
}

/// Something to look at, or to click on.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    Bed,
    /// One of the signs over it, while you lie in it.
    Sign(Choice),
    /// What locks.
    Key,
    /// What shuts down.
    Button,
    FrontDoor,
    /// The portal you opened, or its other end.
    Portal,
    /// Of a workspace, back to the last directory.
    WayOut,
    /// To the roof, or down from there.
    Hatch,
    /// The one on the roof.
    Chair,
    /// Its handles, from where you can reach them.
    Antenna,
    Lever,
    /// The first door to a directory in this one, or the one out of the server room.
    Door,
    /// The gun of a workspace, on the rack.
    Gun(u32),
    /// A monitor on the desk. The first display is the one you look through.
    Display(usize),
    /// A room on the open map, as its tag names it: `~`, `~/a` or `Workspace 2`.
    OnMap(&'static str),
    /// At home, to the server room.
    ServerRoom,
    /// The floor plan in there.
    Placard,
    /// The server of this unit, such as `toaster.service`.
    Blade(&'static str),
}

/// Stands for its terminal being there from the start, where a run has `--no-terminal`.
const FIRST: &str = "first terminal";

/// What a world is to be like.
struct Setting(Vec<String>);

impl Setting {
    /// Add arguments of the program, with spaces between them.
    fn with(mut self, more: &str) -> Setting {
        self.0.extend(more.split_whitespace().map(str::to_owned));
        self
    }

    /// Lock for real, with `WORD`.
    fn locked(mut self) -> Setting {
        self.0.extend(["--password-is".into(), WORD.into()]);
        self
    }

    /// Start programs rather than have them played in here. They have to be the little
    /// app, or end by themselves.
    fn with_real_apps(self) -> Setting {
        self.with("--cues")
    }

    fn with_terminal(mut self, command: &str) -> Setting {
        self.0.extend(["--terminal".into(), command.into()]);
        self
    }

    /// Its terminal hangs there when you come, as if you had just started the program.
    fn and_start_with_it(mut self) -> Setting {
        self.0.push(FIRST.into());
        self
    }

    fn open(self) -> World {
        World::open(&self.0)
    }
}

struct World {
    stage: Stage,
    /// What the computer was told goes in here.
    told: PathBuf,
}

impl World {
    /// At the entrance of the room at home.
    fn at_home() -> Setting {
        World::in_room(&home())
    }

    fn in_room(room: &Path) -> Setting {
        Setting(vec![room.to_str().unwrap().into()])
    }

    /// Just inside the front door, as you come in.
    fn at_front_door() -> Setting {
        Setting(Vec::new())
    }

    fn open(setting: &[String]) -> World {
        let told = place().join("told");
        let given = ["defenestrate", "--headless", "--clock", "steps"];
        let given =
            given
                .into_iter()
                .chain(["--size", "800x500", "--power-log", told.to_str().unwrap()]);
        let mut all: Vec<&str> = given.collect();
        if !setting.iter().any(|arg| arg == FIRST) {
            all.push("--no-terminal");
        }
        if !setting.iter().any(|arg| arg == "--display") {
            all.extend(["--display", "990x630"]);
        }
        if !setting.iter().any(|arg| arg == "--terminal") {
            // Nothing starts it, but the program wants to know of one.
            all.extend(["--terminal", "sh"]);
        }
        all.extend(
            setting
                .iter()
                .map(String::as_str)
                .filter(|arg| *arg != FIRST),
        );
        let args = Args::try_parse_from(all).unwrap();
        let stage = match rehearse(args) {
            Ok(stage) => stage,
            Err(error) => {
                let missing = format!("{error:#}").contains("EGL without a display");
                let must = env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_some();
                assert!(missing && !must, "{error:#}");
                eprintln!("skipped: {error:#}");
                std::process::exit(0);
            }
        };
        assert!(ticks::is_stopped());
        let mut stage = stage;
        if stage.app.cues.is_none() {
            // So that no real program starts.
            stage.app.understudy = Some(stage.troupe.asked.clone());
        }
        World { stage, told }
    }

    /// Let this much time pass.
    fn pass(&mut self, time: Duration) {
        self.stage.run_for(time).unwrap();
    }

    /// Move on by one picture.
    fn frame(&mut self) {
        self.stage.frame().unwrap();
    }

    /// Let time pass until this is so. It says what that was, if it never is.
    fn until(&mut self, what: &str, is: impl Fn(&World) -> bool) {
        let end = ticks::now() + LONG;
        while !is(self) {
            assert!(ticks::now() < end, "waited {LONG:?} for {what}");
            self.frame();
        }
    }

    /// Do some steps of `--do`, for what is no different in here.
    fn steps(&mut self, steps: &str) {
        for step in headless::parse(steps).unwrap() {
            assert!(!matches!(step, Step::Screenshot(_) | Step::Shot(..)));
            let result = self.stage.step(&step);
            result.unwrap_or_else(|error| panic!("{step:?}: {error:#}"));
        }
    }

    fn room(&self) -> &Room {
        &self.stage.app.room
    }

    /// Walk or fall on until you are in this directory.
    fn arrive(&mut self, dir: &Path) {
        let room = RoomId::from(dir.canonicalize().unwrap());
        self.arrive_in(&room);
    }

    fn arrive_in(&mut self, room: &RoomId) {
        let there = |world: &World| world.room().id == *room && world.stage.app.trip.is_none();
        self.until(&format!("arriving in {room:?}"), there);
    }

    /// Put it in the middle of the picture, or the mouse on it.
    fn look_at(&mut self, target: Target) {
        if let Target::Sign(choice) = target {
            self.point_at(choice);
            return;
        }
        if let Target::OnMap(name) = target {
            self.point_on_map(name);
            return;
        }
        // It may be out of reach until you have arrived.
        self.until("your turn to look around", |w| w.stage.app.walking());
        let middle = self.middle(target);
        let to = middle - self.stage.app.camera.at;
        let up = (to.y / vec2(to.x, to.z).length()).atan();
        self.face(to.x.atan2(-to.z), up);
        let aimed = self.stage.app.aimed();
        assert!(self.is(target, &aimed), "{target:?} is not under {aimed:?}");
    }

    fn click(&mut self) {
        self.steps("click");
    }

    fn click_on(&mut self, target: Target) {
        self.look_at(target);
        self.click();
    }

    fn middle(&self, target: Target) -> Vec3 {
        let app = &self.stage.app;
        let home = || app.room.home.as_ref().expect("you are not at home");
        let exit = |is: &dyn Fn(&Exit) -> bool| {
            let exit = app.room.exits().find(is);
            exit.expect("there is no such way out").place.centre
        };
        match target {
            Target::Bed => {
                let bed = home().bed().floor;
                vec3(bed.middle().x, 0.5, bed.middle().y)
            }
            Target::Sign(choice) => home().sign(choice).centre,
            Target::Key => home().key.centre,
            Target::Button => home().button.centre,
            Target::FrontDoor => home().front_door.centre,
            Target::Portal => app.gate_here().expect("no portal").spot.quad().centre,
            Target::WayOut => exit(&|exit| exit.kind == Kind::WayOut),
            Target::Door => exit(&|exit| self.leads_in(exit)),
            Target::Hatch if app.room.is_roof() => {
                let rim = roof::rim().middle();
                vec3(rim.x, roof::RIM_HIGH, rim.y)
            }
            Target::Hatch => roof::lid().centre,
            Target::Antenna => sky::PIVOT,
            Target::Lever => app.antenna_points().face().0 - Vec3::Y * 0.12,
            Target::Chair => vec3(roof::CHAIR.x, 0.45, roof::CHAIR.y),
            Target::Gun(number) => home().rack.row(workspace(number)).centre,
            Target::Display(number) => {
                let id = app.displays.numbered(number).expect("no such display");
                app.displays.place(id).expect("no such monitor").centre
            }
            Target::ServerRoom => home().servers.centre,
            Target::Placard => app.room.hall.expect("no server room").placard().centre,
            Target::Blade(name) => app.blade(name).expect("no such server").centre,
            Target::OnMap(_) => unreachable!("that is not in the room"),
        }
    }

    /// Whether this is what you aim at, if you wanted that target.
    fn is(&self, target: Target, aimed: &Option<Aimed>) -> bool {
        let displays = &self.stage.app.displays;
        match (target, aimed) {
            (Target::Bed, Some(Aimed::Bed))
            | (Target::Key, Some(Aimed::Key))
            | (Target::Button, Some(Aimed::Button))
            | (Target::Portal, Some(Aimed::Gate))
            | (Target::Hatch, Some(Aimed::Hatch))
            | (Target::Chair, Some(Aimed::Chair))
            | (Target::Antenna, Some(Aimed::Antenna(Part::Handles)))
            | (Target::Lever, Some(Aimed::Antenna(Part::Lever)))
            | (Target::Placard, Some(Aimed::Placard)) => true,
            (Target::Blade(name), Some(Aimed::Blade(id))) => id.name == name,
            (Target::ServerRoom, Some(Aimed::Exit(exit))) => exit.kind == Kind::Servers,
            (Target::FrontDoor, Some(Aimed::Exit(exit))) => exit.kind == Kind::FrontDoor,
            (Target::WayOut, Some(Aimed::Exit(exit))) => exit.kind == Kind::WayOut,
            (Target::Door, Some(Aimed::Exit(exit))) => self.leads_in(exit),
            (Target::Gun(number), Some(Aimed::Rack(row))) => *row == workspace(number),
            (Target::Display(n), Some(Aimed::Display(id))) => displays.numbered(n) == Some(*id),
            _ => false,
        }
    }

    /// Whether it leads to a directory in this one, or home from the server room.
    fn leads_in(&self, exit: &Exit) -> bool {
        if self.room().id == RoomId::Servers {
            return exit.kind == Kind::Door;
        }
        let above = exit.to.dir().and_then(Path::parent);
        exit.kind == Kind::Door && above == self.room().id.dir()
    }

    /// Move the mouse to a sign over the bed.
    fn point_at(&mut self, choice: Choice) {
        self.until("lying in bed", |w| w.stage.app.in_bed());
        let app = &mut self.stage.app;
        let view = app.view_size();
        let on = app.camera.view_projection(view) * sign(&app.room, choice).extend(1.0);
        let on = vec2(on.x, -on.y) / on.w / 2.0 + Vec2::splat(0.5);
        let by = (on - app.cursor) * view;
        app.input(Event::Motion {
            x: by.x.into(),
            y: by.y.into(),
        });
        assert_eq!(app.choice(), Some(choice));
    }

    /// Turn to look this way.
    fn face(&mut self, yaw: f32, pitch: f32) {
        let now = self.stage.app.camera;
        self.stage.app.input(Event::Motion {
            x: f64::from(yaw - now.yaw) / TURN,
            y: f64::from(now.pitch - pitch) / TURN,
        });
    }

    /// Take the gun of a workspace off its rack, into your hands, and turn back.
    fn take_gun(&mut self, number: u32) {
        let Camera { yaw, pitch, .. } = self.stage.app.camera;
        self.click_on(Target::Gun(number));
        self.until("the gun", |w| w.holds_gun(number));
        self.face(yaw, pitch);
    }

    fn holds_gun(&self, number: u32) -> bool {
        let hands = &self.stage.app.hands;
        let gun = defenestrate_world::gun::Gun::Workspace(workspace(number));
        hands.held() == Item::Gun(gun) && !hands.changing()
    }

    /// Open a portal straight ahead.
    fn fire(&mut self) {
        let here = self.room().id.clone();
        self.stage.app.gate = None;
        self.steps("right-click");
        self.until("a portal", |w| {
            let gate = w.stage.app.gate.as_ref();
            gate.is_some_and(|gate| gate.room == here)
        });
    }

    /// What there is to draw.
    fn seen(&self) -> (Camera, Contents) {
        self.stage.app.seen()
    }

    /// Whether you see the alarm clock in the dark, and nothing of the room.
    fn shows_alarm_clock(&self) -> bool {
        let contents = self.seen().1;
        let dial = rgb(clock::DIAL).array();
        let mut shapes = contents.overlay.vertices.iter();
        contents.outside && is_black(&contents) && shapes.any(|v| v.colour == dial)
    }

    /// Whether you see nothing of the room, but maybe the clock.
    fn is_dark(&self) -> bool {
        let contents = self.seen().1;
        contents.outside && is_black(&contents)
    }

    /// What another display shows.
    fn shown_on(&self, number: usize) -> &Show {
        let displays = &self.stage.app.displays;
        let id = displays.numbered(number).expect("no such display");
        displays.shown(id).expect("nothing shown yet")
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

    /// What the computer was told, in one line.
    fn told(&self) -> String {
        let told = fs::read_to_string(&self.told).unwrap();
        told.lines().collect::<Vec<_>>().join(" ")
    }

    /// What you were told last, if it still shows.
    fn notice(&self) -> &str {
        let notice = self.stage.app.notice.as_ref();
        notice.map_or("", |(text, _)| text)
    }

    fn logged_out(&self) -> bool {
        self.stage.app.quit
    }
}

fn is_black(contents: &Contents) -> bool {
    contents.veil.is_some_and(|veil| veil.1 >= 1.0)
}

fn sign(room: &Room, choice: Choice) -> Vec3 {
    let home = room.home.as_ref().expect("you are not at home");
    home.sign(choice).centre
}

fn workspace(number: u32) -> Workspace {
    Workspace::numbered(number).expect("no such workspace")
}

/// For something real, such as another thread: the clock stands still.
fn wait_for(what: &str, mut is: impl FnMut() -> bool) {
    #[expect(
        clippy::disallowed_methods,
        reason = "the clock on the stage stands still"
    )]
    let now = Instant::now;
    let end = now() + PATIENCE;
    while !is() {
        assert!(now() < end, "waited {PATIENCE:?} for {what}");
    }
}

/// Not a test: this very program, run again as an app by the tests of cards.
#[test]
#[ignore = "the app the other tests open"]
fn little_app() {
    if env::var_os("LITTLE_APP_LOG").is_some() {
        crate::little_app::play();
    }
}

#[test]
fn a_world_has_a_home_of_its_own() {
    let yours = env::home_dir();
    alone(|| assert!(home().starts_with(place())));
    assert_eq!(env::home_dir(), yours);
}
