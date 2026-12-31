//! The graphics card, and the picture on the screen.

use crate::app::App;
use anyhow::{Context, Result, bail};
use defenestrate_world::monitor::{Monitor, likely_scale};
use smithay::{
    backend::{
        allocator::{
            Fourcc,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{DrmDevice, DrmDeviceFd, DrmDeviceNotifier, GbmBufferedSurface},
        egl::{EGLContext, EGLDisplay},
        renderer::{Bind, Frame, Renderer, glow::GlowRenderer},
        session::{Session, libseat::LibSeatSession},
        udev::primary_gpu,
    },
    reexports::{
        drm::control::{Device, Mode, ModeTypeFlags, connector, crtc},
        rustix::fs::OFlags,
    },
    utils::{DeviceFd, Transform},
};
use std::time::{Duration, Instant};

/// How long a picture may take to get to the screen. After that nobody will tell.
const LOST: Duration = Duration::from_secs(1);
/// How long to wait before trying a picture again that the card would not take.
const AGAIN: Duration = Duration::from_millis(50);
/// How often it may refuse in a row. Better out than a black screen.
const REFUSALS: u32 = 100;

pub struct Card {
    // Fields drop in order: the screen has to go before its card.
    pub screen: Screen,
    drm: DrmDevice,
}

/// The one you look through.
pub struct Screen {
    surface: GbmBufferedSurface<GbmAllocator<DrmDeviceFd>, ()>,
    pub crtc: crtc::Handle,
    pub monitor: Monitor,
    pub size: (i32, i32),
    /// Since when a picture is on its way.
    flipping: Option<Instant>,
    /// When it last refused one, and how often it has since the last it took.
    refused: Option<Instant>,
    refusals: u32,
}

/// Whether a display is part of the computer.
fn built_in(connector: &connector::Info) -> bool {
    use connector::Interface::{DSI, EmbeddedDisplayPort, LVDS};
    matches!(connector.interface(), EmbeddedDisplayPort | LVDS | DSI)
}

fn name(connector: &connector::Info) -> String {
    let number = connector.interface_id();
    format!("{}-{number}", connector.interface().as_str())
}

/// The mode a display asks for, or else its largest.
fn best(modes: &[Mode]) -> Option<Mode> {
    let asked = |mode: &&Mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED);
    let large = |mode: &&Mode| {
        let (w, h) = mode.size();
        (u32::from(w) * u32::from(h), mode.vrefresh())
    };
    let mode = modes.iter().find(asked);
    mode.or_else(|| modes.iter().max_by_key(large)).copied()
}

/// The display to look through: the computer's own, or else the first.
fn find(drm: &DrmDevice) -> Result<(connector::Info, Mode, crtc::Handle)> {
    let resources = drm.resource_handles()?;
    let mut found = Vec::new();
    for &handle in resources.connectors() {
        let connector = drm.get_connector(handle, true)?;
        tracing::info!(
            state = ?connector.state(),
            millimetres = ?connector.size(),
            "display {}",
            name(&connector),
        );
        for mode in connector.modes() {
            let asked = mode.mode_type().contains(ModeTypeFlags::PREFERRED);
            let ((w, h), rate) = (mode.size(), mode.vrefresh());
            tracing::info!(
                "  {w}x{h} at {rate} Hz{}",
                if asked { ", preferred" } else { "" }
            );
        }
        if connector.state() == connector::State::Connected
            && let Some(mode) = best(connector.modes())
        {
            found.push((connector, mode));
        }
    }
    found.sort_by_key(|(connector, _)| !built_in(connector));
    for (connector, mode) in found {
        let mut encoders = connector
            .encoders()
            .iter()
            .flat_map(|e| drm.get_encoder(*e));
        let crtc = encoders.find_map(|encoder| {
            let fit = resources.filter_crtcs(encoder.possible_crtcs());
            fit.first().copied()
        });
        match crtc {
            Some(crtc) => return Ok((connector, mode, crtc)),
            None => tracing::warn!("nothing can drive {}", name(&connector)),
        }
    }
    bail!("no display is connected")
}

impl Card {
    /// Take over the card and light up a display.
    pub fn open(
        session: &mut LibSeatSession,
        scale: Option<f32>,
    ) -> Result<(Card, DrmDeviceNotifier, GlowRenderer)> {
        let path = primary_gpu(session.seat())?.context("no graphics card")?;
        tracing::info!("graphics card {}", path.display());
        let flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK;
        let file = session
            .open(&path, flags)
            .with_context(|| format!("opening {}", path.display()))?;
        let file = DrmDeviceFd::new(DeviceFd::from(file));
        let (mut drm, notifier) = DrmDevice::new(file.clone(), true)?;
        let gbm = GbmDevice::new(file)?;
        let renderer = unsafe {
            let display = EGLDisplay::new(gbm.clone()).context("EGL on the graphics card")?;
            GlowRenderer::new(EGLContext::new(&display)?)?
        };

        let (connector, mode, crtc) = find(&drm)?;
        let (w, h) = mode.size();
        let size = (i32::from(w), i32::from(h));
        let millimetres = connector.size().unwrap_or_default();
        let likely = likely_scale(size, millimetres, built_in(&connector));
        let monitor = Monitor::new(size, scale.unwrap_or(likely));
        tracing::info!(
            "showing {w}x{h} at {} Hz on {}, scale {} ({likely} is likely), windows {}",
            mode.vrefresh(),
            name(&connector),
            monitor.scale,
            monitor.window(),
        );
        let surface = drm.create_surface(crtc, mode, &[connector.handle()])?;
        let flags = GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT;
        let surface = GbmBufferedSurface::new(
            surface,
            GbmAllocator::new(gbm, flags),
            // Without alpha, which our pictures may have some of.
            &[Fourcc::Xrgb8888, Fourcc::Xbgr8888, Fourcc::Argb8888],
            renderer.egl_context().dmabuf_render_formats().clone(),
        )?;
        let screen = Screen {
            surface,
            crtc,
            monitor,
            size,
            flipping: None,
            refused: None,
            refusals: 0,
        };
        Ok((Card { screen, drm }, notifier, renderer))
    }

    /// Somebody else has the screen now.
    pub fn pause(&mut self) {
        self.drm.pause();
    }

    /// It is ours again, in whatever state they left it.
    pub fn resume(&mut self) {
        if let Err(error) = self.drm.activate(true) {
            tracing::warn!("taking the screen back: {error}");
        }
        // Whatever was on its way is not coming.
        self.screen.shown();
        self.screen.refused = None;
        self.screen.refusals = 0;
    }
}

impl Screen {
    /// A picture has made it to the screen.
    pub fn shown(&mut self) {
        self.flipping = None;
        if let Err(error) = self.surface.frame_submitted() {
            self.refuse(&error);
        }
    }

    fn refuse(&mut self, error: &dyn std::fmt::Display) {
        self.refused = Some(Instant::now());
        self.refusals += 1;
        // Once is nothing, and often is all the same.
        if self.refusals.is_power_of_two() {
            tracing::warn!("no picture ({} in a row): {error}", self.refusals);
        }
    }

    /// How long until it takes the next picture, if it does not now and nothing
    /// will tell.
    pub fn wait(&mut self) -> Option<Duration> {
        if let Some(since) = self.flipping {
            if since.elapsed() < LOST {
                return Some(LOST);
            }
            tracing::warn!("the last picture got lost");
            self.shown();
        }
        let ago = self.refused?.elapsed();
        (ago < AGAIN).then(|| AGAIN - ago)
    }

    /// Send the scene to the screen.
    pub fn present(&mut self, app: &mut App) -> Result<()> {
        match self.send(app) {
            Ok(()) => {
                self.flipping = Some(Instant::now());
                self.refused = None;
                self.refusals = 0;
            }
            Err(error) => {
                self.refuse(&format!("{error:#}"));
                // What it would have shown is still to come.
                app.stale = true;
                if self.refusals >= REFUSALS {
                    return Err(error.context("the screen takes no pictures"));
                }
            }
        }
        Ok(())
    }

    fn send(&mut self, app: &mut App) -> Result<()> {
        let (mut buffer, _) = self.surface.next_buffer()?;
        let done = {
            let mut target = app.renderer.bind(&mut buffer)?;
            let size = self.size.into();
            let mut frame = app.renderer.render(&mut target, size, Transform::Normal)?;
            frame.with_context(|gl| app.scene.present_from_top(gl))?;
            frame.finish()?
        };
        Ok(self.surface.queue_buffer(Some(done), None, ())?)
    }
}
