//! What is on which screen: the displays as they come and go, and the pictures on their
//! way there. The card itself is in `drm.rs`, and tests have one that only pretends.

#![warn(clippy::disallowed_methods)]

use crate::{app::App, displays::DisplayId, ticks};
use anyhow::{Context, Result};
use defenestrate_world::monitor::{Monitor, likely_scale};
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

/// What we ask of a graphics card. It decides nothing.
pub trait Gpu {
    type Mode: Copy + PartialEq;
    type Surface: Surface;

    /// Every display that is plugged in, in the order of its sockets.
    fn plugged_in(&self) -> Result<Vec<Plugged<Self::Mode>>>;
    /// Get a display ready for pictures, with something that drives none of the others.
    /// Gives what that is, too.
    fn light(
        &mut self,
        display: &Plugged<Self::Mode>,
        used: &[u32],
    ) -> Result<(u32, Self::Surface)>;
    /// Somebody else has it now.
    fn pause(&mut self);
    /// It is ours again.
    fn activate(&mut self) -> Result<()>;
    /// Set it up again, whatever state it is in.
    fn reset(&mut self) -> Result<()>;
}

/// Where the pictures for one display go.
pub trait Surface {
    /// Have the world draw what you look through, or else another display.
    fn draw(&self, app: &mut App, id: Option<DisplayId>) -> Result<()> {
        match id {
            None => app.draw(),
            Some(id) => app.draw_display(id),
        }
    }

    /// Send what the world drew, along with whether that is plain.
    fn queue(
        &mut self,
        app: &mut App,
        id: Option<DisplayId>,
        size: (i32, i32),
        plain: bool,
    ) -> Result<()>;
    /// The last one is on the screen, or nobody will tell. Gives whether it is plain, if
    /// there was one on its way.
    fn submitted(&mut self) -> Result<Option<bool>>;
    /// Turn the display off.
    fn clear(&mut self) -> Result<()>;
}

/// A display that is plugged in, and how to show something on it.
pub struct Plugged<Mode> {
    /// The socket.
    pub connector: u32,
    pub name: String,
    /// Whether it is part of the computer.
    pub built_in: bool,
    pub mode: Mode,
    /// What that means in pixels, and how often a second.
    pub size: (i32, i32),
    pub rate: u32,
    pub millimetres: (u32, u32),
}

pub struct Card<G: Gpu> {
    // Fields drop in order: the screens have to go before their card.
    /// In the order of the card's sockets.
    screens: Vec<Screen<G>>,
    pub gpu: G,
    wishes: Wishes,
    /// The display you first looked through. You do again when it is back.
    first: Option<String>,
    /// Whether the laptop is shut, so that nobody sees its own display.
    pub shut: bool,
}

/// A display with our pictures on it.
pub struct Screen<G: Gpu> {
    name: String,
    connector: u32,
    mode: G::Mode,
    built_in: bool,
    /// Which of the world's displays it is. None for the one you look through.
    id: Option<DisplayId>,
    surface: G::Surface,
    /// What drives it.
    crtc: u32,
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

impl<G: Gpu> Card<G> {
    /// Light up every display.
    pub fn new(gpu: G, wishes: Wishes) -> Result<Card<G>> {
        let mut card = Card {
            screens: Vec::new(),
            gpu,
            wishes,
            first: None,
            shut: false,
        };
        card.look()?;
        let main = card.leading(None).context("no display is connected")?;
        card.first = Some(card.screens[main].name.clone());
        // It has to be known which one that is before there is a world.
        card.screens.swap(0, main);
        Ok(card)
    }

    /// The one you look through, if any display is left. Until `arrange` has been
    /// called that is the first.
    pub fn main(&mut self) -> Option<&mut Screen<G>> {
        self.screens.iter_mut().find(|screen| screen.id.is_none())
    }

    pub fn screens(&mut self) -> impl Iterator<Item = &mut Screen<G>> {
        self.screens.iter_mut()
    }

    /// Which to look through, if that was this one until now.
    fn leading(&self, now: Option<&str>) -> Option<usize> {
        let displays = self.screens.iter().map(|s| (s.name.as_str(), s.built_in));
        let displays: Vec<_> = displays.collect();
        leading(
            &displays,
            &[self.wishes.main.as_deref(), self.first.as_deref(), now],
        )
    }

    /// See which displays there are. Gives those that went.
    fn look(&mut self) -> Result<Vec<Screen<G>>> {
        let mut found = self.gpu.plugged_in()?;
        if self.shut && found.iter().any(|found| !found.built_in) {
            found.retain(|found| !found.built_in);
        }
        let still = |screen: &Screen<G>| {
            let same =
                |f: &Plugged<G::Mode>| f.connector == screen.connector && f.mode == screen.mode;
            found.iter().any(same)
        };
        let (stay, gone) = self.screens.drain(..).partition(still);
        self.screens = stay;
        let handles: Vec<_> = found.iter().map(|found| found.connector).collect();
        for found in found {
            if self.screens.iter().any(|s| s.connector == found.connector) {
                continue;
            }
            match self.light(&found) {
                Ok(screen) => self.screens.push(screen),
                Err(error) => tracing::warn!("nothing on {}: {error:#}", found.name),
            }
        }
        let place = |screen: &Screen<G>| handles.iter().position(|h| *h == screen.connector);
        self.screens.sort_by_key(place);
        Ok(gone)
    }

    /// Follow displays that came or went.
    pub fn arrange(&mut self, app: &mut App) -> Result<()> {
        // Those that are new have no number yet either.
        let now = self.main().map(|screen| screen.name.clone());
        let gone = self.look()?;
        for screen in gone {
            tracing::info!("{} is gone", screen.name);
            if let Some(id) = screen.id {
                app.unplug(id);
            }
        }
        let main = self.leading(now.as_deref());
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

    fn light(&mut self, found: &Plugged<G::Mode>) -> Result<Screen<G>> {
        let Plugged {
            name,
            size,
            millimetres,
            ..
        } = found;
        let likely = likely_scale(*size, *millimetres, found.built_in);
        let monitor = Monitor::new(*size, self.wishes.scale(name).unwrap_or(likely));
        tracing::info!(
            "showing {}x{} at {} Hz on {name}, {millimetres:?} mm, scale {} ({likely} is \
             likely), windows {}",
            size.0,
            size.1,
            found.rate,
            monitor.scale,
            monitor.window(),
        );
        let used: Vec<u32> = self.screens.iter().map(|screen| screen.crtc).collect();
        let (crtc, surface) = self.gpu.light(found, &used)?;
        Ok(Screen {
            name: name.clone(),
            connector: found.connector,
            mode: found.mode,
            built_in: found.built_in,
            id: None,
            surface,
            crtc,
            monitor,
            size: *size,
            flipping: None,
            refusal: None,
            blank: true,
            plain: false,
        })
    }

    /// A picture has made it to a screen.
    pub fn shown(&mut self, crtc: u32) {
        if let Some(screen) = self.screens.iter_mut().find(|s| s.crtc == crtc) {
            screen.shown();
        }
    }

    /// Whether every screen has a picture on it with nothing of the inside. The one
    /// you look through may have an older one of those until the world has `drawn`.
    pub fn dark(&mut self, drawn: bool) -> bool {
        // One with a picture on its way may be about to show it.
        let dark = |screen: &Screen<G>| screen.plain && screen.flipping.is_none();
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
            if let Err(error) = screen.surface.clear() {
                tracing::warn!("nor did it do that: {error}");
            }
            screen.blank = true;
        }
    }

    /// Somebody else has the screens now.
    pub fn pause(&mut self) {
        self.gpu.pause();
    }

    /// They are ours again, in whatever state they were left.
    pub fn resume(&mut self) {
        if let Err(error) = self.gpu.activate() {
            tracing::warn!("taking the screens back: {error}");
        }
        self.afresh();
    }

    /// They were ours all along, but something else may have changed them.
    pub fn reset(&mut self) {
        if let Err(error) = self.gpu.reset() {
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

impl<G: Gpu> Screen<G> {
    /// The world's number for it, or none for the one you look through.
    pub fn id(&self) -> Option<DisplayId> {
        self.id
    }

    fn shown(&mut self) {
        self.flipping = None;
        match self.surface.submitted() {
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
        let now = ticks::now();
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
            if ticks::since(since) < LOST {
                return Some(LOST);
            }
            tracing::warn!("the last picture for {} got lost", self.name);
            self.lost();
        }
        let refusal = self.refusal.as_ref()?;
        let often = ticks::since(refusal.since) < REFUSAL;
        let again = if often { AGAIN } else { SELDOM };
        let ago = ticks::since(refusal.last);
        (ago < again).then(|| again - ago)
    }

    /// Whether the world has something new for it.
    pub fn wanted(&self, app: &App) -> bool {
        match self.id {
            None => app.wants_redraw(),
            Some(id) => self.blank || app.display_waits(id),
        }
    }

    /// Have the world draw for it.
    pub fn draw(&self, app: &mut App) -> Result<()> {
        self.surface.draw(app, self.id)
    }

    /// Send what the world drew for it.
    pub fn present(&mut self, app: &mut App) -> Result<()> {
        match self.surface.queue(app, self.id, self.size, app.plain) {
            Ok(()) => {
                self.flipping = Some(ticks::now());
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
                    if since.is_some_and(|since| ticks::since(since) >= REFUSAL) {
                        return Err(error.context("the screen takes no pictures"));
                    }
                }
            }
        }
        Ok(())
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
