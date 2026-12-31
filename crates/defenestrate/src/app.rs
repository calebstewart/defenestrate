//! The running program: the room you are in and the windows hanging in it.

use crate::{
    files::Watch,
    input::Held,
    lift::Holding,
    render::{Contents, Mark, Pane, Scene, Sign, cozy, lift::grouped, surface, text::Text},
    wayland::Protocols,
    windows::AppWindow,
};
use anyhow::Result;
use defenestrate_world::{
    aim::{Hit, aim, along},
    board::Board,
    cabinet::Folder,
    camera::{Camera, RUN},
    carry::{Arms, Flight},
    focus::Focus,
    room::{Look, PIXELS_PER_METRE, Place, Room, SIGN_WIDTH},
    travel::{Exit, Journey},
};
use glam::{Vec2, Vec3, vec2, vec3};
use smithay::{
    backend::renderer::glow::GlowRenderer,
    desktop::{PopupGrab, PopupManager, Window, utils::with_surfaces_surface_tree},
    input::{keyboard::KeyboardHandle, pointer::PointerHandle},
    output::Output,
    reexports::wayland_server::{DisplayHandle, protocol::wl_surface::WlSurface},
    utils::Transform,
    wayland::compositor::send_surface_state,
};
use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::Arc,
    time::{Duration, Instant},
};

/// A window's number, for as long as it is open.
pub type Id = u32;

/// What can hold your attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    Window(Id),
    Cabinet,
    /// The board in the lift.
    Board,
}

/// What the crosshair is on.
pub enum Aimed {
    Window(Id, Hit),
    Exit(Exit),
    Cabinet,
    /// The real window, with something in your hands to throw out of it.
    Outside,
}

/// Signs farther off than this are left out: too small to read anyway.
const SIGHT: f32 = 24.0;
/// Pixels to the metre on signs over doors.
const SIGN_DENSITY: f32 = 400.0;
/// And on the tabs of folders.
const TAB_DENSITY: f32 = 900.0;

pub struct App {
    pub display: DisplayHandle,
    pub protocols: Protocols,
    pub keyboard: KeyboardHandle<App>,
    pub pointer: PointerHandle<App>,
    pub output: Output,

    pub renderer: GlowRenderer,
    pub scene: Scene,
    /// The picture's size in pixels.
    pub view: (i32, i32),
    /// Pixels per app pixel: a whole number, so that text stays sharp.
    pub scale: i32,

    pub room: Room,
    pub camera: Camera,
    pub focus: Focus<Subject>,
    pub trip: Option<Journey>,
    pub watch: Watch,
    /// How many folders have been flicked past in the open drawer.
    pub drawer: usize,
    /// The board in this room's lift.
    pub board: Board,
    pub holding: Option<Holding>,
    /// Where the way out you last used leads. It does nothing more until you
    /// step away from it or stop walking.
    pub refused: Option<PathBuf>,
    /// Something to say, and until when.
    pub notice: Option<(String, Instant)>,
    /// Where the mouse is on the focused window, or on the screen if that is
    /// the cabinet or a board: from (0, 0) to (1, 1).
    pub cursor: Vec2,
    pub held: Held,
    pub windows: Vec<AppWindow>,
    pub next_id: Id,
    pub popups: PopupManager,
    /// The open menu, if it asked for all clicks and keys.
    pub menu: Option<PopupGrab<App>>,
    /// What you carry moves with these.
    pub arms: Arms,
    /// Closed windows on their way out.
    pub flights: Vec<(Flight, surface::Flat)>,

    /// The command that opens a terminal, and the socket it should use.
    pub terminal: Vec<String>,
    pub socket: std::ffi::OsString,
    /// The command that opens a file.
    pub opener: Vec<String>,
    /// What we started, and in which room.
    pub children: Vec<(Child, PathBuf)>,

    pub started: Instant,
    pub last_frame: Instant,
    /// Something changed that the last picture does not show.
    pub stale: bool,
    /// The user wants the mouse back.
    pub free_mouse: bool,
}

/// The largest whole scale at which the main spot's window still fits.
pub fn scale_for(view: (i32, i32), room: &Room) -> i32 {
    let window = room.slots[0].size * PIXELS_PER_METRE;
    let fits = (view.0 as f32 * 0.95 / window.x).min(view.1 as f32 * 0.94 / window.y);
    (fits as i32).clamp(1, 4)
}

impl App {
    pub fn time(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn view_size(&self) -> Vec2 {
        vec2(self.view.0 as f32, self.view.1 as f32)
    }

    pub fn resize(&mut self, view: (i32, i32)) {
        if view != self.view {
            self.view = view;
            self.scale = scale_for(view, &self.room);
            self.announce_output();
            for window in &mut self.windows {
                window.changed = true;
            }
            self.keep_snapped();
            self.stale = true;
        }
    }

    /// Tell the apps how big and how dense the screen is.
    pub fn announce_output(&mut self) {
        let mode = smithay::output::Mode {
            size: self.view.into(),
            refresh: 60_000,
        };
        let scale = smithay::output::Scale::Integer(self.scale);
        self.output
            .change_current_state(Some(mode), None, Some(scale), None);
        self.output.set_preferred(mode);
        for window in &self.windows {
            self.announce_scale(&window.window);
        }
    }

    pub fn announce_scale(&self, window: &Window) {
        let announce = |surface: &WlSurface, states: &_| {
            self.output.enter(surface);
            send_surface_state(surface, states, self.scale, Transform::Normal);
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
        self.focus.walking() && self.trip.is_none()
    }

    pub fn aimed(&self) -> Option<Aimed> {
        // With your hands full, windows and files are out of reach.
        let carrying = self.carrying().is_some();
        let window = self.aimed_window().filter(|_| !carrying);
        let exits: Vec<_> = self.room.exits().collect();
        let last = if carrying {
            self.room.outside
        } else {
            self.room.cabinet_front()
        };
        let places = exits.iter().map(|e| e.place).chain([last]);
        let hit = aim(&self.camera, places);
        match (window, hit) {
            (Some((id, w)), hit) if hit.is_none_or(|h| w.distance < h.distance) => {
                Some(Aimed::Window(id, w))
            }
            (_, Some(hit)) => Some(match exits.get(hit.index) {
                Some(exit) => Aimed::Exit(exit.clone()),
                None if carrying => Aimed::Outside,
                None => Aimed::Cabinet,
            }),
            _ => None,
        }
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
        let place = self.face(window);
        let pixels = place.size * PIXELS_PER_METRE * self.scale as f32;
        Camera::facing(&self.room, &place, pixels.round(), self.view_size())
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
        }
    }

    /// How many windows in this room have something to show.
    pub fn windows_shown(&self) -> usize {
        self.here().filter(|w| w.picture.is_some()).count()
    }

    pub fn wants_redraw(&self) -> bool {
        let expired = |(_, until): &(String, Instant)| Instant::now() >= *until;
        self.stale
            || self.focus.gliding()
            || self.trip.is_some()
            || self.holding.is_some()
            || self.flying()
            || self.notice.as_ref().is_some_and(expired)
            || (self.walking() && self.held.walking())
    }

    /// Draw a frame, moving you along by the time since the last one.
    pub fn draw(&mut self) -> Result<()> {
        // After a rest the last frame is long gone, but you only just set off.
        let dt = self.last_frame.elapsed().as_secs_f32().min(0.05);
        self.last_frame = Instant::now();
        self.stale = false;
        let (at, room) = (self.camera.at, self.room.path.clone());
        self.move_along(dt)?;
        // The floor you covered, however you did, but not from room to room.
        let walked = if self.room.path == room {
            (self.camera.at - at).length()
        } else {
            0.0
        };
        self.arms.walk(walked, dt);
        let ride = self.trip.as_ref().and_then(Journey::ride);
        let away = ride.map_or(self.focus.on() == Some(&Subject::Board), |r| r.hands_down());
        self.arms.lower(away, dt);

        self.fly(dt);
        self.picture_windows()?;

        let contents = self.contents();
        let gl = self.renderer.with_context(Arc::clone)?;
        self.scene.draw(&gl, self.view, &self.camera, &contents)
    }

    /// Move for `dt` seconds: along a glide or a trip, or by walking.
    fn move_along(&mut self, dt: f32) -> Result<()> {
        let now = Instant::now();
        self.notice.take_if(|(_, until)| now >= *until);

        self.repeat_key();
        if let Some(mut trip) = self.trip.take() {
            if let Some(room) = trip.advance(dt) {
                let from = self.room.path.clone();
                self.enter(room, &from)?;
            }
            if let Some(camera) = trip.camera(&self.room) {
                self.camera = camera;
            }
            if !trip.done() {
                self.trip = Some(trip);
            }
            return Ok(());
        }
        if self.focus.advance(&mut self.camera, dt) || !self.focus.walking() {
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
        match self.room.walked_into(&self.camera, ahead, right) {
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

    /// Whether you stand by a way out leading to `path`.
    fn near(&self, path: &Path) -> bool {
        self.room.exits().any(|exit| {
            let offset = exit.place.centre - self.camera.at;
            exit.to == path && vec2(offset.x, offset.z).length() < 1.5
        })
    }

    /// Everything to draw besides the room.
    fn contents(&self) -> Contents {
        let size = self.view_size();
        let aimed = self.walking().then(|| self.aimed()).flatten();
        let mut contents = Contents {
            // Nothing to aim at on a ride.
            pointer: self
                .trip
                .as_ref()
                .and_then(Journey::ride)
                .is_none()
                .then_some(size / 2.0),
            darkness: self.trip.as_ref().map_or(0.0, Journey::darkness),
            ..Contents::default()
        };
        contents.panes = self
            .hung()
            .map(|window| Pane {
                place: self.place(window),
                texture: window.picture.as_ref().and_then(surface::Flat::id),
                mark: if self.focus.on() == Some(&Subject::Window(window.id)) {
                    Mark::Focused
                } else if matches!(aimed, Some(Aimed::Window(id, _)) if id == window.id) {
                    Mark::Aimed
                } else {
                    Mark::None
                },
            })
            .collect();
        contents.leaves = self.leaves();
        contents.signs = self.door_signs();
        self.lift_contents(&mut contents);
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
                contents.marks.push((front, Mark::Aimed));
            }
            Some(Aimed::Outside) => {
                let place = Place {
                    size: self.room.outside.size + 0.06,
                    ..self.room.outside
                };
                contents.marks.push((place.raised(0.05), Mark::Aimed));
            }
            _ => {}
        }

        let mut caption = self.notice.as_ref().map(|(text, _)| text.clone());
        if self.walking() && self.carrying().is_some_and(|w| w.thrown.is_none()) {
            let hint = match aimed {
                Some(Aimed::Exit(_)) => None,
                Some(Aimed::Outside) => Some("Click to throw it out"),
                _ => {
                    let (_, place) = self.hanging_spot();
                    contents.marks.push((place, Mark::Aimed));
                    Some("E to hang it here, Q to throw it out")
                }
            };
            caption = caption.or(hint.map(str::to_owned));
        }
        if let Some(window) = self.focused() {
            let at = self.face(window).point(self.cursor);
            let ndc = self.camera.view_projection(size).project_point3(at);
            contents.pointer = Some(vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0 * size);
        } else if self.focus.on() == Some(&Subject::Cabinet) {
            contents.pointer = Some(self.cursor * size);
            let picked = self.fill_drawer(&mut contents);
            let count = self.room.files.len();
            caption = Some(match picked {
                Some(file) => self.room.files[file].name.display().to_string(),
                None if count == 1 => "1 file".into(),
                None => format!("{count} files"),
            });
        } else if self.focus.on() == Some(&Subject::Board) {
            contents.pointer = Some(self.cursor * size);
        }
        let riding = self.trip.as_ref().and_then(Journey::ride);
        if self.focus.on() == Some(&Subject::Board) || riding.is_some_and(|r| !r.arrived()) {
            // It would cover the board, which speaks for itself.
            caption = None;
        }
        if let Some(caption) = caption {
            let height = (size.y / 36.0).clamp(16.0, 64.0);
            contents.captions.push(Sign {
                text: Text::line(caption, height as u16, (size.x * 0.8) as u16),
                centre: vec3(size.x / 2.0, size.y - height * 2.0, 0.0).round(),
                before: 0.5,
                right: Vec3::X,
                down: Vec3::Y,
                paper: cozy::INK,
                ink: cozy::CREAM,
                marker: cozy::INK,
            });
        }
        contents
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
        doors.chain(portals).chain(lift).collect()
    }

    /// Put the open drawer in the picture. Returns the folder pointed at.
    fn fill_drawer(&self, contents: &mut Contents) -> Option<usize> {
        let folders = self.room.folders(self.drawer);
        let picked = self.picked(&folders);
        cozy::open_drawer(&mut contents.props, &self.room, &folders, picked);
        for folder in &folders {
            let file = &self.room.files[folder.file];
            let (_, paper) = cozy::folder_colours(file.look);
            let mut tab = folder.tab.raised(0.003);
            tab.centre.y += cozy::lifted(picked == Some(folder.file));
            let width = (tab.size.x * TAB_DENSITY) as u16;
            let text = Text::line(file.name.display().to_string(), 30, width);
            let mut sign = Sign::hung(text, &tab, TAB_DENSITY);
            sign.paper = if picked == Some(folder.file) {
                cozy::WHITE
            } else {
                paper
            };
            if file.look == Look::Broken {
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
        let time = self.time();
        // Apps in other rooms rest until you come back.
        for window in self.here() {
            window
                .window
                .send_frame(&self.output, time, Some(Duration::ZERO), |_, _| {
                    Some(self.output.clone())
                });
        }
        self.popups.cleanup();
        self.children
            .retain_mut(|(child, _)| matches!(child.try_wait(), Ok(None)));
    }

    pub fn flush(&mut self) {
        if let Err(error) = self.display.flush_clients() {
            tracing::warn!("sending to apps: {error}");
        }
    }

    /// Open a terminal in this room's directory.
    pub fn open_terminal(&mut self) {
        let Some((program, args)) = self.terminal.split_first() else {
            self.notice("No terminal found");
            return;
        };
        let mut command = Command::new(program);
        command.args(args);
        self.launch(command);
    }

    /// Start a program in this room. False if it would not start.
    pub fn launch(&mut self, mut command: Command) -> bool {
        command
            .current_dir(&self.room.path)
            .env("WAYLAND_DISPLAY", &self.socket)
            // Or apps could open on the desktop outside instead.
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .env_remove("XDG_ACTIVATION_TOKEN");
        match command.spawn() {
            Ok(child) => {
                self.children.push((child, self.room.path.clone()));
                true
            }
            Err(error) => {
                let program = command.get_program().display();
                self.notice(format!("Could not start {program}: {error}"));
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use defenestrate_world::scan::Listing;

    #[test]
    fn scales_to_whole_numbers_that_fit() {
        let room = Room::new(&Listing {
            path: "/".into(),
            entries: vec![],
            crowded_above: false,
        });
        assert_eq!(scale_for((1280, 800), &room), 1);
        assert_eq!(scale_for((1920, 1080), &room), 2);
        assert_eq!(scale_for((2880, 1800), &room), 4);
        assert_eq!(scale_for((300, 200), &room), 1);
    }
}
