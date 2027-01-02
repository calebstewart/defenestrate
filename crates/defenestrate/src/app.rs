//! The running program: the room you are in and the windows hanging in it.

use crate::{
    antenna::{self, Mast},
    battery::Battery,
    beeper::Belt,
    boom::Boom,
    buds::Buds,
    clerk::Clerk,
    clipboard::Clipboard,
    clock::Clock,
    coffee::Coffee,
    cues::Cues,
    displays::{DisplayId, Displays},
    doze::{Bedroom, Doze},
    files::Watch,
    fullscreen::Fullscreen,
    guard::Guard,
    gun::{Bolt, Gate, Left},
    hands::OpenBag,
    home::Rest,
    input::Held,
    keepsakes::Keepsakes,
    ladder::Ladder,
    lamps::Lamps,
    launcher::{Cargo, Launcher},
    lens::Optics,
    lift::Holding,
    lock::Porch,
    luggage::Luggage,
    matches::Matches,
    parcels::Parcels,
    power::Power,
    render::{
        Contents, Mark, Pane, Scene, Sign, cozy,
        home::{bed_outline, button_label, key_label, window_label},
        ladder::ring,
        lift::grouped,
        mesh::Colour,
        surface,
        text::Text,
    },
    roof::Hatch,
    servers::Servers,
    shutdown::Shutdown,
    sound::{Noise, Sounds},
    tablet::Tablet,
    ticks,
    trash::Trash,
    walkman::Walkman,
    wayland::Protocols,
    windows::AppWindow,
    x11::X11,
};
use anyhow::Result;
use defenestrate_world::{
    aim::{Hit, aim, along, onto},
    board::Board,
    cabinet::{Folder, REACH},
    camera::{Camera, EYE, RUN},
    carry::{Arms, Flight},
    focus::Focus,
    gun::Spot,
    hands::Hands,
    hop::Hop,
    lens::Lens,
    monitor::Monitor,
    roof::ABOVE_IT,
    room::{Look, Place, Room, SIGN_WIDTH},
    travel::{Exit, Journey, Kind},
    units::UnitId,
    workspace::{RoomId, Workspace},
};
use glam::{Vec2, Vec3, vec2, vec3};
use smithay::{
    backend::renderer::glow::GlowRenderer,
    desktop::{PopupGrab, PopupManager, utils::with_surfaces_surface_tree},
    input::{Seat, keyboard::KeyboardHandle, pointer::PointerHandle},
    output::Output,
    reexports::calloop::LoopHandle,
    reexports::wayland_server::{DisplayHandle, protocol::wl_surface::WlSurface},
    utils::Transform,
    wayland::{compositor::send_surface_state, fractional_scale::with_fractional_scale},
};
use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// The world moves on by this much at a time at most, however long a picture took.
const LONGEST_FRAME: Duration = Duration::from_millis(50);

/// A window's number, for as long as it is open.
pub type Id = u32;

/// What can hold your attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    Window(Id),
    Cabinet,
    /// The board in the lift.
    Board,
    /// The signs over the bed.
    Bed,
    /// The way down from the home room's window.
    Sill,
    /// The bag at your side.
    Bag,
    /// The floor in front of the trash can, with all that was in it.
    Floor,
    /// The tablet, held up in front of you, while it has no window to show.
    Raised,
    /// The Rolodex, open in front of you.
    Rolodex,
    /// The map, unfolded in front of you.
    Map,
    /// The clipboard, held up.
    Clipboard,
    /// The folder of a file you hold, open in front of you.
    Folder,
    /// A photo or a tape, held up.
    Print,
    /// The beeper, held up to read.
    Beeper,
    /// The Walkman, held up to turn.
    Walkman,
    /// The clock on the wall, from up the ladder.
    Ladder,
    /// The view, from the lawn chair on the roof.
    Chair,
    /// The antenna, with its handles in your hands.
    Antenna,
    /// The floor plan of the server room, as large as the view.
    Placard,
    /// The front of a server there.
    Server,
    /// The screen of a rack's console.
    Console,
}

/// What the crosshair is on.
#[derive(Debug)]
pub enum Aimed {
    Window(Id, Hit),
    Exit(Exit),
    /// A row of the rack.
    Rack(Workspace),
    /// The camera's or the camcorder's place on the dresser.
    Lens(Lens),
    /// The matchbox's place on the nightstand.
    Matches,
    Candle,
    Cabinet,
    /// The real window: with something in your hands to throw out of it, or at
    /// home to climb out of. On the roof, the air over the railing.
    Outside,
    /// The boom mic in front of you.
    Mic,
    /// The one that shuts down.
    Button,
    /// The one that locks.
    Key,
    /// What hangs from the lamp.
    Cord,
    /// The one on the wall, near enough to climb up to.
    Clock,
    /// The portal you opened yourself.
    Gate,
    /// Up to the roof, or down from there.
    Hatch,
    /// The one on the roof.
    Chair,
    Antenna(antenna::Part),
    /// A server in a rack of the server room.
    Blade(UnitId),
    /// The drawer of a rack there, shut.
    Console(defenestrate_world::hall::Rack),
    /// The floor plan there.
    Placard,
    Bed,
    /// A monitor on the desk: with a window in your hands, or no window on it.
    Display(DisplayId),
    /// The two beside the cabinet that do something with a file.
    Trash,
    Copier,
}

/// Signs farther off than this are left out: too small to read anyway.
const SIGHT: f32 = 24.0;
/// Pixels to the metre on signs over doors.
const SIGN_DENSITY: f32 = 400.0;
/// And on the tabs of folders.
const TAB_DENSITY: f32 = 900.0;

pub struct App {
    pub display: DisplayHandle,
    pub events: LoopHandle<'static, App>,
    pub protocols: Protocols,
    pub seat: Seat<App>,
    pub keyboard: KeyboardHandle<App>,
    pub pointer: PointerHandle<App>,
    pub output: Output,

    pub renderer: GlowRenderer,
    pub scene: Scene,
    /// The picture's size in pixels.
    pub view: (i32, i32),
    /// The real display, which windows get their size from.
    pub monitor: Monitor,
    /// The one we seem to have moved to, and since when.
    pub moving: Option<(Monitor, Instant)>,
    /// How densely apps draw: pixels per app pixel.
    pub scale: f32,
    /// When the picture last changed size, if the scale does not follow yet.
    pub resized: Option<Instant>,

    pub room: Room,
    pub camera: Camera,
    pub focus: Focus<Subject>,
    pub hop: Hop,
    pub sounds: Sounds,
    pub trip: Option<Journey>,
    pub watch: Watch,
    /// How many folders have been flicked past in the open drawer.
    pub drawer: usize,
    /// The board in this room's lift.
    pub board: Board,
    pub holding: Option<Holding>,
    /// Where the way out you last used leads. It does nothing more until you
    /// step away from it or stop walking.
    pub refused: Option<RoomId>,
    /// Where the way out of a workspace leads.
    pub left: Option<Left>,
    /// What to say on arriving, if not where you are.
    pub news: Option<String>,
    /// The guns you took off the rack, in its order.
    pub guns: Vec<Workspace>,
    /// Something to say, and until when.
    pub notice: Option<(String, Instant)>,
    /// Where the mouse is on the focused window, or on the screen if that is
    /// the cabinet, a board, the Rolodex, the floor, the clock or what is on your belt: from (0, 0) to
    /// (1, 1).
    pub cursor: Vec2,
    pub held: Held,
    pub windows: Vec<AppWindow>,
    /// The one that fills the screen.
    pub fullscreen: Fullscreen,
    pub next_id: Id,
    pub popups: PopupManager,
    /// The open menu, if it asked for all clicks and keys.
    pub menu: Option<PopupGrab<App>>,
    /// What you hold moves with these.
    pub arms: Arms,
    pub hands: Hands,
    pub bag: Option<OpenBag>,
    /// How often you have looked in the bag.
    pub tosses: u64,
    pub tablet: Tablet,
    pub displays: Displays,
    pub launcher: Launcher,
    pub map: crate::map::Map,
    pub clipboard: Clipboard,
    pub servers: Servers,
    pub luggage: Luggage,
    pub parcels: Parcels,
    pub keepsakes: Keepsakes,
    pub optics: Optics,
    pub buds: Buds,
    pub coffee: Coffee,
    pub matches: Matches,
    pub lamps: Lamps,
    pub ladder: Ladder,
    pub hatch: Hatch,
    pub mast: Mast,
    pub trash: Trash,
    pub belt: Belt,
    pub x11: X11,
    pub walkman: Walkman,
    pub boom: Boom,
    pub battery: Battery,
    /// Who has the slips for you to sign.
    pub clerk: Clerk,
    /// Closed windows on their way out.
    pub flights: Vec<(Flight, Cargo)>,

    pub gate: Option<Gate>,
    pub bolt: Option<Bolt>,
    /// How far the gun has jumped back: 1 just after a shot, 0 at rest.
    pub kick: f32,
    pub rest: Rest,
    pub doze: Doze,
    pub clock: Clock,
    /// Where you wake up.
    pub bedroom: Bedroom,
    pub porch: Porch,
    pub guard: Guard,
    /// The last picture had nothing of the inside in it, whichever display it was for.
    pub plain: bool,
    pub shutdown: Shutdown,
    /// The computer, if this is more than a game to it.
    pub power: Power,
    /// You have logged out. It is time to stop.
    pub quit: bool,

    /// The command that opens a terminal, and the socket it should use.
    pub terminal: Vec<String>,
    pub socket: std::ffi::OsString,
    /// The command that opens a file.
    pub opener: Vec<String>,
    /// What we started, and in which room.
    pub children: Vec<(Child, RoomId)>,
    /// In a test that plays the apps itself: the programs it has yet to play.
    #[cfg(test)]
    pub understudy: Option<Rc<std::cell::RefCell<Vec<Command>>>>,

    /// How the programs we start say when they are done, if they do.
    pub cues: Option<Rc<Cues>>,

    pub started: Instant,
    pub last_frame: Instant,
    /// Something changed that the last picture does not show.
    pub stale: bool,
    /// The user wants the mouse back.
    pub free_mouse: bool,
}

/// How long the picture has to keep its size before apps draw to match, and how
/// long we have to be on another display before they do.
const RESIZED: Duration = Duration::from_millis(200);
const MOVED: Duration = Duration::from_millis(500);

/// A sentence starts with it.
pub fn capital(text: &str) -> String {
    let mut all = text.chars();
    let first = all.next().into_iter().flat_map(char::to_uppercase);
    first.chain(all).collect()
}

impl App {
    pub fn time(&self) -> Duration {
        ticks::since(self.started)
    }

    pub fn view_size(&self) -> Vec2 {
        vec2(self.view.0 as f32, self.view.1 as f32)
    }

    pub fn resize(&mut self, view: (i32, i32)) {
        if view != self.view {
            self.view = view;
            self.resized = Some(ticks::now());
            self.keep_snapped();
            self.stale = true;
        }
    }

    /// Follow a new size of the picture, and the display we are on now, once
    /// they stay as they are. Every app has to draw anew for it.
    pub fn settle(&mut self, monitor: Option<Monitor>) {
        match monitor.filter(|monitor| *monitor != self.monitor) {
            Some(monitor) => match self.moving {
                Some((to, since)) if to == monitor => {
                    if ticks::since(since) >= MOVED {
                        self.moving = None;
                        self.monitor = monitor;
                        self.stop_filling();
                        self.rescale();
                    }
                }
                _ => self.moving = Some((monitor, ticks::now())),
            },
            None => self.moving = None,
        }
        if self.resized.is_some_and(|at| ticks::since(at) >= RESIZED) {
            self.rescale();
        }
        self.settle_displays();
    }

    /// Whether to call that again soon.
    pub fn settling(&self) -> bool {
        self.moving.is_some()
            || self.resized.is_some()
            || self.displays_settling()
            || self.doze.leaving()
            || self.lights_flash()
    }

    fn rescale(&mut self) {
        self.resized = None;
        self.scale = self.monitor.density(self.view_size());
        self.refill();
        self.announce_output();
        for window in &mut self.windows {
            window.changed = true;
        }
        self.keep_snapped();
        self.stale = true;
    }

    /// Tell the apps how big and how dense the screen is.
    pub fn announce_output(&mut self) {
        // The display, not the picture: apps may go by its size.
        let size = (self.monitor.size * self.scale).round().as_ivec2();
        let mode = smithay::output::Mode {
            size: (size.x, size.y).into(),
            refresh: 60_000,
        };
        let scale = smithay::output::Scale::Fractional(self.scale.into());
        self.output
            .change_current_state(Some(mode), None, Some(scale), None);
        self.output.set_preferred(mode);
        for window in &self.windows {
            self.announce_scale(window);
        }
    }

    pub fn announce_scale(&self, window: &AppWindow) {
        let (window, scale) = (&window.window, self.scale_of(window));
        let announce = |surface: &WlSurface, states: &_| {
            self.output.enter(surface);
            // For apps that only know whole scales. We shrink what they draw.
            let whole = scale.ceil() as i32;
            send_surface_state(surface, states, whole, Transform::Normal);
            with_fractional_scale(states, |s| s.set_preferred_scale(scale.into()));
        };
        window.with_surfaces(announce);
        if let Some(toplevel) = window.toplevel() {
            for (popup, _) in PopupManager::popups_for_surface(toplevel.wl_surface()) {
                with_surfaces_surface_tree(popup.wl_surface(), announce);
            }
        }
    }

    /// Whether keys and mouse move you about.
    pub fn walking(&self) -> bool {
        self.focus.walking()
            && self.trip.is_none()
            && !self.outside()
            && !self.ending()
            && !self.trash.busy()
            && !self.slip_up()
    }

    pub fn aimed(&self) -> Option<Aimed> {
        // With your hands full, windows, files and the bed are out of reach.
        let carrying = self.hands_full();
        if self.holding_up() {
            return None;
        }
        if self.boom_aimed() {
            // In front of everything, whatever you hold.
            return Some(Aimed::Mic);
        }
        let (at, way) = (self.camera.at, self.camera.forward());
        if self.trash.in_hand() {
            // There is only one thing to do with that.
            let hit = aim(&self.camera, [self.room.outside])?;
            let seen = self.room.in_sight(at, at + way * (hit.distance - 0.02));
            return seen.then_some(Aimed::Outside);
        }
        let mut found: Vec<(f32, Aimed)> = Vec::new();
        let exits: Vec<_> = self.room.exits().collect();
        if let Some(hit) = aim(&self.camera, exits.iter().map(|e| e.place)) {
            found.push((hit.distance, Aimed::Exit(exits[hit.index].clone())));
        }
        if let Some(gate) = self.gate_here()
            && let Some((_, distance)) = onto(at, way, &gate.spot.quad())
        {
            found.push((distance, Aimed::Gate));
        }
        let hatch = self.room.hatch(at, way);
        found.extend(hatch.map(|distance| (distance, Aimed::Hatch)));
        let throws = carrying || self.keepsake_in_hand().is_some();
        if self.room.is_roof() {
            let over = self.room.over(at, way).filter(|_| throws);
            found.extend(over.map(|distance| (distance, Aimed::Outside)));
        } else if throws || self.room.home.is_some() {
            let hit = aim(&self.camera, [self.room.outside]);
            found.extend(hit.map(|hit| (hit.distance, Aimed::Outside)));
        }
        found.extend(self.aimed_monitor());
        found.extend(self.aimed_in_hall(carrying));
        let key = self.room.home.as_ref().map(|home| home.key);
        let hit = aim(&self.camera, key);
        found.extend(hit.map(|hit| (hit.distance, Aimed::Key)));
        if !carrying {
            let button = self.room.home.as_ref().map(|home| home.button);
            let hit = aim(&self.camera, button);
            found.extend(hit.map(|hit| (hit.distance, Aimed::Button)));
            let hit = aim(&self.camera, self.room.cabinet_front());
            found.extend(hit.map(|hit| (hit.distance, Aimed::Cabinet)));
            for (machine, aimed) in [
                (self.room.trash(), Aimed::Trash),
                (self.room.copier(), Aimed::Copier),
            ] {
                let hit = machine.and_then(|machine| machine.hit(at, way));
                found.extend(hit.map(|distance| (distance, aimed)));
            }
            let window = self.aimed_window();
            found.extend(window.map(|(id, hit)| (hit.distance, Aimed::Window(id, hit))));
            let rack = self.room.home.as_ref().map(|home| home.rack);
            let rows = rack
                .iter()
                .flat_map(|rack| Workspace::all().map(|w| rack.row(w)));
            let hit = aim(&self.camera, rows);
            found.extend(hit.and_then(|hit| {
                let row = Workspace::all().nth(hit.index)?;
                Some((hit.distance, Aimed::Rack(row)))
            }));
            if let Some(home) = &self.room.home {
                for lens in Lens::ALL {
                    let hit = home.stand(lens).hit(at, way);
                    found.extend(hit.map(|distance| (distance, Aimed::Lens(lens))));
                }
                let hit = home.candle().hit(at, way);
                found.extend(hit.map(|distance| (distance, Aimed::Candle)));
            }
            let chair = self.room.chair(at, way);
            found.extend(chair.map(|distance| (distance, Aimed::Chair)));
            found.extend(self.aimed_antenna());
            let cord = (!self.room.is_roof()).then(|| self.room.cord());
            let hit = cord.and_then(|cord| cord.hit(at, way));
            found.extend(hit.map(|distance| (distance, Aimed::Cord)));
            let clock = self.clock_in_reach().then(|| self.room.clock());
            let hit = aim(&self.camera, clock);
            found.extend(hit.map(|hit| (hit.distance, Aimed::Clock)));
            if let Some(home) = &self.room.home {
                if let Some(distance) = home.sees_matchbox(at, way) {
                    // Also over the bed.
                    found.push((distance, Aimed::Matches));
                } else {
                    let hit = home.bed().hit(at, way);
                    found.extend(hit.map(|distance| (distance, Aimed::Bed)));
                }
            }
        }
        let nearest = found.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
        // A wall that hides the nearest hides everything beyond it too.
        nearest
            .filter(|(distance, _)| self.room.in_sight(at, at + way * (distance - 0.02)))
            .map(|(_, aimed)| aimed)
    }

    /// The folder under the mouse, as a file's number.
    pub fn picked(&self, folders: &[Folder]) -> Option<usize> {
        let way = self.camera.through(self.cursor, self.view_size());
        let places = folders.iter().flat_map(|f| [f.card, f.tab]);
        let hit = along(self.camera.at, way, places)?;
        Some(folders[hit.index / 2].file)
    }

    pub fn focused(&self) -> Option<&AppWindow> {
        match self.focus.on() {
            Some(Subject::Window(id)) => self.window(*id),
            _ => None,
        }
    }

    /// The view square in front of a window.
    pub fn facing(&self, window: &AppWindow) -> Camera {
        let faced = self.faced(window);
        if self.fills(faced) {
            let (place, scale) = (self.face(faced), self.scale_of(faced));
            let view = self.view_size();
            return Camera::filled(&self.room, &place, faced.pixels(), scale, view);
        }
        self.facing_place(self.face(faced), faced.pixels(), self.scale_of(faced))
    }

    /// The same, for something this many app pixels large, drawn this densely.
    pub fn facing_place(&self, place: Place, pixels: Vec2, scale: f32) -> Camera {
        Camera::snapped(&self.room, &place, pixels, scale, self.view_size())
    }

    /// Follow a snapped window that changed size, or a screen that did.
    pub fn keep_snapped(&mut self) {
        if let Some(window) = self.focused() {
            let view = self.facing(window);
            self.focus.resnap(&self.camera, view);
        } else if self.focus.on() == Some(&Subject::Board)
            && let Some(view) = self.room.at_board(self.view_size())
        {
            self.focus.resnap(&self.camera, view);
        } else if self.focus.on() == Some(&Subject::Floor) && !self.trash.busy() {
            let view = self.room.at_trash(self.view_size());
            self.focus.resnap(&self.camera, view);
        } else if self.at_server() {
            self.keep_at_server();
        } else if self.at_console() {
            self.keep_at_console();
        }
    }

    /// How many windows in this room have something to show.
    pub fn windows_shown(&self) -> usize {
        self.here().filter(|w| w.picture.is_some()).count()
    }

    /// How many menus have something to show.
    pub fn menus_shown(&self) -> usize {
        self.windows.iter().map(|w| w.menus.len()).sum()
    }

    pub fn wants_redraw(&self) -> bool {
        if self.outside() {
            // The room stands still, and the porch has no clock.
            let turned = self.alarm_clock_shows() && self.clock.turned();
            let moving = self.porch.moving() || self.walkman_moving() || self.boom_moving();
            return self.stale || moving || turned;
        }
        let expired = |(_, until): &(String, Instant)| ticks::now() >= *until;
        self.stale
            || self.clock.turned()
            || self.doze.lids().is_some()
            || self.focus.gliding()
            || self.arriving()
            || self.trip.is_some()
            || self.hop.in_air()
            || self.holding.is_some()
            || self.flying()
            || self.shooting()
            || self.living()
            || self.rummaging()
            || self.raising()
            || self.launching()
            || self.unfolding()
            || self.clipboard_moving()
            || self.hall_moving()
            || self.unpacking()
            || self.handling_files()
            || self.optics.moving()
            || self.developing()
            || self.trash.moving()
            || self.beeping()
            || self.walkman_moving()
            || self.boom_moving()
            || self.clerk_moving()
            || self.coffee_moving()
            || self.matches_moving()
            || self.ladder_moving()
            || self.hatch_moving()
            || self.antenna_moving()
            || self.porch.moving()
            || self.notice.as_ref().is_some_and(expired)
            || (self.walking() && self.held.walking())
    }

    /// Draw a frame, moving you along by the time since the last one.
    pub fn draw(&mut self) -> Result<()> {
        self.frame(true)
    }

    /// The same without the drawing, for when nobody looks.
    pub fn skip(&mut self) -> Result<()> {
        self.frame(false)
    }

    fn frame(&mut self, draws: bool) -> Result<()> {
        // After a rest the last frame is long gone, but you only just set off.
        let dt = ticks::since(self.last_frame)
            .min(LONGEST_FRAME)
            .as_secs_f32();
        self.last_frame = ticks::now();
        self.stale = false;
        self.clock.shown();
        self.servers.shown(self.time());
        self.watch_filling();
        self.fit_windows();
        self.plain = self.outside();
        if self.plain {
            // Apps may come and go, but nothing else happens in there.
            self.picture_windows()?;
            if draws {
                self.paint()?;
            }
            self.doze.drawn();
            // Only now, so that the first picture is plain dark.
            self.wait_outside(dt);
            return Ok(());
        }
        self.advance(dt)?;
        self.picture_windows()?;
        let gl = self.renderer.with_context(Arc::clone)?;
        self.develop(&gl)?;
        if draws {
            self.letter_tape();
            self.paint()?;
        }
        Ok(())
    }

    /// Draw what there is to see.
    fn paint(&mut self) -> Result<()> {
        let gl = self.renderer.with_context(Arc::clone)?;
        let (view, contents) = self.seen();
        if contents.outside {
            return self.scene.draw(&gl, self.view, &view, &contents, None);
        }
        self.scene.relight(&gl, &self.room, contents.light);
        // Nothing is ever filmed but this.
        let film = self.optics.reel();
        self.scene.draw(&gl, self.view, &view, &contents, film)
    }

    /// All there is to see on the main display, and from where. The next picture is made
    /// of this and nothing else, but for the room around it. And if it says that you are
    /// outside, that is not in it either.
    pub fn seen(&self) -> (Camera, Contents) {
        if self.outside() {
            return (self.porch_view(), self.porch_contents());
        }
        let contents = if self.nothing_else() {
            self.screen_contents()
        } else {
            self.contents(false)
        };
        (self.camera, contents)
    }

    /// Whether threads of ours are still at work on something that the world waits for.
    pub fn working(&self) -> bool {
        self.trash.looking() || self.unfinished().is_some() || self.clipboard.working()
    }

    /// Move on by all the time that has passed since the last picture, without
    /// drawing. For steps that go by the clock, on a machine too busy to keep up.
    pub fn catch_up(&mut self) -> Result<()> {
        while ticks::since(self.last_frame) > LONGEST_FRAME {
            self.last_frame += LONGEST_FRAME;
            let dt = LONGEST_FRAME.as_secs_f32();
            if self.outside() {
                self.wait_outside(dt);
            } else {
                self.advance(dt)?;
            }
        }
        Ok(())
    }

    /// Everything that happens by itself in `dt` seconds.
    fn advance(&mut self, dt: f32) -> Result<()> {
        self.wait_outside(dt);
        let (at, room) = (self.camera.at, self.room.id.clone());
        self.move_along(dt)?;
        // The floor you covered, however you did, but not from room to room.
        let walked = if self.room.id == room {
            let moved = self.camera.at - at;
            vec2(moved.x, moved.z).length()
        } else {
            0.0
        };
        let landed = self.arms.walk(walked, dt);
        // Not in the air, nor on your way to a pillow or down past the sill.
        if landed && (self.camera.at.y - EYE).abs() < 0.05 && !self.hop.in_air() {
            self.sounds.play(Noise::Step);
        }
        self.hear_lift();
        self.check_luggage();
        let ride = self.trip.as_ref().and_then(Journey::ride);
        // Anything else is in the way more often than a window is.
        let window = self.hands_full();
        let away = match ride {
            // You need them for the rungs.
            None if self.climbing() => true,
            Some(ride) => !window || ride.hands_down(),
            None => self.focus.on().is_some_and(|on| {
                let up = self.raised()
                    || matches!(
                        on,
                        Subject::Rolodex
                            | Subject::Map
                            | Subject::Clipboard
                            | Subject::Folder
                            | Subject::Print
                    );
                !(window || up)
                    || matches!(
                        on,
                        Subject::Board
                            | Subject::Bag
                            | Subject::Beeper
                            | Subject::Walkman
                            | Subject::Floor
                            | Subject::Placard
                            | Subject::Server
                            | Subject::Console
                    )
            }),
        };
        // One Rolodex at a time.
        let away = away || (self.sinking() && !window) || self.trash.in_arms();
        // Nor anything in front of a slip, but for what you raised before.
        let away = away || (self.slip_up() && self.focus.on().is_none());
        self.arms.lower(away || self.hands.changing(), dt);
        if self.arms.away() && self.hands.changing() {
            self.hands.swap();
            self.swapped();
        }
        self.rummage(dt);
        self.work_tablet(dt);
        self.work_launcher(dt);
        self.work_map(dt);
        self.work_clipboard(dt);
        self.work_placard(dt);
        self.work_front();
        self.work_console(dt);
        self.work_luggage(dt);
        self.work_parcels(dt);
        self.work_lens(dt);
        self.work_keepsakes(dt);
        self.work_trash(dt);
        self.work_beeper(dt);
        self.work_coffee(dt);
        self.work_matches(dt);
        self.work_ladder(dt);
        self.work_hatch(dt);
        self.work_antenna(dt);
        self.work_clerk(dt);

        self.fly(dt);
        self.work_gun(dt);
        self.live(dt);
        Ok(())
    }

    /// Move for `dt` seconds: along a glide or a trip, or by walking.
    fn move_along(&mut self, dt: f32) -> Result<()> {
        let now = ticks::now();
        self.notice.take_if(|(_, until)| now >= *until);

        self.repeat_key();
        if let Some(mut trip) = self.trip.take() {
            self.hop = Hop::default();
            if let Some(room) = trip.advance(dt) {
                let from = self.room.id.clone();
                self.enter(room, &from)?;
                if let Journey::Walk(trip) = &trip {
                    if let Some(landing) = trip.landing {
                        self.camera = landing;
                    }
                    if trip.shuts {
                        self.sounds.play(Noise::DoorShut);
                    }
                }
            }
            if let Some(camera) = trip.camera(&self.room) {
                self.camera = camera;
            }
            if !trip.done() {
                self.trip = Some(trip);
            }
            return Ok(());
        }
        let moved = self.focus.advance(&mut self.camera, dt);
        if moved || self.focus.snapped() || self.trash.busy() {
            // Something else moves you, and leaves you on the floor.
            self.hop = Hop::default();
        } else if self.hop.advance(dt) {
            // Also while you type from where you stand.
            self.camera.at.y = EYE + self.hop.height();
            if !self.hop.in_air() {
                self.sounds.play(Noise::Land);
            }
        }
        let busy = self.ending() || self.trash.busy() || self.slip_up();
        if moved || !self.focus.walking() || busy {
            return Ok(());
        }

        // The room may have changed around you while you were typing.
        self.camera.settle(&self.room);
        let (ahead, right) = self.held.direction();
        if self.held.walking() {
            let hurry = if self.keyboard.modifier_state().shift {
                RUN
            } else {
                1.0
            };
            self.camera.walk(&self.room, ahead, right, dt * hurry);
        }
        if let Some(gate) = self.gate_here()
            && gate.spot.walked_into(&self.camera, ahead, right)
        {
            if self.refused.as_ref() != Some(&gate.to) {
                self.through_gate();
                self.refused = Some(gate.to);
            }
            return Ok(());
        }
        match self.room.walked_into(&self.camera, ahead, right) {
            None if self.room.walked_into_hatch(&self.camera, ahead, right)
                && self.refused != Some(RoomId::Roof) =>
            {
                self.use_hatch();
                self.refused = Some(RoomId::Roof);
            }
            Some(exit) if self.refused.as_ref() != Some(&exit.to) => {
                self.leave_by(&exit, true);
                self.refused = Some(exit.to);
            }
            Some(_) => {}
            None if self.refused.as_ref().is_some_and(|to| !self.near(to)) => {
                self.refused = None;
            }
            None => {}
        }
        Ok(())
    }

    /// Whether you stand by a way out leading to `room`. On the roof the hatch goes by the
    /// roof itself, as your home may have gone.
    fn near(&self, room: &RoomId) -> bool {
        let near = |at: Vec3| {
            let offset = at - self.camera.at;
            vec2(offset.x, offset.z).length() < 1.5
        };
        if self.room.is_roof() && *room == RoomId::Roof {
            return near(vec3(ABOVE_IT.x, 0.0, ABOVE_IT.y));
        }
        let gate = self.gate_here();
        gate.is_some_and(|gate| gate.to == *room && near(gate.spot.quad().centre))
            || (self.room.exits()).any(|exit| exit.to == *room && near(exit.place.centre))
    }

    /// Everything to draw besides the room, or of that only what belongs on a
    /// `photo` of it.
    pub fn contents(&self, photo: bool) -> Contents {
        let size = self.view_size();
        let aimed = self.walking().then(|| self.aimed()).flatten();
        let mut contents = Contents {
            light: self.light(),
            // Nothing to aim at on a ride.
            pointer: self
                .trip
                .as_ref()
                .and_then(Journey::ride)
                .is_none()
                .then_some(size / 2.0),
            veil: self
                .trip
                .as_ref()
                .map(|trip| Colour(0x1b120c, trip.darkness())),
            ..Contents::default()
        };
        contents.panes = self
            .hung()
            .filter(|window| !self.has_card(window.id) && self.display_of(window).is_none())
            // Those dialogs are among the leaves.
            .filter(|window| !self.fills(window) || self.root(window).id == window.id)
            .map(|window| Pane {
                place: self.place(window),
                texture: window.picture.as_ref().and_then(surface::Flat::id),
                mark: self.mark(window.id, &aimed),
            })
            .collect();
        contents.leaves = self.leaves();
        contents.signs = self.door_signs();
        self.lift_contents(&mut contents);
        self.gun_contents(&mut contents);
        self.rack_contents(&mut contents);
        self.tablet_contents(&mut contents);
        self.held_contents(&mut contents);
        self.desk_contents(&mut contents, &aimed);
        self.launcher_contents(&mut contents, &aimed);
        self.map_contents(&mut contents);
        self.clipboard_contents(&mut contents);
        self.hall_contents(&mut contents);
        self.flight_contents(&mut contents);
        // Your bag, your belt and your hands are not in the finder. Only the
        // corner of the bag comes up to it, when a photo drops in.
        let looking = self.looking_through();
        if !photo && looking != Some(Lens::Camcorder) {
            self.luggage_contents(&mut contents);
        }
        self.lens_contents(&mut contents, &aimed);
        self.matches_contents(&mut contents, &aimed, photo);
        self.buds_contents(&mut contents);
        self.keepsake_contents(&mut contents);
        self.parcel_contents(&mut contents);
        self.trash_contents(&mut contents);
        self.smoke_contents(&mut contents, photo);
        self.bag_contents(&mut contents);
        if looking.is_none() {
            self.beeper_contents(&mut contents);
            self.walkman_contents(&mut contents, &self.camera);
        }
        if !photo {
            self.coffee_contents(&mut contents);
        }
        // While you are at the cabinet, its drawer comes with the caption below.
        if self.focus.on() != Some(&Subject::Cabinet) {
            match self.drawer_out() {
                Some(open) => {
                    self.fill_drawer(&mut contents, open);
                }
                None => cozy::shut_drawer(&mut contents.props, &self.room),
            }
        }
        self.clock_contents(&mut contents, photo);
        self.roof_contents(&mut contents, &aimed);
        self.antenna_contents(&mut contents, &aimed, photo);
        self.home_contents(&mut contents);
        self.shutdown_contents(&mut contents);
        match &aimed {
            Some(Aimed::Exit(exit)) => {
                // Around the door's own frame.
                let place = Place {
                    size: exit.place.size + 0.12,
                    ..exit.place
                };
                contents.marks.push((place.raised(0.02), Mark::Aimed));
            }
            Some(Aimed::Cabinet) => {
                let front = self.room.cabinet_front();
                contents
                    .marks
                    .extend(front.map(|front| (front, Mark::Aimed)));
            }
            Some(Aimed::Gate) => {
                if let Some(Spot::Wall(place)) = self.gate_here().map(|gate| gate.spot) {
                    contents.marks.push((place.raised(0.02), Mark::Aimed));
                }
            }
            Some(Aimed::Bed) => {
                if let Some(home) = &self.room.home {
                    bed_outline(&mut contents.props, home.bed());
                }
            }
            // There is no frame around all that air.
            Some(Aimed::Outside) if self.room.is_roof() => {}
            Some(Aimed::Outside) => {
                let place = Place {
                    size: self.room.outside.size + 0.06,
                    ..self.room.outside
                };
                // At home, clear of the curtains.
                let out = if self.room.home.is_some() { 0.2 } else { 0.05 };
                contents.marks.push((place.raised(out), Mark::Aimed));
            }
            Some(Aimed::Rack(workspace)) => {
                if let Some(home) = &self.room.home {
                    // Within the board, which the rows fill.
                    let mut row = home.rack.row(*workspace);
                    row.size -= 0.05;
                    contents.marks.push((row, Mark::Aimed));
                }
            }
            Some(Aimed::Button) => {
                if let Some(home) = &self.room.home {
                    contents.marks.push((home.button, Mark::Aimed));
                }
            }
            Some(Aimed::Cord) => {
                let knob = self.room.cord().facing(self.camera.at);
                contents.rims.push((knob, Mark::Aimed));
            }
            Some(Aimed::Placard) => {
                let placard = self.room.hall.map(|hall| hall.placard());
                contents.rims.extend(placard.map(|at| (at, Mark::Aimed)));
            }
            Some(Aimed::Clock) => ring(&mut contents.props, &self.room.clock()),
            Some(Aimed::Key) => {
                if let Some(home) = &self.room.home {
                    contents.marks.push((home.key.raised(0.02), Mark::Aimed));
                }
            }
            _ => {}
        }
        let machine = self.machine_mark(&aimed);
        contents.marks.extend(machine.map(|m| (m, Mark::Aimed)));

        if photo {
            contents.pointer = None;
            return contents;
        }
        self.finder_contents(&mut contents);
        self.tag_contents(&mut contents);
        if self.holding_up() {
            contents.pointer = None;
        }

        let unsaved = self.unsaved();
        let log_out = match &unsaved {
            Some(what) => format!("Click to log out. {}", capital(what)),
            None => "Click to log out".into(),
        };
        let leaving = match &aimed {
            Some(Aimed::Key) => Some("Click to lock"),
            Some(Aimed::Exit(exit)) if exit.kind == Kind::FrontDoor => Some(&*log_out),
            _ => None,
        };
        let mut caption = self.notice.as_ref().map(|(text, _)| text.clone());
        if matches!(aimed, Some(Aimed::Mic)) {
            caption = caption.or_else(|| Some(self.mic_hint().into()));
        } else if self.trash.in_hand() {
            caption = self.stake(aimed.is_some());
        } else if self.walking() && self.ready_to_hang() {
            let hint = match aimed {
                Some(
                    Aimed::Exit(_) | Aimed::Gate | Aimed::Key | Aimed::Display(_) | Aimed::Hatch,
                ) => None,
                Some(Aimed::Outside) if self.room.is_roof() => {
                    Some("Click to throw it over the railing")
                }
                _ if self.room.is_roof() => {
                    let usable = self.in_hand().is_some_and(|id| !self.has_card(id));
                    Some(if usable {
                        "G to use it, Q to throw it over the railing"
                    } else {
                        "Q to throw it over the railing"
                    })
                }
                Some(Aimed::Outside) => Some("Click to throw it out"),
                _ if self.room.slots.is_empty() => {
                    Some("No windows hang in here. Q to throw it out")
                }
                _ => {
                    let (_, mut place) = self.hanging_spot();
                    if let Some(id) = self.in_hand() {
                        place.size = self.hung_size(place.size, self.shape_of(id));
                    }
                    contents.marks.push((place, Mark::Aimed));
                    let usable = self.in_hand().is_some_and(|id| !self.has_card(id));
                    Some(if usable {
                        "G to use it, E to hang it, Q to throw out"
                    } else {
                        "E to hang it here, Q to throw it out"
                    })
                }
            };
            caption = caption.or(hint.map(str::to_owned));
        } else if let Some(hint) = self.keepsake_hint(&aimed) {
            caption = caption.or(Some(hint));
        } else if self.matches.burns() && matches!(aimed, Some(Aimed::Trash)) {
            // Whatever there is to say, you have to know this first.
            caption = self.matches_hint(&aimed);
        } else {
            caption = self.shutdown_hint(&aimed, caption);
            caption = caption.or_else(|| self.rack_hint(&aimed));
            caption = caption.or_else(|| self.dresser_hint(&aimed));
            caption = caption.or_else(|| self.matches_hint(&aimed));
            caption = caption.or_else(|| self.file_hint(&aimed));
        }
        caption = caption.or_else(|| self.desk_hint(&aimed));
        caption = caption.or(leaving.map(str::to_owned));
        if matches!(aimed, Some(Aimed::Cord)) {
            caption = caption.or_else(|| Some(self.cord_hint()));
        }
        if matches!(aimed, Some(Aimed::Clock)) {
            caption = caption.or_else(|| Some("Click to climb up to the clock".into()));
        }
        caption = caption.or_else(|| self.hall_hint(&aimed));
        caption = caption.or_else(|| self.ladder_hint());
        caption = caption.or_else(|| self.roof_hint(&aimed));
        caption = caption.or_else(|| self.antenna_hint(&aimed));
        caption = caption.or_else(|| self.listening_hint());
        if let Some(window) = self.focused() {
            contents.pointer = self.mouse_over(window);
        } else if self.focus.on() == Some(&Subject::Cabinet) {
            contents.pointer = Some(self.cursor * size);
            let picked = self.fill_drawer(&mut contents, 1.0);
            let count = self.room.files.len();
            let hint = self.folder_hint();
            caption = Some(match picked {
                _ if hint.is_some() => hint.unwrap_or_default(),
                // It says what became of the last one.
                None if caption.is_some() => caption.unwrap_or_default(),
                Some(file) if self.parcels.is_out(&self.room.files[file].path) => {
                    let name = self.room.files[file].name.display();
                    format!("You have {name}. Click to return it")
                }
                Some(file) => self.room.files[file].name.display().to_string(),
                None if count == 1 => "1 file".into(),
                None => format!("{count} files"),
            });
        } else if let Some(
            Subject::Board | Subject::Bed | Subject::Rolodex | Subject::Beeper | Subject::Walkman,
        ) = self.focus.on()
        {
            contents.pointer = Some(self.cursor * size);
        } else if self.focus.on() == Some(&Subject::Bag) {
            contents.pointer = Some(self.cursor * size);
            caption = self.bag_caption();
        } else if self.at_map() {
            contents.pointer = Some(self.cursor * size);
            caption = self.map_caption();
        } else if self.at_clipboard() {
            contents.pointer = Some(self.cursor * size);
            caption = self.clipboard_caption();
        } else if self.focus.on() == Some(&Subject::Folder) {
            contents.pointer = Some(self.cursor * size);
            // It says what you have done with it.
            caption = caption.or_else(|| self.folder_hint());
        } else if self.at_print() {
            contents.pointer = Some(self.cursor * size);
            caption = caption.or_else(|| self.print_hint());
        } else if self.at_placard() {
            contents.pointer = Some(self.cursor * size);
            caption = self.placard_caption();
        } else if self.at_server() {
            contents.pointer = Some(self.cursor * size);
            caption = self.server_caption();
        } else if self.at_console() {
            contents.pointer = Some(self.cursor * size);
            caption = self.console_caption();
        } else if self.focus.on() == Some(&Subject::Floor) {
            contents.pointer = (!self.trash.busy()).then_some(self.cursor * size);
            caption = self.floor_caption();
        } else if let Some(Subject::Raised | Subject::Ladder | Subject::Chair) = self.focus.on() {
            // Up there your glove is the mouse.
            contents.pointer = None;
        }
        let riding = self.trip.as_ref().and_then(Journey::ride);
        if self.focus.on() == Some(&Subject::Board) || riding.is_some_and(|r| !r.arrived()) {
            // It would cover the board, which speaks for itself.
            caption = None;
        }
        self.write_on(&mut contents, caption);
        contents
    }

    /// All of it while a window fills the screen.
    fn screen_contents(&self) -> Contents {
        let mut contents = self.filling_contents();
        contents.pointer = self.focused().and_then(|window| self.mouse_over(window));
        // A tape that runs films this too.
        self.finder_contents(&mut contents);
        let caption = self.notice.as_ref().map(|(text, _)| text.clone());
        self.write_on(&mut contents, caption);
        contents
    }

    /// Where the mouse is in the picture, unless the app would rather not have it on
    /// a whole screen.
    fn mouse_over(&self, window: &AppWindow) -> Option<Vec2> {
        if self.fullscreen.no_mouse && self.filling().is_some() {
            return None;
        }
        let size = self.view_size();
        let at = self.face(window).point(self.cursor);
        let ndc = self.eye().view_projection(size).project_point3(at);
        Some(vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0 * size)
    }

    /// The last of it: your eyes, and something to say.
    fn write_on(&self, contents: &mut Contents, mut caption: Option<String>) {
        let veil = contents.veil.as_ref().map_or(0.0, |veil| veil.1);
        let night = contents.night.as_ref().map_or(0.0, |night| night.shade.1);
        let dim = (1.0 - veil) * (1.0 - 0.6 * night);
        self.boom_contents(contents, &self.camera, dim);
        self.clerk_contents(contents, dim);
        if self.slip_up() {
            // The slip speaks for itself.
            contents.captions.clear();
            caption = None;
        }
        if let Some(light) = self.dazzled() {
            contents.veil = Some(light);
        }
        if let Some(open) = self.doze.lids() {
            contents.lids = Some(open);
            contents.pointer = None;
        }
        if let Some(warning) = self.doze.warning() {
            // Nothing else is written on your eyelids.
            contents.captions.clear();
            caption = warning.map(str::to_owned);
        }
        if let Some(caption) = caption {
            contents.captions.push(self.caption_over_belt(caption));
        }
    }

    /// How a window, or the card in its place, stands out.
    pub fn mark(&self, id: Id, aimed: &Option<Aimed>) -> Mark {
        if self.focus.on() == Some(&Subject::Window(id)) {
            if self.filling().is_some() {
                return Mark::None;
            }
            Mark::Focused
        } else if matches!(aimed, Some(Aimed::Window(aimed, _)) if *aimed == id) {
            Mark::Aimed
        } else {
            Mark::None
        }
    }

    /// Something to say at the bottom of the screen.
    pub fn caption(&self, text: String) -> Sign {
        let size = self.view_size();
        let height = (size.y / 36.0).clamp(16.0, 64.0);
        Sign {
            text: Text::line(text, height as u16, (size.x * 0.8) as u16),
            centre: vec3(size.x / 2.0, size.y - height * 2.0, 0.0).round(),
            before: 0.5,
            right: Vec3::X,
            down: Vec3::Y,
            paper: cozy::INK,
            ink: cozy::CREAM,
            marker: cozy::INK,
        }
    }

    /// The same, clear of what is on your belt.
    pub fn caption_over_belt(&self, text: String) -> Sign {
        let mut caption = self.caption(text);
        let foot = caption.centre.y + f32::from(caption.text.lines[0].1) * 0.625;
        let over = (foot - (self.view_size().y - self.above_belt())).max(0.0);
        caption.centre.y = (caption.centre.y - over).round();
        caption
    }

    /// Names over the doors and portals near enough to read.
    fn door_signs(&self) -> Vec<Sign> {
        let over = |place: &Place| {
            let mut over = place.raised(0.03);
            over.centre.y = 2.63;
            over
        };
        let near = |place: &Place| (place.centre - self.camera.at).length() < SIGHT;
        let text = |lines| Text {
            lines,
            max_width: (SIGN_WIDTH * SIGN_DENSITY) as u16,
            ..Text::default()
        };
        let doors = self.room.doors.iter().filter(|d| near(&d.place)).map(|d| {
            let name = format!("{}/", d.name.display());
            Sign::hung(text(vec![(name, 64)]), &over(&d.place), SIGN_DENSITY)
        });
        let portals = self.room.portals.iter().filter(|p| near(&p.place));
        let portals = portals.map(|p| {
            let name = p.name.display().to_string();
            let to = format!("→ {}", crate::files::pretty(&p.to));
            Sign::hung(
                text(vec![(name, 60), (to, 34)]),
                &over(&p.place),
                SIGN_DENSITY,
            )
        });
        let lift = self.room.lift.iter().map(|lift| {
            let what = match (lift.dirs, lift.links) {
                (_, 0) => "directories",
                (0, _) => "symlinks",
                _ => "directories, symlinks",
            };
            let count = grouped(lift.dirs + lift.links);
            let text = text(vec![(count, 60), (what.into(), 40)]);
            Sign::hung(text, &over(&lift.place), SIGN_DENSITY)
        });
        let front = self.room.home.iter().map(|home| {
            let text = text(vec![("Log out".into(), 64)]);
            Sign::hung(text, &over(&home.front_door), SIGN_DENSITY)
        });
        // Only the end that leads back says where it goes. The other has a house
        // or a number on it.
        let gate = self.gate_here().filter(|gate| gate.back);
        let gate = gate.and_then(|gate| match gate.spot {
            Spot::Wall(place) => Some((place, gate.to)),
            Spot::Floor(_) => None,
        });
        let out = self.room.way_out.iter();
        let out = out.map(|way| (way.place, RoomId::Dir(way.to.clone())));
        let back = gate.into_iter().chain(out).map(|(place, to)| {
            let lines = match to.dir() {
                Some(to) => {
                    let name = to.file_name().unwrap_or(to.as_os_str());
                    let name = format!("{}/", name.display().to_string().trim_end_matches('/'));
                    vec![(name, 60), (crate::files::pretty(to), 34)]
                }
                None => vec![(crate::files::titled(&to), 60)],
            };
            Sign::hung(text(lines), &over(&place), SIGN_DENSITY)
        });
        let down = self.room.home.iter().flat_map(|home| {
            let label = |what, place: &Place, height| {
                let text = Text::line(what, height, (SIGN_WIDTH * SIGN_DENSITY) as u16);
                Sign::hung(text, place, SIGN_DENSITY)
            };
            let servers = Sign::hung(
                text(vec![("Server room".into(), 60)]),
                &over(&home.servers),
                SIGN_DENSITY,
            );
            [
                servers,
                label("Shut down", &window_label(&self.room.outside), 64),
                label("Shut down", &button_label(&home.button), 56),
                label("Lock", &key_label(&home.key), 56),
            ]
        });
        let ways = doors.chain(portals).chain(lift);
        ways.chain(front).chain(back).chain(down).collect()
    }

    /// Put the top drawer in the picture, `open` from 0 to 1. Returns the folder
    /// pointed at.
    fn fill_drawer(&self, contents: &mut Contents, open: f32) -> Option<usize> {
        let mut folders = self.room.folders(self.drawer);
        let browsing = self.focus.on() == Some(&Subject::Cabinet) && !self.reading();
        let picked = self.picked(&folders).filter(|_| browsing);
        let front = self.room.cabinet_front()?;
        folders.retain_mut(|folder| {
            for place in [&mut folder.card, &mut folder.tab] {
                *place = place.raised(REACH * (open - 1.0));
            }
            // The rest is still in the cabinet.
            (folder.card.centre - front.centre).dot(front.normal()) > 0.035
        });
        let is_out = |file: usize| self.parcels.is_out(&self.room.files[file].path);
        let (props, reach) = (&mut contents.props, REACH * open);
        cozy::open_drawer(props, &self.room, &folders, picked, reach, is_out);
        for folder in &folders {
            let file = &self.room.files[folder.file];
            let (_, paper) = cozy::folder_colours(file.look);
            let mut tab = folder.tab.raised(0.003);
            tab.centre.y += cozy::lifted(picked == Some(folder.file));
            let width = (tab.size.x * TAB_DENSITY) as u16;
            let mut name = file.name.display().to_string();
            let mut high = 30;
            if is_out(folder.file) {
                name = format!("OUT {name}");
                high = 21;
            }
            let mut sign = Sign::hung(Text::line(name, high, width), &tab, TAB_DENSITY);
            sign.paper = if is_out(folder.file) {
                sign.ink = cozy::CREAM;
                let picked = picked == Some(folder.file);
                cozy::OUT.lit(if picked { 1.25 } else { 1.0 })
            } else if picked == Some(folder.file) {
                cozy::WHITE
            } else {
                paper
            };
            if file.look == Look::Broken && !is_out(folder.file) {
                sign.ink = cozy::FADED;
                // Struck through.
                let line = tab.raised(0.002);
                contents
                    .props
                    .rect(&line, vec2(0.1, 0.47), vec2(0.9, 0.53), cozy::FADED);
            }
            contents.signs.push(sign);
        }
        picked
    }

    /// The frame is on its way to the screen: apps may draw their next.
    pub fn frame_done(&mut self) {
        // Apps in other rooms rest until you come back, as they all do while
        // you are out.
        let seen = |w: &&AppWindow| !self.outside() && !self.put_away(w) && !self.paced(w);
        self.send_frames(self.here().filter(seen));
        self.popups.cleanup();
        let mut ended = Vec::new();
        self.children
            .retain_mut(|(child, _)| match child.try_wait() {
                Ok(None) => true,
                status => {
                    let well = status.is_ok_and(|s| s.is_some_and(|s| s.success()));
                    ended.push((child.id(), well));
                    false
                }
            });
        for (pid, well) in ended {
            self.child_ended(pid, well);
        }
    }

    pub fn send_frames<'a>(&self, windows: impl Iterator<Item = &'a AppWindow>) {
        let time = self.time();
        for window in windows {
            window
                .window
                .send_frame(&self.output, time, Some(Duration::ZERO), |_, _| {
                    Some(self.output.clone())
                });
        }
    }

    pub fn flush(&mut self) {
        if let Err(error) = self.display.flush_clients() {
            tracing::warn!("sending to apps: {error}");
        }
    }

    fn terminal_command(&mut self) -> Option<Command> {
        let Some((program, args)) = self.terminal.split_first() else {
            self.notice("No terminal found");
            return None;
        };
        let mut command = Command::new(program);
        command.args(args);
        Some(command)
    }

    /// Open a terminal in this room's directory.
    pub fn open_terminal(&mut self) -> Option<u32> {
        let command = self.terminal_command()?;
        self.launch(command)
    }

    /// The same, to hold once it is there.
    pub fn ask_for_terminal(&mut self) {
        if let Some(command) = self.terminal_command() {
            self.ask_for(command, true);
        }
    }

    /// Start a program from this room. Returns its process, if it would start.
    pub fn launch(&mut self, command: Command) -> Option<u32> {
        let dir = self.dir_for_apps();
        self.launch_in(command, &dir, None)
    }

    /// The directory that programs start in here.
    pub fn dir_for_apps(&self) -> PathBuf {
        let here = self.room.id.dir().map(Path::to_owned);
        here.or_else(defenestrate_world::scan::home)
            .unwrap_or_else(|| "/".into())
    }

    /// Show a program to our display and our bus.
    pub fn set_up(&self, command: &mut Command) {
        command
            .env("WAYLAND_DISPLAY", &self.socket)
            .env_remove("WAYLAND_SOCKET");
        // Or apps could open on the desktop outside instead.
        self.x11.connect(command);
        self.belt.connect(command);
    }

    /// The same in another directory, and with a token for its window to show.
    pub fn launch_in(
        &mut self,
        mut command: Command,
        dir: &Path,
        token: Option<&str>,
    ) -> Option<u32> {
        command.current_dir(dir);
        self.set_up(&mut command);
        // Toolkits differ in which they read.
        for name in ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"] {
            match token {
                Some(token) => command.env(name, token),
                None => command.env_remove(name),
            };
        }
        #[cfg(test)]
        if let Some(understudy) = &self.understudy {
            understudy.borrow_mut().push(command);
            return Some(std::process::id());
        }
        match &self.cues {
            Some(cues) => cues.connect(&mut command),
            // It will not wait for anybody who stops the clock.
            None => ticks::resume(&self.events),
        }
        match command.spawn() {
            Ok(child) => {
                let pid = child.id();
                if let Some(cues) = &self.cues {
                    cues.expect(pid);
                }
                self.children.push((child, self.room.id.clone()));
                Some(pid)
            }
            Err(error) => {
                let program = command.get_program().display();
                self.notice(format!("Could not start {program}: {error}"));
                None
            }
        }
    }
}
