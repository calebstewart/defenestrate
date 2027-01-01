//! What a session does each time `run` goes round: with the keys that always work, with
//! displays and terminals that come and go, and with the pictures. It only knows the
//! devices by what it may ask of them, so tests can play them.
//!
//! It is given nothing that could turn off the computer, set its time, use your bus or
//! check your password. That takes the seat of a real terminal: see `Host`.

#![warn(clippy::disallowed_methods)]

use super::{
    input::{Act, Keys},
    screen::{Card, Gpu},
};
use crate::{app::App, backend::Event, ticks};
use anyhow::{Context, Result};
use defenestrate_world::monitor::Monitor;
use std::time::{Duration, Instant};

/// A clock that jumps by more than this against another has seen a suspend.
const SLEPT: Duration = Duration::from_secs(1);

/// What the devices have to say, in order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Happening {
    Key {
        code: u32,
        pressed: bool,
    },
    /// Any other input, for the world.
    Touched(Event),
    /// There is another touchpad.
    Touchpad,
    Lid {
        shut: bool,
    },
    /// The session has the devices, or has not.
    Active(bool),
    /// What drives this screen has put a picture on it.
    Shown(u32),
    /// A display was plugged in or out, perhaps.
    Plugged,
}

/// What we ask of the terminal and its input devices.
pub trait Seat {
    fn switch_to(&mut self, terminal: i32) -> Result<()>;
    /// Somebody else has the devices now.
    fn let_go(&mut self);
    fn take_back(&mut self) -> Result<()>;
    /// Whether touchpads rest while you type.
    fn rest_while_typing(&mut self, on: bool);
    /// How long the computer has been suspended since it started.
    fn suspended(&self) -> Duration;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Next {
    Quit,
    /// Go round again once something happens, or after this.
    Nap(Duration),
}

pub struct Round<G: Gpu, S: Seat> {
    // Fields drop in order: the card goes before the seat.
    pub card: Card<G>,
    pub seat: S,
    keys: Keys,
    /// What the touchpads were last told.
    resting: Option<bool>,
    active: bool,
    slept: Duration,
    /// Whether to look which displays there are.
    look: bool,
    /// When to quit by itself, for a first try.
    until: Option<Instant>,
}

impl<G: Gpu, S: Seat> Round<G, S> {
    pub fn new(card: Card<G>, seat: S, quit_after: Option<Duration>) -> Round<G, S> {
        Round {
            card,
            keys: Keys::default(),
            resting: None,
            active: true,
            slept: seat.suspended(),
            look: true,
            until: quit_after.map(|after| ticks::now() + after),
            seat,
        }
    }

    /// The size and the monitor of the display you look through.
    pub fn view(&mut self) -> Option<((i32, i32), Monitor)> {
        let main = self.card.main()?;
        Some((main.size, main.monitor))
    }

    pub fn turn(&mut self, news: Vec<Happening>, app: &mut App) -> Result<Next> {
        for happening in news {
            if self.hear(happening, app)? == Some(Next::Quit) {
                return Ok(Next::Quit);
            }
        }
        // Ending the session would open a real lock, if it was started from a terminal.
        if self.until.is_some_and(|until| ticks::now() >= until) && !app.locked() {
            tracing::info!("the time is up");
            return Ok(Next::Quit);
        }
        let now = self.seat.suspended();
        if now > self.slept + SLEPT {
            tracing::info!("the computer slept for {:?}", now - self.slept);
            self.look = true;
            // In case logind did not say so before.
            app.has_slept();
        }
        self.slept = now;
        if self.active && std::mem::take(&mut app.doze.shaken) {
            // It got as far as the graphics card, perhaps, but not to where the
            // clocks stop.
            self.card.reset();
            self.look = true;
        }
        if self.active
            && std::mem::take(&mut self.look)
            && let Err(error) = self.card.arrange(app)
        {
            // Perhaps we are just losing them to another terminal.
            tracing::warn!("looking for displays: {error:#}");
        }

        let view = self.view();
        if let Some((size, _)) = view {
            app.resize(size);
        }
        app.settle(view.map(|(_, monitor)| monitor));
        app.attend(self.active);
        app.doze();
        if app.doze.leaving() {
            // On another terminal there is nothing of ours to see.
            let dark = !self.active || self.card.dark(app.doze.darkened());
            if !dark && app.doze.overdue() {
                self.card.switch_off();
            }
            if dark || app.doze.overdue() {
                app.gone_dark();
            }
        }
        // There is no desktop to give it to.
        app.free_mouse = false;
        let typing = app.focus.on().is_some();
        if self.resting != Some(typing) {
            self.seat.rest_while_typing(typing);
            self.resting = Some(typing);
        }
        self.show(app)
    }

    fn hear(&mut self, happening: Happening, app: &mut App) -> Result<Option<Next>> {
        match happening {
            Happening::Touchpad => self.resting = None,
            Happening::Lid { shut } => {
                self.card.shut = shut;
                tracing::info!(shut, "the lid moved");
                self.look = true;
            }
            Happening::Key { code, pressed } => match self.keys.key(code, pressed, app.locked()) {
                Some(Act::Quit) => {
                    tracing::info!("asked to quit at once");
                    return Ok(Some(Next::Quit));
                }
                Some(Act::Switch(number)) => {
                    tracing::info!("switching to terminal {number}");
                    if let Err(error) = self.seat.switch_to(number) {
                        tracing::warn!("no terminal {number}, or no polkit to allow it: {error}");
                    }
                }
                Some(Act::Event(event)) if self.active => app.input(event),
                Some(Act::Event(_)) | None => {}
            },
            Happening::Touched(event) if self.active => app.input(event),
            Happening::Touched(_) => {}
            Happening::Active(false) => {
                tracing::info!("somebody else has the screens");
                self.active = false;
                self.seat.let_go();
                self.card.pause();
                self.keys.let_go();
                app.input(Event::Lost);
            }
            Happening::Active(true) => {
                tracing::info!("the screens are ours again");
                self.active = true;
                // Without it nobody could get out any more.
                let back = self.seat.take_back();
                back.context("the input devices did not come back")?;
                self.card.resume();
                self.look = true;
            }
            Happening::Shown(crtc) => self.card.shown(crtc),
            Happening::Plugged => self.look = true,
        }
        Ok(None)
    }

    /// Draw for every screen that is ready.
    fn show(&mut self, app: &mut App) -> Result<Next> {
        let mut nap = Duration::from_millis(if app.settling() { 50 } else { 500 });
        for screen in self.card.screens().filter(|_| self.active) {
            if screen.wait().is_none() && screen.wanted(app) {
                screen.draw(app)?;
                match screen.id() {
                    None => {
                        if app.quit {
                            return Ok(Next::Quit);
                        }
                        screen.present(app)?;
                        app.frame_done();
                    }
                    Some(id) => {
                        screen.present(app)?;
                        app.display_done(id);
                    }
                }
            }
            if screen.wanted(app) {
                // The screen says when it is ready, or nobody does.
                nap = nap.min(screen.wait().unwrap_or_default());
            }
        }
        Ok(Next::Nap(nap))
    }
}
