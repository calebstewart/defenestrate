//! The running program: the room you are in and the windows hanging in it.

use crate::{
    files::Watch,
    input::Held,
    render::{Contents, HANG, Mark, Pane, Scene, Sign, cozy, surface, text::Text},
    wayland::Protocols,
};
use anyhow::Result;
use defenestrate_world::{
    aim::{Hit, aim, along},
    cabinet::Folder,
    camera::{Camera, RUN},
    focus::Focus,
    room::{FileLook, PIXELS_PER_METRE, Place, Room, SIGN_WIDTH},
    travel::{Exit, Trip},
};
use glam::{Vec2, Vec3, vec2, vec3};
use smithay::{
    backend::renderer::glow::GlowRenderer,
    desktop::Window,
    input::{keyboard::KeyboardHandle, pointer::PointerHandle},
    output::Output,
    reexports::wayland_server::DisplayHandle,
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
}

/// What the crosshair is on.
pub enum Aimed {
    Window(Id, Hit),
    Exit(Exit),
    Cabinet,
}

/// Signs farther off than this are left out: too small to read anyway.
const SIGHT: f32 = 24.0;
/// Pixels to the metre on signs over doors.
const SIGN_DENSITY: f32 = 400.0;
/// And on the tabs of folders.
const TAB_DENSITY: f32 = 900.0;

pub struct AppWindow {
    pub id: Id,
    /// The room it hangs in.
    pub room: PathBuf,
    pub window: Window,
    /// Which of that room's spots it takes.
    pub slot: usize,
    pub picture: Option<surface::Flat>,
    /// The app has drawn since the picture was made.
    pub changed: bool,
}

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
    pub trip: Option<Trip>,
    pub watch: Watch,
    /// How many folders have been flicked past in the open drawer.
    pub drawer: usize,
    /// Where the way out you last used leads. It does nothing more until you
    /// step away from it or stop walking.
    pub refused: Option<PathBuf>,
    /// Something to say, and until when.
    pub notice: Option<(String, Instant)>,
    /// Where the mouse is on the focused window, or on the screen if that is
    /// the cabinet: from (0, 0) to (1, 1).
    pub cursor: Vec2,
    pub held: Held,
    pub windows: Vec<AppWindow>,
    pub next_id: Id,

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

    fn view_size(&self) -> Vec2 {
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
        window.with_surfaces(|surface, states| {
            self.output.enter(surface);
            send_surface_state(surface, states, self.scale, Transform::Normal);
        });
    }

    /// Where a window hangs, at the size the app chose to be.
    pub fn place(&self, window: &AppWindow) -> Place {
        let slots = &self.room.slots;
        let slot = slots[window.slot.min(slots.len() - 1)];
        // More windows than spots: hang the extras in front of the last.
        let extra = (window.slot + 1).saturating_sub(slots.len());
        let size = window.window.geometry().size;
        let place = slot.raised(extra as f32 * 0.15);
        if window.picture.is_none() || size.is_empty() {
            return place;
        }
        Place {
            size: vec2(size.w as f32, size.h as f32) / PIXELS_PER_METRE,
            ..place
        }
    }

    /// The window's face, which hangs a little off the wall.
    pub fn face(&self, window: &AppWindow) -> Place {
        self.place(window).raised(HANG)
    }

    /// The windows in this room.
    pub fn here(&self) -> impl Iterator<Item = &AppWindow> {
        self.windows.iter().filter(|w| w.room == self.room.path)
    }

    /// The first spot in a room that no window has taken.
    pub fn free_slot(&self, room: &Path) -> usize {
        let taken = |slot| {
            self.windows
                .iter()
                .any(|w| w.room == room && w.slot == slot)
        };
        (0..)
            .find(|slot| !taken(*slot))
            .expect("there are more numbers than windows")
    }

    /// Whether keys and mouse move you about.
    pub fn walking(&self) -> bool {
        self.focus.walking() && self.trip.is_none()
    }

    pub fn aimed(&self) -> Option<Aimed> {
        let windows: Vec<_> = self.here().collect();
        let exits: Vec<_> = self.room.exits().collect();
        let places = windows
            .iter()
            .map(|w| self.face(w))
            .chain(exits.iter().map(|e| e.place))
            .chain([self.room.cabinet_front()]);
        let hit = aim(&self.camera, places)?;
        Some(if let Some(window) = windows.get(hit.index) {
            Aimed::Window(window.id, hit)
        } else if let Some(exit) = exits.get(hit.index - windows.len()) {
            Aimed::Exit(exit.clone())
        } else {
            Aimed::Cabinet
        })
    }

    /// The folder under the mouse, as a file's number.
    pub fn picked(&self, folders: &[Folder]) -> Option<usize> {
        let way = self.camera.through(self.cursor, self.view_size());
        let places = folders.iter().flat_map(|f| [f.card, f.tab]);
        let hit = along(self.camera.at, way, places)?;
        Some(folders[hit.index / 2].file)
    }

    pub fn window(&self, id: Id) -> Option<&AppWindow> {
        self.windows.iter().find(|w| w.id == id)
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
            || self.notice.as_ref().is_some_and(expired)
            || (self.walking() && self.held.walking())
    }

    /// Draw a frame, moving you along by the time since the last one.
    pub fn draw(&mut self) -> Result<()> {
        // After a rest the last frame is long gone, but you only just set off.
        let dt = self.last_frame.elapsed().as_secs_f32().min(0.05);
        self.last_frame = Instant::now();
        self.stale = false;
        self.move_along(dt)?;

        for window in &mut self.windows {
            if window.room == self.room.path && std::mem::take(&mut window.changed) {
                let old = window.picture.take();
                window.picture =
                    surface::flatten(&mut self.renderer, &window.window, self.scale, old)?;
            }
        }

        let contents = self.contents();
        let gl = self.renderer.with_context(Arc::clone)?;
        self.scene.draw(&gl, self.view, &self.camera, &contents)
    }

    /// Move for `dt` seconds: along a glide or a trip, or by walking.
    fn move_along(&mut self, dt: f32) -> Result<()> {
        let now = Instant::now();
        self.notice.take_if(|(_, until)| now >= *until);

        if let Some(trip) = &mut self.trip {
            let arrived = trip.advance(&mut self.camera, dt);
            if trip.done() {
                self.trip = None;
            }
            if let Some(room) = arrived {
                let from = self.room.path.clone();
                self.enter(room, &from)?;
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
                self.leave_by(&exit);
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
            pointer: Some(size / 2.0),
            darkness: self.trip.as_ref().map_or(0.0, Trip::darkness),
            ..Contents::default()
        };
        contents.panes = self
            .here()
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
        contents.signs = self.door_signs();
        match aimed {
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
            _ => {}
        }

        let mut caption = self.notice.as_ref().map(|(text, _)| text.clone());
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
        }
        if let Some(caption) = caption {
            let height = (size.y / 36.0).clamp(16.0, 64.0);
            contents.captions.push(Sign {
                text: Text {
                    lines: vec![(caption, height as u16)],
                    max_width: (size.x * 0.8) as u16,
                },
                centre: vec3(size.x / 2.0, size.y - height * 2.0, 0.0).round(),
                right: Vec3::X,
                down: Vec3::Y,
                paper: cozy::INK,
                ink: cozy::CREAM,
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
        doors.chain(portals).collect()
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
            let text = Text {
                lines: vec![(file.name.display().to_string(), 30)],
                max_width: (tab.size.x * TAB_DENSITY) as u16,
            };
            let mut sign = Sign::hung(text, &tab, TAB_DENSITY);
            sign.paper = if picked == Some(folder.file) {
                cozy::WHITE
            } else {
                paper
            };
            if file.look == FileLook::Broken {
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
        });
        assert_eq!(scale_for((1280, 800), &room), 1);
        assert_eq!(scale_for((1920, 1080), &room), 2);
        assert_eq!(scale_for((2880, 1800), &room), 4);
        assert_eq!(scale_for((300, 200), &room), 1);
    }
}
