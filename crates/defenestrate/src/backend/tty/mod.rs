//! Running as a session of its own, from a virtual terminal: we have the screens,
//! the keyboard and the mouse to ourselves.
//!
//! libseat hands us the devices and takes them away again when you switch to
//! another terminal. Whatever happens, Ctrl+Alt+F1 to F12 switch, and unless you are
//! locked out Ctrl+Alt+Backspace quits, as long as `run` goes round. If it does not, the
//! watchdog in `log.rs` ends the program.

#![expect(
    clippy::disallowed_methods,
    reason = "other programs and devices have real time"
)]

mod drm;
mod helper;
mod input;
mod logind;
mod network;
pub mod pam;
mod polkit;
mod prompter;
pub mod round;
pub mod screen;
mod timedate;
mod units;
pub mod userbus;

pub use screen::{Scale, Wishes};

use crate::{
    app::App,
    bus::with_us,
    clerk::{self, Office},
    guard::{Answer, Checker},
    log::Watchdog,
    power::{Machine, News},
    servers::{self, Watcher},
    ticks,
    timedate::{self as time, Keeper},
    tuner::{self, Tuner},
};
use anyhow::{Context, Result, bail};
use defenestrate_world::monitor::Monitor;
use drm::Drm;
use helper::Helper;
use logind::Logind;
use network::Network;
use pam::Pam;
use polkit::Polkit;
use prompter::Prompter;
use round::{Happening, Next, Round, Seat};
use rustix::time::{ClockId, clock_gettime};
use screen::Card;
use smithay::{
    backend::{
        drm::{DrmDeviceNotifier, DrmEvent},
        input::InputEvent,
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
        input::{Device, Libinput},
    },
};
use std::{
    cell::RefCell,
    process::{Command, Stdio},
    rc::Rc,
    time::Duration,
};
use timedate::Timedate;
use units::Units;
use userbus::{Broom, Claim};

/// How long our terminal may take to come to the screen. A login screen may only
/// just be making room for us.
const ARRIVAL: Duration = Duration::from_secs(5);

pub struct Host {
    // Fields drop in order: the devices have to go before the session, which goes with
    // what tells of its switches.
    round: Round<Drm, Console>,
    flips: Option<DrmDeviceNotifier>,
    switches: Option<LibSeatSessionNotifier>,
    watchdog: Watchdog,
    /// What asks for your password on behalf of polkit, if that is not us.
    agent: Option<Helper>,
}

/// The terminal we are on, and its input devices.
struct Console {
    touchpads: Vec<Device>,
    libinput: Libinput,
    session: LibSeatSession,
}

/// What the event loop collects for `run`, in order.
enum Heard {
    Input(InputEvent<LibinputInputBackend>),
    Other(Happening),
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
    let switches = wait_for(&session, switches)?;
    let (drm, flips, renderer) = Drm::open(&mut session)?;
    let card = Card::new(drm, wishes)?;
    let mut libinput = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    if libinput.udev_assign_seat(&seat).is_err() {
        bail!("no input devices on {seat}");
    }
    let console = Console {
        touchpads: Vec::new(),
        libinput,
        session,
    };
    let host = Host {
        round: Round::new(card, console, quit_after),
        flips: Some(flips),
        switches: Some(switches),
        watchdog,
        agent: None,
    };
    Ok((host, renderer))
}

/// Wait until our terminal is the one on the screen.
fn wait_for(
    session: &LibSeatSession,
    switches: LibSeatSessionNotifier,
) -> Result<LibSeatSessionNotifier> {
    if session.is_active() {
        return Ok(switches);
    }
    // The session only hears of it through an event loop. The world has none yet.
    let mut events: EventLoop<()> = EventLoop::try_new()?;
    let switches = Dispatcher::new(switches, |_, _, _: &mut ()| {});
    let token = events.handle().register_dispatcher(switches.clone())?;
    arrive(
        || session.is_active(),
        |left| Ok(events.dispatch(left, &mut ())?),
    )?;
    events.handle().remove(token);
    Ok(Dispatcher::into_source_inner(switches))
}

/// Listen until it is there, but not for good.
fn arrive(there: impl Fn() -> bool, mut listen: impl FnMut(Duration) -> Result<()>) -> Result<()> {
    if there() {
        return Ok(());
    }
    tracing::info!("waiting for the screens");
    let until = ticks::now() + ARRIVAL;
    while !there() {
        let left = until.saturating_duration_since(ticks::now());
        if left.is_zero() {
            bail!("this terminal is not the one on the screen");
        }
        listen(left)?;
    }
    Ok(())
}

/// How long the computer has been suspended since it started.
fn suspended() -> Duration {
    let read = |clock| Duration::try_from(clock_gettime(clock)).unwrap_or_default();
    // In this order the difference can only be too small by the time between.
    let running = read(ClockId::Monotonic);
    read(ClockId::Boottime).saturating_sub(running)
}

impl Seat for Console {
    fn switch_to(&mut self, terminal: i32) -> Result<()> {
        Ok(self.session.change_vt(terminal)?)
    }

    fn let_go(&mut self) {
        self.libinput.suspend();
    }

    fn take_back(&mut self) -> Result<()> {
        let back = self.libinput.resume();
        back.map_err(|()| anyhow::anyhow!("libinput does not resume"))
    }

    fn rest_while_typing(&mut self, on: bool) {
        for touchpad in &mut self.touchpads {
            input::rest_while_typing(touchpad, on);
        }
    }

    fn suspended(&self) -> Duration {
        suspended()
    }
}

impl Console {
    /// What an input device says, and whether it is one of the touchpads.
    fn hear(&mut self, event: InputEvent<LibinputInputBackend>) -> Option<Happening> {
        match event {
            InputEvent::DeviceAdded { mut device } => {
                let touchpad = input::welcome(&mut device);
                touchpad.then(|| {
                    self.touchpads.push(device);
                    Happening::Touchpad
                })
            }
            InputEvent::DeviceRemoved { device } => {
                self.touchpads.retain(|touchpad| *touchpad != device);
                None
            }
            event => input::translate(&event),
        }
    }
}

impl Host {
    /// The size and the monitor of the display you look through.
    pub fn view(&mut self) -> Option<((i32, i32), Monitor)> {
        self.round.view()
    }

    /// The computer itself, to turn off and to suspend. Only a session has it.
    pub fn machine(&self, news: channel::Sender<News>) -> Result<Box<dyn Machine>> {
        Ok(Box::new(Logind::new(&self.round.seat.session, news)?))
    }

    /// Who sets its time, and whether that comes from the network. Only a session has
    /// that, too.
    pub fn timekeeper(&self, news: channel::Sender<time::News>) -> Result<Box<dyn Keeper>> {
        Ok(Box::new(Timedate::new(&self.round.seat.session, news)?))
    }

    /// Who tunes its radio. Only a session has that, too.
    pub fn tuner(&self, news: channel::Sender<tuner::News>) -> Result<Box<dyn Tuner>> {
        Ok(Box::new(Network::new(&self.round.seat.session, news)?))
    }

    /// What systemd runs for the computer, and on your bus for you. Only a session may look.
    pub fn units(
        &self,
        yours: Option<String>,
        news: channel::Sender<servers::News>,
    ) -> Result<Box<dyn Watcher>> {
        Ok(Box::new(Units::new(&self.round.seat.session, yours, news)?))
    }

    /// Who has slips for you to sign when polkit wants your password. Only a session does:
    /// a desktop around us has somebody of its own.
    pub fn office(&self, news: channel::Sender<clerk::News>) -> Result<Box<dyn Office>> {
        Ok(Box::new(Polkit::new(&self.round.seat.session, news)?))
    }

    /// Who asks for the keyring's passwords and those of keys, on `bus`, which is yours.
    pub fn prompter(
        &self,
        bus: String,
        news: channel::Sender<clerk::News>,
    ) -> Result<Box<dyn Office>> {
        Ok(Box::new(Prompter::new(
            &self.round.seat.session,
            bus,
            news,
        )?))
    }

    /// Run another program for that instead.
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
        Claim::new(&self.round.seat.session, broom)
    }

    /// Somebody who knows your password. Only a session has that, too.
    pub fn checker(&self, answers: channel::Sender<Answer>) -> Result<Box<dyn Checker>> {
        Ok(Box::new(Pam::new(&self.round.seat.session, answers)?))
    }

    /// Have the event loop collect everything there is to know.
    fn listen(
        &mut self,
        events: &EventLoop<'static, App>,
        happened: &Rc<RefCell<Vec<Heard>>>,
    ) -> Result<Vec<RegistrationToken>> {
        let failed = |error: String| anyhow::anyhow!("event loop: {error}");
        let handle = events.handle();
        let tell = |happened: &Rc<RefCell<Vec<Heard>>>| {
            let happened = happened.clone();
            move |happening| happened.borrow_mut().push(happening)
        };
        let mut tokens = Vec::new();
        if let Some(flips) = self.flips.take() {
            let tell = tell(happened);
            let token = handle.insert_source(flips, move |event, _, _| match event {
                DrmEvent::VBlank(crtc) => tell(Heard::Other(Happening::Shown(crtc.into()))),
                DrmEvent::Error(error) => tracing::warn!("graphics card: {error}"),
            });
            tokens.push(token.map_err(|e| failed(e.to_string()))?);
        }
        let plugs =
            UdevBackend::new(self.round.seat.session.seat()).context("watching for displays")?;
        let plugged = tell(happened);
        let token = handle.insert_source(plugs, move |event, _, _| {
            if let UdevEvent::Changed { .. } = event {
                plugged(Heard::Other(Happening::Plugged));
            }
        });
        tokens.push(token.map_err(|e| failed(e.to_string()))?);
        let input = LibinputInputBackend::new(self.round.seat.libinput.clone());
        let heard = tell(happened);
        let token = handle.insert_source(input, move |event, _, _| heard(Heard::Input(event)));
        tokens.push(token.map_err(|e| failed(e.to_string()))?);
        // Last, as closing the session takes all devices with it.
        if let Some(switches) = self.switches.take() {
            let tell = tell(happened);
            let token = handle.insert_source(switches, move |event, _, _| {
                let active = matches!(event, SessionEvent::ActivateSession);
                tell(Heard::Other(Happening::Active(active)));
            });
            tokens.push(token.map_err(|e| failed(e.to_string()))?);
        }
        Ok(tokens)
    }

    fn go_round(
        &mut self,
        events: &mut EventLoop<'static, App>,
        happened: &Rc<RefCell<Vec<Heard>>>,
        app: &mut App,
    ) -> Result<()> {
        loop {
            self.watchdog.fed();
            let heard: Vec<Heard> = happened.borrow_mut().drain(..).collect();
            let news = heard.into_iter().filter_map(|heard| match heard {
                Heard::Input(event) => self.round.seat.hear(event),
                Heard::Other(happening) => Some(happening),
            });
            let news = news.collect();
            let Next::Nap(nap) = self.round.turn(news, app)? else {
                return Ok(());
            };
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A login screen may still be making room for us. Nobody else waits that long.
    #[test]
    fn it_waits_for_its_terminal_but_not_for_good() {
        ticks::stop();
        for (comes_after, arrives) in [(0, true), (1, true), (4, true), (60, false)] {
            let began = ticks::now();
            let waited = Cell::new(Duration::ZERO);
            let there = || ticks::since(began) >= Duration::from_secs(comes_after);
            let result = arrive(there, |left| {
                // Something else may happen first.
                let step = left.min(Duration::from_millis(700));
                waited.set(waited.get() + step);
                ticks::pass(step);
                Ok(())
            });
            assert_eq!(result.is_ok(), arrives, "{comes_after} s");
            assert!(waited.get() <= ARRIVAL);
            if let Err(error) = result {
                assert!(error.to_string().contains("not the one on the screen"));
                assert_eq!(waited.get(), ARRIVAL);
            }
        }
    }
}
