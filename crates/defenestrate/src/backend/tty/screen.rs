//! The graphics card, and the pictures on its screens.

use crate::{app::App, displays::DisplayId};
use anyhow::{Context, Result, bail};
use defenestrate_world::monitor::{Monitor, likely_scale};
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
        drm::control::{Device, Mode, ModeTypeFlags, connector, crtc},
        rustix::fs::OFlags,
    },
    utils::{DeviceFd, Transform},
};
use std::{
    str::FromStr,
    time::{Duration, Instant},
};

/// How long a picture may take to get to the screen. After that nobody will tell.
const LOST: Duration = Duration::from_secs(1);
/// How long to wait before trying a picture again that the card would not take, and
/// how long if it keeps refusing.
const AGAIN: Duration = Duration::from_millis(50);
const SELDOM: Duration = Duration::from_secs(1);
/// How long the main one may refuse. Better out than a black screen.
const REFUSAL: Duration = Duration::from_secs(5);

/// The scale of the display with this name, or of all that are not named.
#[derive(Debug, Clone, PartialEq)]
pub struct Scale(Option<String>, f32);

impl FromStr for Scale {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Scale> {
        let (name, scale) = match text.split_once('=') {
            Some((name, scale)) => (Some(name.to_owned()), scale),
            None => (None, text),
        };
        Ok(Scale(name, crate::scale(scale)?))
    }
}

/// What you asked for, rather than what is likely.
#[derive(Debug, Clone, Default)]
pub struct Wishes {
    pub scales: Vec<Scale>,
    /// The name of the display to look through.
    pub main: Option<String>,
}

impl Wishes {
    fn scale(&self, name: &str) -> Option<f32> {
        let find = |name: Option<&str>| self.scales.iter().find(|s| s.0.as_deref() == name);
        find(Some(name)).or_else(|| find(None)).map(|s| s.1)
    }
}

pub struct Card {
    // Fields drop in order: the screens have to go before their card.
    /// In the order of the card's sockets.
    screens: Vec<Screen>,
    drm: DrmDevice,
    gbm: GbmDevice<DrmDeviceFd>,
    /// What the renderer can draw to.
    formats: Vec<Format>,
    wishes: Wishes,
    /// The display you first looked through. You do again when it is back.
    first: Option<String>,
    /// Whether the laptop is shut, so that nobody sees its own display.
    pub shut: bool,
}

/// A display with our pictures on it.
pub struct Screen {
    name: String,
    connector: connector::Handle,
    mode: Mode,
    built_in: bool,
    /// Which of the world's displays it is. None for the one you look through.
    id: Option<DisplayId>,
    /// Each picture comes with whether it is plain.
    surface: GbmBufferedSurface<GbmAllocator<DrmDeviceFd>, bool>,
    crtc: crtc::Handle,
    pub monitor: Monitor,
    pub size: (i32, i32),
    /// Since when a picture is on its way.
    flipping: Option<Instant>,
    refusal: Option<Refusal>,
    /// It does not have the world's last picture, whatever the world thinks.
    blank: bool,
    /// The picture on it has nothing of the inside of the world, as far as we know.
    plain: bool,
}

/// The card takes no pictures for a display.
struct Refusal {
    since: Instant,
    last: Instant,
    count: u32,
}

/// A display that is plugged in, and how to show something on it.
struct Found {
    name: String,
    connector: connector::Info,
    mode: Mode,
}

/// Which of these to look through, given the name of each and whether it is built
/// in. The names in `order` come first.
fn leading(displays: &[(&str, bool)], order: &[Option<&str>]) -> Option<usize> {
    let named = |name: &str| displays.iter().position(|(other, _)| *other == name);
    let mut wanted = order.iter().flatten().filter_map(|name| named(name));
    wanted
        .next()
        .or_else(|| displays.iter().position(|(_, built_in)| *built_in))
        .or_else(|| (!displays.is_empty()).then_some(0))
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

/// Every display that is plugged in.
fn plugged_in(drm: &DrmDevice) -> Result<Vec<Found>> {
    let mut found = Vec::new();
    for &handle in drm.resource_handles()?.connectors() {
        let connector = match drm.get_connector(handle, true) {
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
            found.push(Found {
                name: name(&connector),
                connector,
                mode,
            });
        }
    }
    Ok(found)
}

impl Card {
    /// Take over the card and light up every display.
    pub fn open(
        session: &mut LibSeatSession,
        wishes: Wishes,
    ) -> Result<(Card, DrmDeviceNotifier, GlowRenderer)> {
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
        let mut card = Card {
            screens: Vec::new(),
            drm,
            gbm,
            formats: formats.iter().copied().collect(),
            wishes,
            first: None,
            shut: false,
        };
        card.look()?;
        let main = card.leading().context("no display is connected")?;
        card.first = Some(card.screens[main].name.clone());
        // It has to be known which one that is before there is a world.
        card.screens.swap(0, main);
        Ok((card, notifier, renderer))
    }

    /// The one you look through, if any display is left. Until `arrange` has been
    /// called that is the first.
    pub fn main(&mut self) -> Option<&mut Screen> {
        self.screens.iter_mut().find(|screen| screen.id.is_none())
    }

    pub fn screens(&mut self) -> impl Iterator<Item = &mut Screen> {
        self.screens.iter_mut()
    }

    fn leading(&self) -> Option<usize> {
        let displays = self.screens.iter().map(|s| (s.name.as_str(), s.built_in));
        let displays: Vec<_> = displays.collect();
        let now = self.screens.iter().find(|screen| screen.id.is_none());
        let now = now.map(|screen| screen.name.as_str());
        leading(
            &displays,
            &[self.wishes.main.as_deref(), self.first.as_deref(), now],
        )
    }

    /// See which displays there are. Gives those that went.
    fn look(&mut self) -> Result<Vec<Screen>> {
        let mut found = plugged_in(&self.drm)?;
        if self.shut && found.iter().any(|found| !built_in(&found.connector)) {
            found.retain(|found| !built_in(&found.connector));
        }
        let still = |screen: &Screen| {
            let same =
                |f: &Found| f.connector.handle() == screen.connector && f.mode == screen.mode;
            found.iter().any(same)
        };
        let (stay, gone) = self.screens.drain(..).partition(still);
        self.screens = stay;
        let handles: Vec<_> = found.iter().map(|found| found.connector.handle()).collect();
        for found in found {
            if self
                .screens
                .iter()
                .any(|s| s.connector == found.connector.handle())
            {
                continue;
            }
            match self.light(&found) {
                Ok(screen) => self.screens.push(screen),
                Err(error) => tracing::warn!("nothing on {}: {error:#}", found.name),
            }
        }
        let place = |screen: &Screen| handles.iter().position(|h| *h == screen.connector);
        self.screens.sort_by_key(place);
        Ok(gone)
    }

    /// Follow displays that came or went.
    pub fn arrange(&mut self, app: &mut App) -> Result<()> {
        let gone = self.look()?;
        for screen in gone {
            tracing::info!("{} is gone", screen.name);
            if let Some(id) = screen.id {
                app.unplug(id);
            }
        }
        let main = self.leading();
        if let Some(main) = main.map(|main| &mut self.screens[main])
            && let Some(id) = main.id.take()
        {
            app.unplug(id);
        }
        for (index, screen) in self.screens.iter_mut().enumerate() {
            if Some(index) == main {
                tracing::info!("you look through {}", screen.name);
            } else if screen.id.is_none() {
                screen.id = Some(app.plug(screen.size, screen.monitor.scale));
            }
        }
        if main.is_none() {
            tracing::warn!("no display is left");
        }
        app.stale = true;
        Ok(())
    }

    /// Something that can drive this display and drives no other.
    fn free_crtc(&self, connector: &connector::Info) -> Result<crtc::Handle> {
        let resources = self.drm.resource_handles()?;
        for encoder in connector.encoders() {
            let encoder = self.drm.get_encoder(*encoder)?;
            let fit = resources.filter_crtcs(encoder.possible_crtcs());
            let used = |crtc: &crtc::Handle| self.screens.iter().any(|s| s.crtc == *crtc);
            if let Some(crtc) = fit.into_iter().find(|crtc| !used(crtc)) {
                return Ok(crtc);
            }
        }
        bail!("the card has no room for another display")
    }

    /// Get a display ready for pictures.
    fn light(&mut self, found: &Found) -> Result<Screen> {
        let Found {
            name,
            connector,
            mode,
        } = found;
        for mode in connector.modes() {
            let asked = mode.mode_type().contains(ModeTypeFlags::PREFERRED);
            let ((w, h), rate) = (mode.size(), mode.vrefresh());
            let asked = if asked { ", preferred" } else { "" };
            tracing::info!("{name} can do {w}x{h} at {rate} Hz{asked}");
        }
        let (w, h) = mode.size();
        let size = (i32::from(w), i32::from(h));
        let millimetres = connector.size().unwrap_or_default();
        let likely = likely_scale(size, millimetres, built_in(connector));
        let monitor = Monitor::new(size, self.wishes.scale(name).unwrap_or(likely));
        tracing::info!(
            "showing {w}x{h} at {} Hz on {name}, {millimetres:?} mm, scale {} ({likely} is \
             likely), windows {}",
            mode.vrefresh(),
            monitor.scale,
            monitor.window(),
        );
        let crtc = self.free_crtc(connector)?;
        // The card's own ways to lay out a picture may take more than it has for so
        // many displays. The plain one always works.
        let plain =
            |format: &Format| matches!(format.modifier, Modifier::Linear | Modifier::Invalid);
        let surface = match self.surface(connector, *mode, crtc, |_| true) {
            Err(error) => {
                tracing::warn!("{name} gets plain pictures: {error:#}");
                self.surface(connector, *mode, crtc, plain)?
            }
            surface => surface?,
        };
        Ok(Screen {
            name: name.clone(),
            connector: connector.handle(),
            mode: *mode,
            built_in: built_in(connector),
            id: None,
            surface,
            crtc,
            monitor,
            size,
            flipping: None,
            refusal: None,
            blank: true,
            plain: false,
        })
    }

    fn surface(
        &mut self,
        connector: &connector::Info,
        mode: Mode,
        crtc: crtc::Handle,
        fits: impl Fn(&Format) -> bool,
    ) -> Result<GbmBufferedSurface<GbmAllocator<DrmDeviceFd>, bool>> {
        let surface = self.drm.create_surface(crtc, mode, &[connector.handle()])?;
        let flags = GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT;
        Ok(GbmBufferedSurface::new(
            surface,
            GbmAllocator::new(self.gbm.clone(), flags),
            // Without alpha, which our pictures may have some of.
            &[Fourcc::Xrgb8888, Fourcc::Xbgr8888, Fourcc::Argb8888],
            self.formats.iter().copied().filter(fits),
        )?)
    }

    /// A picture has made it to a screen.
    pub fn shown(&mut self, crtc: crtc::Handle) {
        if let Some(screen) = self.screens.iter_mut().find(|s| s.crtc == crtc) {
            screen.shown();
        }
    }

    /// Whether every screen has a picture on it with nothing of the inside. The one
    /// you look through may have an older one of those until the world has `drawn`.
    pub fn dark(&mut self, drawn: bool) -> bool {
        // One with a picture on its way may be about to show it.
        let dark = |screen: &Screen| screen.plain && screen.flipping.is_none();
        (drawn || self.main().is_none()) && self.screens.iter().all(dark)
    }

    /// Turn off every screen that may still show something. The next picture turns
    /// it on again.
    pub fn switch_off(&mut self) {
        for screen in self.screens.iter_mut() {
            if screen.plain && screen.flipping.is_none() {
                continue;
            }
            tracing::warn!("{} did not go dark, and is switched off", screen.name);
            if let Err(error) = screen.surface.surface().clear() {
                tracing::warn!("nor did it do that: {error}");
            }
            screen.blank = true;
        }
    }

    /// Somebody else has the screens now.
    pub fn pause(&mut self) {
        self.drm.pause();
    }

    /// They are ours again, in whatever state they were left.
    pub fn resume(&mut self) {
        if let Err(error) = self.drm.activate(true) {
            tracing::warn!("taking the screens back: {error}");
        }
        self.afresh();
    }

    /// They were ours all along, but something else may have changed them.
    pub fn reset(&mut self) {
        if let Err(error) = self.drm.reset_state() {
            tracing::warn!("setting the screens up again: {error}");
        }
        self.afresh();
    }

    fn afresh(&mut self) {
        for screen in &mut self.screens {
            // Whatever was on its way is not coming.
            screen.lost();
            screen.refusal = None;
            screen.blank = true;
        }
    }
}

impl Screen {
    /// The world's number for it, or none for the one you look through.
    pub fn id(&self) -> Option<DisplayId> {
        self.id
    }

    fn shown(&mut self) {
        self.flipping = None;
        match self.surface.frame_submitted() {
            Ok(Some(plain)) => self.plain = plain,
            Ok(None) => {}
            Err(error) => self.refuse(&error),
        }
    }

    /// Nobody will tell what became of the last picture.
    fn lost(&mut self) {
        self.shown();
        self.plain = false;
    }

    fn refuse(&mut self, error: &dyn std::fmt::Display) {
        let now = Instant::now();
        let refusal = self.refusal.get_or_insert(Refusal {
            since: now,
            last: now,
            count: 0,
        });
        refusal.last = now;
        refusal.count += 1;
        // Once is nothing, and often is all the same.
        if refusal.count.is_power_of_two() {
            let count = refusal.count;
            tracing::warn!("no picture on {} ({count} in a row): {error}", self.name);
        }
    }

    /// How long until it takes the next picture, if it does not now and nothing
    /// will tell.
    pub fn wait(&mut self) -> Option<Duration> {
        if let Some(since) = self.flipping {
            if since.elapsed() < LOST {
                return Some(LOST);
            }
            tracing::warn!("the last picture for {} got lost", self.name);
            self.lost();
        }
        let refusal = self.refusal.as_ref()?;
        let often = refusal.since.elapsed() < REFUSAL;
        let again = if often { AGAIN } else { SELDOM };
        let ago = refusal.last.elapsed();
        (ago < again).then(|| again - ago)
    }

    /// Whether the world has something new for it.
    pub fn wanted(&self, app: &App) -> bool {
        match self.id {
            None => app.wants_redraw(),
            Some(id) => self.blank || app.display_waits(id),
        }
    }

    /// Send what the world drew for it.
    pub fn present(&mut self, app: &mut App) -> Result<()> {
        match self.send(app) {
            Ok(()) => {
                self.flipping = Some(Instant::now());
                self.refusal = None;
                self.blank = false;
            }
            Err(error) => {
                self.refuse(&format!("{error:#}"));
                // What it would have shown is still to come.
                self.blank = true;
                if self.id.is_none() {
                    app.stale = true;
                    let since = self.refusal.as_ref().map(|refusal| refusal.since);
                    if since.is_some_and(|since| since.elapsed() >= REFUSAL) {
                        return Err(error.context("the screen takes no pictures"));
                    }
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
            frame.with_context(|gl| app.scene.present_from_top(gl, self.id))?;
            frame.finish()?
        };
        Ok(self.surface.queue_buffer(Some(done), None, app.plain)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn you_look_through_the_same_display_if_you_can() {
        let laptop = ("eDP-1", true);
        let (left, right) = (("DP-1", false), ("DP-2", false));
        for (displays, order, main) in [
            (vec![left, laptop], [None, None, None], Some(1)),
            (vec![left, right], [None, None, None], Some(0)),
            // It stays when another is plugged in, but goes back to the first.
            (
                vec![left, right],
                [None, Some("eDP-1"), Some("DP-2")],
                Some(1),
            ),
            (vec![left, laptop], [None, Some("DP-1"), None], Some(0)),
            (
                vec![left, right],
                [None, Some("DP-1"), Some("DP-2")],
                Some(0),
            ),
            // Unless you asked for one.
            (
                vec![laptop, right],
                [Some("DP-2"), Some("eDP-1"), None],
                Some(1),
            ),
            (vec![laptop], [Some("DP-2"), Some("eDP-1"), None], Some(0)),
            (vec![], [Some("DP-2"), Some("eDP-1"), None], None),
        ] {
            assert_eq!(leading(&displays, &order), main, "{displays:?} {order:?}");
        }
    }

    #[test]
    fn scales_can_be_for_one_display() {
        let scales = ["1.5", "DP-1=2"].map(|text| text.parse().unwrap());
        let wishes = Wishes {
            scales: scales.to_vec(),
            main: None,
        };
        assert_eq!(wishes.scale("DP-1"), Some(2.0));
        assert_eq!(wishes.scale("DP-2"), Some(1.5));
        assert_eq!(Wishes::default().scale("DP-2"), None);
        assert!("DP-1=".parse::<Scale>().is_err());
        assert!("90".parse::<Scale>().is_err());
    }
}
