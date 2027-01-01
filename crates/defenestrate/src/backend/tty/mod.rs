//! Running as a session of its own, from a virtual terminal: we have the screens,
//! the keyboard and the mouse to ourselves.
//!
//! libseat hands us the devices and takes them away again when you switch to
//! another terminal. Whatever happens, Ctrl+Alt+F1 to F12 switch, and unless you are
//! locked out Ctrl+Alt+Backspace quits, as long as `run` goes round. If it does not, the
//! watchdog in `log.rs` ends the program.

#![expect(clippy::disallowed_methods, reason = "a session has real time")]

mod helper;
mod input;
mod logind;
pub mod pam;
mod screen;
mod timedate;
pub mod userbus;

pub use screen::{Scale, Wishes};

use super::Event;
use crate::{
    app::App,
    bus::with_us,
    guard::{Answer, Checker},
    log::Watchdog,
    power::{Machine, News},
    timedate::{self as time, Keeper},
};
use anyhow::{Context, Result, bail};
use defenestrate_world::monitor::Monitor;
use helper::Helper;
use input::{Act, Keys};
use logind::Logind;
use pam::Pam;
use rustix::time::{ClockId, clock_gettime};
use screen::Card;
use smithay::{
    backend::{
        drm::{DrmDeviceNotifier, DrmEvent},
        input::{InputEvent, Switch, SwitchState, SwitchToggleEvent},
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::glow::GlowRenderer,
        session::{
            Event as SessionEvent, Session,
            libseat::{LibSeatSession, LibSeatSessionNotifier},
        },
        udev::{UdevBackend, UdevEvent},
    },
    reexports::{
        calloop::{Dispatcher, EventLoop, RegistrationToken, channel},
        drm::control::crtc,
        input::{Device, Libinput},
    },
};
use std::{
    cell::RefCell,
    process::{Command, Stdio},
    rc::Rc,
    time::{Duration, Instant},
};
use timedate::Timedate;
use userbus::{Broom, Claim};

/// A clock that jumps by more than this against another has seen a suspend.
const SLEPT: Duration = Duration::from_secs(1);
/// How long our terminal may take to come to the screen. A login screen may only
/// just be making room for us.
const ARRIVAL: Duration = Duration::from_secs(5);

pub struct Host {
    // Fields drop in order: the devices have to go before the session.
    card: Card,
    flips: Option<DrmDeviceNotifier>,
    libinput: Libinput,
    session: LibSeatSession,
    switches: Option<LibSeatSessionNotifier>,
    watchdog: Watchdog,
    /// When to quit by itself, for a first try.
    until: Option<Instant>,
    /// What asks for your password on behalf of polkit.
    agent: Option<Helper>,
}

/// What the event loop collects for `run`, in order.
enum Happening {
    Input(InputEvent<LibinputInputBackend>),
    /// The session has the devices, or has not.
    Active(bool),
    /// A picture is on a screen.
    Shown(crtc::Handle),
    /// A display was plugged in or out, perhaps.
    Plugged,
}

pub fn open(
    watchdog: Watchdog,
    wishes: Wishes,
    quit_after: Option<Duration>,
) -> Result<(Host, GlowRenderer)> {
    let (mut session, switches) = LibSeatSession::new()
        .context("taking the seat; run this from a virtual terminal you logged in on")?;
    let seat = session.seat();
    tracing::info!("seat {seat}");
    let switches = arrive(&session, switches)?;
    let (card, flips, renderer) = Card::open(&mut session, wishes)?;
    let mut libinput = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    if libinput.udev_assign_seat(&seat).is_err() {
        bail!("no input devices on {seat}");
    }
    let host = Host {
        card,
        flips: Some(flips),
        libinput,
        session,
        switches: Some(switches),
        watchdog,
        until: quit_after.map(|after| Instant::now() + after),
        agent: None,
    };
    Ok((host, renderer))
}

/// Wait until our terminal is the one on the screen.
fn arrive(
    session: &LibSeatSession,
    switches: LibSeatSessionNotifier,
) -> Result<LibSeatSessionNotifier> {
    if session.is_active() {
        return Ok(switches);
    }
    tracing::info!("waiting for the screens");
    // The session only hears of it through an event loop. The world has none yet.
    let mut events: EventLoop<()> = EventLoop::try_new()?;
    let switches = Dispatcher::new(switches, |_, _, _: &mut ()| {});
    let token = events.handle().register_dispatcher(switches.clone())?;
    let until = Instant::now() + ARRIVAL;
    while !session.is_active() {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            bail!("this terminal is not the one on the screen");
        }
        events.dispatch(left, &mut ())?;
    }
    events.handle().remove(token);
    Ok(Dispatcher::into_source_inner(switches))
}

/// How long the computer has been suspended since it started.
fn suspended() -> Duration {
    let read = |clock| Duration::try_from(clock_gettime(clock)).unwrap_or_default();
    // In this order the difference can only be too small by the time between.
    let running = read(ClockId::Monotonic);
    read(ClockId::Boottime).saturating_sub(running)
}

impl Host {
    /// The size and the monitor of the display you look through.
    pub fn view(&mut self) -> Option<((i32, i32), Monitor)> {
        let main = self.card.main()?;
        Some((main.size, main.monitor))
    }

    /// The computer itself, to turn off and to suspend. Only a session has it.
    pub fn machine(&self, news: channel::Sender<News>) -> Result<Box<dyn Machine>> {
        Ok(Box::new(Logind::new(&self.session, news)?))
    }

    /// Who sets its time, and whether that comes from the network. Only a session has
    /// that, too.
    pub fn timekeeper(&self, news: channel::Sender<time::News>) -> Result<Box<dyn Keeper>> {
        Ok(Box::new(Timedate::new(&self.session, news)?))
    }

    /// Run what asks for your password when polkit wants it. Only a session does: a
    /// desktop around us has one of its own.
    pub fn ask_with(&mut self, words: Vec<String>, app: &App) -> Result<()> {
        let mut first = Command::new(words.first().context("the agent has no name")?);
        first.args(&words[1..]);
        app.set_up(&mut first);
        let surroundings: Vec<_> = first
            .get_envs()
            .map(|(name, value)| (name.to_owned(), value.map(ToOwned::to_owned)))
            .collect();
        self.agent = Some(Helper::start("the polkit agent", move || {
            let mut command = Command::new(&words[0]);
            command.args(&words[1..]).stdin(Stdio::null());
            for (name, value) in &surroundings {
                match value {
                    Some(value) => command.env(name, value),
                    None => command.env_remove(name),
                };
            }
            with_us(&mut command);
            command
        })?);
        Ok(())
    }

    /// Your own bus for the apps in here. Only a session may have it.
    pub fn claim(&self, broom: Broom) -> Claim {
        Claim::new(&self.session, broom)
    }

    /// Somebody who knows your password. Only a session has that, too.
    pub fn checker(&self, answers: channel::Sender<Answer>) -> Result<Box<dyn Checker>> {
        Ok(Box::new(Pam::new(&self.session, answers)?))
    }

    /// Have the event loop collect everything there is to know.
    fn listen(
        &mut self,
        events: &EventLoop<'static, App>,
        happened: &Rc<RefCell<Vec<Happening>>>,
    ) -> Result<Vec<RegistrationToken>> {
        let failed = |error: String| anyhow::anyhow!("event loop: {error}");
        let handle = events.handle();
        let tell = |happened: &Rc<RefCell<Vec<Happening>>>| {
            let happened = happened.clone();
            move |happening| happened.borrow_mut().push(happening)
        };
        let mut tokens = Vec::new();
        if let Some(flips) = self.flips.take() {
            let tell = tell(happened);
            let token = handle.insert_source(flips, move |event, _, _| match event {
                DrmEvent::VBlank(crtc) => tell(Happening::Shown(crtc)),
                DrmEvent::Error(error) => tracing::warn!("graphics card: {error}"),
            });
            tokens.push(token.map_err(|e| failed(e.to_string()))?);
        }
        let plugs = UdevBackend::new(self.session.seat()).context("watching for displays")?;
        let plugged = tell(happened);
        let token = handle.insert_source(plugs, move |event, _, _| {
            if let UdevEvent::Changed { .. } = event {
                plugged(Happening::Plugged);
            }
        });
        tokens.push(token.map_err(|e| failed(e.to_string()))?);
        let input = LibinputInputBackend::new(self.libinput.clone());
        let heard = tell(happened);
        let token = handle.insert_source(input, move |event, _, _| heard(Happening::Input(event)));
        tokens.push(token.map_err(|e| failed(e.to_string()))?);
        // Last, as closing the session takes all devices with it.
        if let Some(switches) = self.switches.take() {
            let tell = tell(happened);
            let token = handle.insert_source(switches, move |event, _, _| {
                tell(Happening::Active(matches!(
                    event,
                    SessionEvent::ActivateSession
                )));
            });
            tokens.push(token.map_err(|e| failed(e.to_string()))?);
        }
        Ok(tokens)
    }

    fn go_round(
        &mut self,
        events: &mut EventLoop<'static, App>,
        happened: &Rc<RefCell<Vec<Happening>>>,
        app: &mut App,
    ) -> Result<()> {
        let mut keys = Keys::default();
        let mut touchpads: Vec<Device> = Vec::new();
        let mut resting = None;
        let mut active = true;
        let mut slept = suspended();
        // Whether to look which displays there are.
        let mut look = true;
        loop {
            self.watchdog.fed();
            let news: Vec<Happening> = happened.borrow_mut().drain(..).collect();
            for happening in news {
                match happening {
                    Happening::Input(InputEvent::DeviceAdded { mut device }) => {
                        if input::welcome(&mut device) {
                            touchpads.push(device);
                            resting = None;
                        }
                    }
                    Happening::Input(InputEvent::DeviceRemoved { device }) => {
                        touchpads.retain(|touchpad| *touchpad != device);
                    }
                    Happening::Input(InputEvent::SwitchToggle { event }) => {
                        if SwitchToggleEvent::switch(&event) == Some(Switch::Lid) {
                            self.card.shut = SwitchToggleEvent::state(&event) == SwitchState::On;
                            tracing::info!(shut = self.card.shut, "the lid moved");
                            look = true;
                        }
                    }
                    Happening::Input(event) => match keys.act(&event, app.locked()) {
                        Some(Act::Quit) => {
                            tracing::info!("asked to quit at once");
                            return Ok(());
                        }
                        Some(Act::Switch(number)) => {
                            tracing::info!("switching to terminal {number}");
                            if let Err(error) = self.session.change_vt(number) {
                                tracing::warn!(
                                    "no terminal {number}, or no polkit to allow it: {error}"
                                );
                            }
                        }
                        Some(Act::Event(event)) if active => app.input(event),
                        Some(Act::Event(_)) | None => {}
                    },
                    Happening::Active(false) => {
                        tracing::info!("somebody else has the screens");
                        active = false;
                        self.libinput.suspend();
                        self.card.pause();
                        keys.let_go();
                        app.input(Event::Lost);
                    }
                    Happening::Active(true) => {
                        tracing::info!("the screens are ours again");
                        active = true;
                        if self.libinput.resume().is_err() {
                            // Without it nobody could get out any more.
                            bail!("the input devices did not come back");
                        }
                        self.card.resume();
                        look = true;
                    }
                    Happening::Shown(crtc) => self.card.shown(crtc),
                    Happening::Plugged => look = true,
                }
            }
            // Ending the session would open a real lock, if it was started from a terminal.
            if self.until.is_some_and(|until| Instant::now() >= until) && !app.locked() {
                tracing::info!("the time is up");
                return Ok(());
            }
            let now = suspended();
            if now > slept + SLEPT {
                tracing::info!("the computer slept for {:?}", now - slept);
                look = true;
                // In case logind did not say so before.
                app.has_slept();
            }
            slept = now;
            if active && std::mem::take(&mut app.doze.shaken) {
                // It got as far as the graphics card, perhaps, but not to where the
                // clocks stop.
                self.card.reset();
                look = true;
            }
            if active
                && std::mem::take(&mut look)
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
            app.attend(active);
            app.doze();
            if app.doze.leaving() {
                // On another terminal there is nothing of ours to see.
                let dark = !active || self.card.dark(app.doze.darkened());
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
            if resting != Some(typing) {
                for touchpad in &mut touchpads {
                    input::rest_while_typing(touchpad, typing);
                }
                resting = Some(typing);
            }

            let mut nap = Duration::from_millis(if app.settling() { 50 } else { 500 });
            for screen in self.card.screens().filter(|_| active) {
                if screen.wait().is_none() && screen.wanted(app) {
                    match screen.id() {
                        None => {
                            app.draw()?;
                            if app.quit {
                                return Ok(());
                            }
                            screen.present(app)?;
                            app.frame_done();
                        }
                        Some(id) => {
                            app.draw_display(id)?;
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
            app.flush();
            events.dispatch(nap, app)?;
        }
    }
}

/// `host` drops before `events`, which has the session.
pub fn run(mut events: EventLoop<'static, App>, mut host: Host, app: &mut App) -> Result<()> {
    let happened = Rc::default();
    let tokens = host.listen(&events, &happened)?;
    let result = host.go_round(&mut events, &happened, app);
    tracing::info!("giving the screens back");
    // The card first, which puts back what was on the screens before us.
    drop(host);
    for token in tokens {
        events.handle().remove(token);
    }
    result
}
