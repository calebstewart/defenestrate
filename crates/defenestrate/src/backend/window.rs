//! Running nested, as an ordinary window on another Wayland desktop.
//!
//! Modelled on Smithay's own winit backend (MIT). That one drops relative
//! mouse motion, which looking around depends on. Once a Smithay release has
//! https://github.com/Smithay/smithay/pull/2354 this can probably go.

#![expect(clippy::disallowed_methods, reason = "the desktop has real time")]

use super::Event;
use crate::{app::App, displays::DisplayId, files::titled};
use anyhow::{Context, Result, bail};
use defenestrate_world::monitor::Monitor;
use glow::HasContext;
use smithay::{
    backend::{
        egl::{
            EGLContext, EGLDisplay, EGLSurface,
            context::{GlAttributes, PixelFormatRequirements},
        },
        renderer::glow::GlowRenderer,
    },
    reexports::calloop::{
        self, EventLoop as Calloop, Interest, Mode, PostAction, generic::Generic,
    },
};
use std::{
    os::fd::AsFd,
    str::FromStr,
    sync::Arc,
    time::{Duration, Instant},
};
use wayland_egl::WlEglSurface;
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    platform::{
        pump_events::{EventLoopExtPumpEvents, PumpStatus},
        scancode::PhysicalKeyExtScancode,
    },
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{CursorGrabMode, Fullscreen, Window, WindowAttributes, WindowId},
};

/// How long the desktop has to say which monitor we are on.
const PATIENCE: Duration = Duration::from_millis(500);

pub struct Host {
    window: Arc<Window>,
    // Fields drop in order: the surfaces have to go before their display.
    surface: EGLSurface,
    /// The other displays.
    stand_ins: Vec<StandIn>,
    _display: EGLDisplay,
    size: (i32, i32),
    captured: bool,
    /// Whether the main one has the desktop's keyboard.
    focused: bool,
    release_key: &'static str,
    /// The directory you are in, for the title.
    room: String,
}

/// How many displays there are, counting the one you look through.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Monitors {
    Count(usize),
    /// As many as the desktop around this one has.
    All,
}

impl FromStr for Monitors {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Monitors> {
        match text.parse() {
            _ if text == "all" => Ok(Monitors::All),
            Ok(count) if (1..=16).contains(&count) => Ok(Monitors::Count(count)),
            _ => bail!("expected a number from 1 to 16, or all"),
        }
    }
}

/// A window that stands in for a display besides the main one. It only shows
/// pictures: input is for the main window.
struct StandIn {
    id: DisplayId,
    // The surface has to go before its window.
    surface: EGLSurface,
    window: Arc<Window>,
    size: (i32, i32),
    redraw: bool,
    closed: bool,
    focused: bool,
}

/// Collects what winit reports during one pump.
struct Inbox<'a> {
    host: &'a mut Host,
    events: Vec<Event>,
    redraw: bool,
    close: bool,
    /// Something was touched that does nothing here.
    stir: bool,
}

pub fn open(release_key: &'static str) -> Result<(Host, EventLoop<()>, GlowRenderer)> {
    let mut event_loop = EventLoop::new().context("connecting to the desktop")?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let attributes = Window::default_attributes()
        .with_title("Defenestrate")
        // Enough for a window to fit at full size on an ordinary monitor.
        .with_inner_size(LogicalSize::new(1440.0, 900.0));
    // Creating it here rather than in `resumed` is deprecated for the sake of
    // phones; Smithay does the same.
    #[allow(deprecated)]
    let window = Arc::new(event_loop.create_window(attributes)?);

    let RawWindowHandle::Wayland(handle) = window.window_handle()?.as_raw() else {
        bail!("only Wayland desktops are supported");
    };
    let size = window.inner_size().into();
    let (context, surface, display) = unsafe {
        let display = EGLDisplay::new(window.clone())?;
        let attributes = GlAttributes {
            version: (3, 0),
            profile: None,
            debug: cfg!(debug_assertions),
            // The desktop's frame callbacks set the pace. Waiting in EGL as
            // well would freeze every app while our window is hidden.
            vsync: false,
        };
        let format = PixelFormatRequirements::_8_bit();
        let context = EGLContext::new_with_config(&display, attributes, format)?;
        let (w, h): (i32, i32) = size;
        let native = WlEglSurface::new_from_raw(handle.surface.as_ptr().cast(), w, h)?;
        let format = context.pixel_format().context("no pixel format")?;
        let surface = EGLSurface::new(&display, format, context.config_id(), native)
            .map_err(smithay::backend::egl::Error::CreationFailed)?;
        (context, surface, display)
    };
    let mut renderer = unsafe { GlowRenderer::new(context)? };
    let mut host = Host {
        window,
        surface,
        stand_ins: Vec::new(),
        _display: display,
        size,
        captured: false,
        focused: false,
        release_key,
        room: String::new(),
    };
    host.set_title();
    host.appear(&mut event_loop, &mut renderer)?;
    Ok((host, event_loop, renderer))
}

impl Host {
    pub fn size(&self) -> (i32, i32) {
        self.size
    }

    /// The monitor we are on, if the desktop has said.
    fn known_monitor(&self) -> Option<Monitor> {
        // The scale that comes with the monitor is always whole, and that of our
        // window is the real one. Until they agree, ours is still to come.
        let whole = self.window.current_monitor()?.scale_factor();
        let agree = self.window.scale_factor().ceil() == whole;
        self.likely_monitor().filter(|_| agree)
    }

    fn likely_monitor(&self) -> Option<Monitor> {
        let pixels = self.window.current_monitor()?.size();
        let real = pixels.width > 0 && pixels.height > 0;
        let scale = self.window.scale_factor() as f32;
        real.then(|| Monitor::new((pixels.width as i32, pixels.height as i32), scale))
    }

    /// The display to begin with. If nobody says, our own window has to do.
    pub fn monitor(&self) -> Monitor {
        self.known_monitor()
            .or_else(|| self.likely_monitor())
            .unwrap_or_else(|| Monitor::new(self.size, self.window.scale_factor() as f32))
    }

    /// Show an empty window and wait to hear which monitor it is on, before any
    /// app asks how large to be.
    fn appear(&mut self, winit: &mut EventLoop<()>, renderer: &mut GlowRenderer) -> Result<()> {
        let gl = renderer.with_context(Arc::clone)?;
        unsafe {
            renderer
                .egl_context()
                .make_current_with_surface(&self.surface)?;
            gl.clear_color(0.95, 0.9, 0.8, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        self.window.pre_present_notify();
        self.surface.swap_buffers(None)?;
        let started = Instant::now();
        while self.known_monitor().is_none() && started.elapsed() < PATIENCE {
            let mut inbox = Inbox {
                host: self,
                events: Vec::new(),
                redraw: false,
                close: false,
                stir: false,
            };
            let status = winit.pump_app_events(Some(Duration::from_millis(10)), &mut inbox);
            if inbox.close || matches!(status, PumpStatus::Exit(_)) {
                bail!("closed before it began");
            }
        }
        if self.known_monitor().is_none() {
            tracing::warn!("the desktop does not say which monitor this is on");
        }
        Ok(())
    }

    fn set_title(&mut self) {
        let name = match self.room.as_str() {
            "" => "Defenestrate".to_owned(),
            room => format!("{room} - Defenestrate"),
        };
        self.window.set_title(&if self.captured {
            format!("{name} (tap {} to get the mouse back)", self.release_key)
        } else {
            format!("{name} (click to look around)")
        });
    }

    pub fn capture(&mut self, on: bool) {
        if self.captured == on {
            return;
        }
        let mode = if on {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
        if let Err(error) = self.window.set_cursor_grab(mode) {
            tracing::warn!("could not capture the mouse: {error}");
            return;
        }
        self.window.set_cursor_visible(!on);
        self.captured = on;
        self.set_title();
    }

    /// Whether you are at any of our windows.
    fn attended(&self) -> bool {
        self.focused || self.stand_ins.iter().any(|stand_in| stand_in.focused)
    }

    fn present(&mut self, app: &mut App) -> Result<()> {
        present(&self.window, &self.surface, self.size, app, |app, gl| {
            app.scene.present(gl);
        })
    }

    /// Open windows for the other displays, and plug those in.
    pub fn stand_in(
        &mut self,
        winit: &EventLoop<()>,
        app: &mut App,
        monitors: Monitors,
    ) -> Result<()> {
        let each: Vec<WindowAttributes> = match monitors {
            Monitors::Count(count) => {
                let small =
                    || Window::default_attributes().with_inner_size(LogicalSize::new(960.0, 600.0));
                (1..count).map(|_| small()).collect()
            }
            Monitors::All => {
                let ours = self.window.current_monitor();
                let others = self.window.available_monitors();
                let others = others.filter(|other| Some(other) != ours.as_ref());
                let whole = |monitor| Some(Fullscreen::Borderless(Some(monitor)));
                others
                    .map(|other| Window::default_attributes().with_fullscreen(whole(other)))
                    .collect()
            }
        };
        for attributes in each {
            let attributes = attributes.with_min_inner_size(LogicalSize::new(320.0, 200.0));
            // As for the main window.
            #[allow(deprecated)]
            let window = Arc::new(winit.create_window(attributes)?);
            let RawWindowHandle::Wayland(handle) = window.window_handle()?.as_raw() else {
                bail!("only Wayland desktops are supported");
            };
            let size: (i32, i32) = window.inner_size().into();
            let context = app.renderer.egl_context();
            let format = context.pixel_format().context("no pixel format")?;
            let surface = unsafe {
                let raw = handle.surface.as_ptr().cast();
                let native = WlEglSurface::new_from_raw(raw, size.0, size.1)?;
                EGLSurface::new(context.display(), format, context.config_id(), native)
                    .map_err(smithay::backend::egl::Error::CreationFailed)?
            };
            self.stand_ins.push(StandIn {
                id: app.plug(size, window.scale_factor() as f32),
                surface,
                window,
                size,
                redraw: false,
                closed: false,
                focused: false,
            });
        }
        self.name_stand_ins(app);
        Ok(())
    }

    /// They count anew when one goes.
    fn name_stand_ins(&self, app: &App) {
        for stand_in in &self.stand_ins {
            let number = app.displays.number(stand_in.id);
            let title = format!("Display {number} - Defenestrate");
            stand_in.window.set_title(&title);
        }
    }

    /// Whether any of them still has something to show.
    fn work_stand_ins(&mut self, app: &mut App) -> Result<bool> {
        let (closed, open): (Vec<_>, Vec<_>) = self
            .stand_ins
            .drain(..)
            .partition(|stand_in| stand_in.closed);
        self.stand_ins = open;
        if !closed.is_empty() {
            for stand_in in closed {
                app.unplug(stand_in.id);
                // This lets go of any surface, which may be that one's.
                unsafe { app.renderer.egl_context().make_current()? };
            }
            self.name_stand_ins(app);
        }
        let mut waiting = false;
        for stand_in in &mut self.stand_ins {
            let id = stand_in.id;
            let scale = stand_in.window.scale_factor() as f32;
            app.display_is(id, stand_in.size, scale);
            if std::mem::take(&mut stand_in.redraw) {
                app.draw_display(id)?;
                let StandIn {
                    window,
                    surface,
                    size,
                    ..
                } = stand_in;
                present(window, surface, *size, app, |app, gl| {
                    app.scene.present_display(gl, id);
                })?;
                app.display_done(id);
            }
            if app.display_waits(id) {
                // If it is hidden the desktop never answers, and that is fine.
                stand_in.window.request_redraw();
                waiting = true;
            }
        }
        Ok(waiting)
    }
}

fn present(
    window: &Window,
    surface: &EGLSurface,
    size: (i32, i32),
    app: &mut App,
    copy: impl FnOnce(&App, &glow::Context),
) -> Result<()> {
    // Before the surface becomes current, or Mesa keeps the old size.
    if surface.get_size().map(|s| (s.w, s.h)) != Some(size) {
        surface.resize(size.0, size.1, 0, 0);
    }
    let gl = app.renderer.with_context(Arc::clone)?;
    unsafe {
        let context = app.renderer.egl_context();
        context.make_current_with_surface(surface)?;
    }
    copy(app, &gl);
    window.pre_present_notify();
    surface.swap_buffers(None)?;
    Ok(())
}

impl ApplicationHandler for Inbox<'_> {
    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if id != self.host.window.id() {
            let mut all = self.host.stand_ins.iter_mut();
            let Some(stand_in) = all.find(|stand_in| stand_in.window.id() == id) else {
                return;
            };
            match event {
                WindowEvent::Resized(size) => {
                    stand_in.size = (size.width.max(1) as i32, size.height.max(1) as i32);
                    stand_in.redraw = true;
                }
                WindowEvent::RedrawRequested => stand_in.redraw = true,
                WindowEvent::CloseRequested => stand_in.closed = true,
                WindowEvent::Focused(on) => stand_in.focused = on,
                WindowEvent::KeyboardInput {
                    is_synthetic: false,
                    ..
                }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::CursorMoved { .. } => self.stir = true,
                _ => {}
            }
            return;
        }
        match event {
            WindowEvent::Resized(size) => {
                self.host.size = (size.width.max(1) as i32, size.height.max(1) as i32);
                self.redraw = true;
            }
            WindowEvent::RedrawRequested => self.redraw = true,
            WindowEvent::CloseRequested => self.close = true,
            WindowEvent::Focused(true) => self.host.focused = true,
            WindowEvent::Focused(false) => {
                self.host.focused = false;
                self.host.capture(false);
                self.events.push(Event::Lost);
            }
            // Apps repeat held keys themselves.
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if !event.repeat => {
                if let Some(code) = event.physical_key.to_scancode() {
                    let pressed = event.state == ElementState::Pressed;
                    self.events.push(Event::Key { code, pressed });
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                if !self.host.captured {
                    // This click only takes hold of the mouse.
                    if pressed {
                        self.host.capture(true);
                    }
                    self.stir = true;
                    return;
                }
                let code = match button {
                    MouseButton::Left => 0x110,
                    MouseButton::Right => 0x111,
                    MouseButton::Middle => 0x112,
                    MouseButton::Forward => 0x115,
                    MouseButton::Back => 0x116,
                    MouseButton::Other(code) => code as u32,
                };
                self.events.push(Event::Button { code, pressed });
            }
            WindowEvent::CursorMoved { .. } | WindowEvent::MouseWheel { .. }
                if !self.host.captured =>
            {
                self.stir = true;
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x as f64, y as f64),
                    MouseScrollDelta::PixelDelta(by) => (by.x / 15.0, by.y / 15.0),
                };
                self.events.push(Event::Scroll { x: -x, y: -y });
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && self.host.captured
        {
            self.events.push(Event::Motion { x, y });
        }
    }
}

pub fn run(
    mut host: Host,
    mut winit: EventLoop<()>,
    mut events: Calloop<'static, App>,
    app: &mut App,
) -> Result<()> {
    // Only to wake up: winit reads its own socket in the pump below.
    let fd = winit.as_fd().try_clone_to_owned()?;
    events
        .handle()
        .insert_source(Generic::new(fd, Interest::READ, Mode::Level), |_, _, _| {
            Ok::<_, std::io::Error>(PostAction::Continue)
        })
        .map_err(|e: calloop::InsertError<_>| e.error)?;

    loop {
        let mut inbox = Inbox {
            host: &mut host,
            events: Vec::new(),
            redraw: false,
            close: false,
            stir: false,
        };
        let status = winit.pump_app_events(Some(Duration::ZERO), &mut inbox);
        let Inbox {
            events: input,
            redraw,
            close,
            stir,
            ..
        } = inbox;
        if close || matches!(status, PumpStatus::Exit(_)) {
            break;
        }
        app.resize(host.size());
        app.settle(host.known_monitor());
        app.attend(host.attended());
        if stir {
            app.nudged();
        }
        for event in input {
            app.input(event);
        }
        app.doze();
        if std::mem::take(&mut app.free_mouse) {
            host.capture(false);
        }
        if redraw {
            app.draw()?;
            if app.quit {
                break;
            }
            // The desktop around this one shows it to anybody.
            let room = if app.outside() {
                String::new()
            } else {
                titled(&app.room.id)
            };
            if host.room != room {
                host.room = room;
                host.set_title();
            }
            host.present(app)?;
            app.frame_done();
        }
        let mut waiting = app.wants_redraw();
        if waiting {
            host.window.request_redraw();
        }
        waiting |= host.work_stand_ins(app)?;
        app.flush();
        let nap = Duration::from_millis(match (waiting, app.settling()) {
            (true, _) => 16,
            (_, true) => 50,
            _ => 500,
        });
        events.dispatch(nap, app)?;
    }
    Ok(())
}
