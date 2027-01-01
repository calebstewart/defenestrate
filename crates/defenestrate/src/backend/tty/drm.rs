//! The graphics card itself. What goes on it, and when, is up to `screen.rs`. No test runs
//! this: see `CLAUDE.md` for what to try on a real computer once it changes.

use super::screen::{Gpu, Plugged, Surface};
use crate::{app::App, displays::DisplayId};
use anyhow::{Context, Result, bail};
use smithay::{
    backend::{
        allocator::{
            Format, Fourcc, Modifier,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{DrmDevice, DrmDeviceFd, DrmDeviceNotifier, GbmBufferedSurface},
        egl::{EGLContext, EGLDisplay},
        renderer::{Bind, Frame, Renderer, glow::GlowRenderer},
        session::{Session, libseat::LibSeatSession},
        udev::primary_gpu,
    },
    reexports::{
        drm::control::{Device, Mode, ModeTypeFlags, connector, crtc, from_u32},
        rustix::fs::OFlags,
    },
    utils::{DeviceFd, Transform},
};

pub struct Drm {
    drm: DrmDevice,
    gbm: GbmDevice<DrmDeviceFd>,
    /// What the renderer can draw to.
    formats: Vec<Format>,
}

/// Each picture comes with whether it is plain.
pub struct Pictures(GbmBufferedSurface<GbmAllocator<DrmDeviceFd>, bool>);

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

impl Drm {
    /// Take over the card.
    pub fn open(session: &mut LibSeatSession) -> Result<(Drm, DrmDeviceNotifier, GlowRenderer)> {
        let path = primary_gpu(session.seat())?.context("no graphics card")?;
        tracing::info!("graphics card {}", path.display());
        let flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK;
        let file = session
            .open(&path, flags)
            .with_context(|| format!("opening {}", path.display()))?;
        let file = DrmDeviceFd::new(DeviceFd::from(file));
        let (drm, notifier) = DrmDevice::new(file.clone(), true)?;
        let gbm = GbmDevice::new(file)?;
        let renderer = unsafe {
            let display = EGLDisplay::new(gbm.clone()).context("EGL on the graphics card")?;
            GlowRenderer::new(EGLContext::new(&display)?)?
        };
        let formats = renderer.egl_context().dmabuf_render_formats();
        let formats = formats.iter().copied().collect();
        Ok((Drm { drm, gbm, formats }, notifier, renderer))
    }

    /// Something that can drive this display and drives no other.
    fn free_crtc(&self, connector: &connector::Info, used: &[u32]) -> Result<crtc::Handle> {
        let resources = self.drm.resource_handles()?;
        for encoder in connector.encoders() {
            let encoder = self.drm.get_encoder(*encoder)?;
            let fit = resources.filter_crtcs(encoder.possible_crtcs());
            let free = |crtc: &crtc::Handle| !used.contains(&u32::from(*crtc));
            if let Some(crtc) = fit.into_iter().find(free) {
                return Ok(crtc);
            }
        }
        bail!("the card has no room for another display")
    }

    fn surface(
        &mut self,
        connector: &connector::Info,
        mode: Mode,
        crtc: crtc::Handle,
        fits: impl Fn(&Format) -> bool,
    ) -> Result<Pictures> {
        let surface = self.drm.create_surface(crtc, mode, &[connector.handle()])?;
        let flags = GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT;
        Ok(Pictures(GbmBufferedSurface::new(
            surface,
            GbmAllocator::new(self.gbm.clone(), flags),
            // Without alpha, which our pictures may have some of.
            &[Fourcc::Xrgb8888, Fourcc::Xbgr8888, Fourcc::Argb8888],
            self.formats.iter().copied().filter(fits),
        )?))
    }
}

impl Gpu for Drm {
    type Mode = Mode;
    type Surface = Pictures;

    fn plugged_in(&self) -> Result<Vec<Plugged<Mode>>> {
        let mut found = Vec::new();
        for &handle in self.drm.resource_handles()?.connectors() {
            let connector = match self.drm.get_connector(handle, true) {
                Ok(connector) => connector,
                Err(error) => {
                    // Those of a dock come and go.
                    tracing::warn!("a display went while we looked: {error}");
                    continue;
                }
            };
            if connector.state() == connector::State::Connected
                && let Some(mode) = best(connector.modes())
            {
                let (w, h) = mode.size();
                found.push(Plugged {
                    connector: handle.into(),
                    name: name(&connector),
                    built_in: built_in(&connector),
                    mode,
                    size: (w.into(), h.into()),
                    rate: mode.vrefresh(),
                    millimetres: connector.size().unwrap_or_default(),
                });
            }
        }
        Ok(found)
    }

    fn light(&mut self, display: &Plugged<Mode>, used: &[u32]) -> Result<(u32, Pictures)> {
        let (name, mode) = (&display.name, display.mode);
        let handle = from_u32(display.connector).context("no such socket")?;
        let connector = self.drm.get_connector(handle, false)?;
        for mode in connector.modes() {
            let asked = mode.mode_type().contains(ModeTypeFlags::PREFERRED);
            let ((w, h), rate) = (mode.size(), mode.vrefresh());
            let asked = if asked { ", preferred" } else { "" };
            tracing::info!("{name} can do {w}x{h} at {rate} Hz{asked}");
        }
        let crtc = self.free_crtc(&connector, used)?;
        // The card's own ways to lay out a picture may take more than it has for so
        // many displays. The plain one always works.
        let plain =
            |format: &Format| matches!(format.modifier, Modifier::Linear | Modifier::Invalid);
        let surface = match self.surface(&connector, mode, crtc, |_| true) {
            Err(error) => {
                tracing::warn!("{name} gets plain pictures: {error:#}");
                self.surface(&connector, mode, crtc, plain)?
            }
            surface => surface?,
        };
        Ok((crtc.into(), surface))
    }

    fn pause(&mut self) {
        self.drm.pause();
    }

    fn activate(&mut self) -> Result<()> {
        Ok(self.drm.activate(true)?)
    }

    fn reset(&mut self) -> Result<()> {
        Ok(self.drm.reset_state()?)
    }
}

impl Surface for Pictures {
    fn queue(
        &mut self,
        app: &mut App,
        id: Option<DisplayId>,
        size: (i32, i32),
        plain: bool,
    ) -> Result<()> {
        let (mut buffer, _) = self.0.next_buffer()?;
        let done = {
            let mut target = app.renderer.bind(&mut buffer)?;
            let mut frame = app
                .renderer
                .render(&mut target, size.into(), Transform::Normal)?;
            frame.with_context(|gl| app.scene.present_from_top(gl, id))?;
            frame.finish()?
        };
        Ok(self.0.queue_buffer(Some(done), None, plain)?)
    }

    fn submitted(&mut self) -> Result<Option<bool>> {
        Ok(self.0.frame_submitted()?)
    }

    fn clear(&mut self) -> Result<()> {
        Ok(self.0.surface().clear()?)
    }
}
