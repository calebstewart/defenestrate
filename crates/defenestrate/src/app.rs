//! The running program: the room you are in and the windows hanging in it.

use crate::{
    input::Held,
    render::{HANG, Mark, Pane, Scene, surface},
    wayland::Protocols,
};
use anyhow::Result;
use defenestrate_world::{
    aim::{Hit, aim},
    camera::Camera,
    focus::Focus,
    room::{PIXELS_PER_METRE, Place, Room},
};
use glam::{Vec2, vec2};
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
    process::{Child, Command},
    sync::Arc,
    time::{Duration, Instant},
};

/// A window's number, for as long as it is open.
pub type Id = u32;

pub struct AppWindow {
    pub id: Id,
    pub window: Window,
    /// Which of the room's spots it hangs in.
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
    pub focus: Focus<Id>,
    /// Where the mouse is on the focused window, from (0, 0) to (1, 1).
    pub cursor: Vec2,
    pub held: Held,
    pub windows: Vec<AppWindow>,
    pub next_id: Id,

    /// The command that opens a terminal, and the socket it should use.
    pub terminal: Vec<String>,
    pub socket: std::ffi::OsString,
    pub children: Vec<Child>,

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

    /// The window under the crosshair.
    pub fn aimed(&self) -> Option<(Id, Hit)> {
        let hit = aim(&self.camera, self.windows.iter().map(|w| self.face(w)))?;
        Some((self.windows[hit.index].id, hit))
    }

    pub fn window(&self, id: Id) -> Option<&AppWindow> {
        self.windows.iter().find(|w| w.id == id)
    }

    pub fn focused(&self) -> Option<&AppWindow> {
        self.focus.window().and_then(|id| self.window(*id))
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

    /// How many windows have something to show.
    pub fn windows_shown(&self) -> usize {
        self.windows.iter().filter(|w| w.picture.is_some()).count()
    }

    pub fn wants_redraw(&self) -> bool {
        self.stale || self.focus.gliding() || (self.focus.walking() && self.held.walking())
    }

    /// Draw a frame, moving you along by the time since the last one.
    pub fn draw(&mut self) -> Result<()> {
        // After a rest the last frame is long gone, but you only just set off.
        let dt = self.last_frame.elapsed().as_secs_f32().min(0.05);
        self.last_frame = Instant::now();
        self.stale = false;
        if !self.focus.advance(&mut self.camera, dt) && self.focus.walking() {
            let (ahead, right) = self.held.direction();
            self.camera.walk(&self.room, ahead, right, dt);
        }

        for window in &mut self.windows {
            if std::mem::take(&mut window.changed) {
                let old = window.picture.take();
                window.picture =
                    surface::flatten(&mut self.renderer, &window.window, self.scale, old)?;
            }
        }

        let aimed = self.focus.walking().then(|| self.aimed()).flatten();
        let panes: Vec<Pane> = self
            .windows
            .iter()
            .map(|window| Pane {
                place: self.place(window),
                texture: window.picture.as_ref().and_then(surface::Flat::id),
                mark: if self.focus.window() == Some(&window.id) {
                    Mark::Focused
                } else if aimed.is_some_and(|(id, _)| id == window.id) {
                    Mark::Aimed
                } else {
                    Mark::None
                },
            })
            .collect();
        let size = self.view_size();
        let pointer = match self.focused() {
            Some(window) => {
                let at = self.face(window).point(self.cursor);
                let ndc = self.camera.view_projection(size).project_point3(at);
                Some(vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0 * size)
            }
            None => Some(size / 2.0),
        };
        let gl = self.renderer.with_context(Arc::clone)?;
        self.scene
            .draw(&gl, self.view, &self.camera, &panes, pointer)
    }

    /// The frame is on its way to the screen: apps may draw their next.
    pub fn frame_done(&mut self) {
        let time = self.time();
        for window in &self.windows {
            window
                .window
                .send_frame(&self.output, time, Some(Duration::ZERO), |_, _| {
                    Some(self.output.clone())
                });
        }
        self.children
            .retain_mut(|child| matches!(child.try_wait(), Ok(None)));
    }

    pub fn flush(&mut self) {
        if let Err(error) = self.display.flush_clients() {
            tracing::warn!("sending to apps: {error}");
        }
    }

    /// Open a terminal in this room's directory.
    pub fn open_terminal(&mut self) {
        let Some((program, args)) = self.terminal.split_first() else {
            return;
        };
        let child = Command::new(program)
            .args(args)
            .current_dir(&self.room.path)
            .env("WAYLAND_DISPLAY", &self.socket)
            // Or apps could open on the desktop outside instead.
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .env_remove("XDG_ACTIVATION_TOKEN")
            .spawn();
        match child {
            Ok(child) => self.children.push(child),
            Err(error) => tracing::error!("could not start {program}: {error}"),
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
