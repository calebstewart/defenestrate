//! What the world knows of the computer it runs on: that it may be able to turn it
//! off or suspend it.
//!
//! Nothing here can do either. The world only has a [`Power`], and until somebody
//! gives it a [`Machine`] it pretends. The only one that means it is
//! `backend/tty/logind.rs`, which cannot be made without a session of our own.

use crate::app::App;
use anyhow::{Result, anyhow};
use smithay::reexports::calloop::{
    LoopHandle,
    channel::{self, Event},
};
use std::time::Duration;

/// How long the computer has to say whether it may.
pub const PATIENCE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deed {
    Off,
    Sleep,
}

/// Whether the computer may do that.
#[derive(Debug, Clone, PartialEq)]
pub enum Leave {
    Yes {
        /// Who else would mind, in a sentence.
        others: Option<String>,
        /// It may also do so by itself: it is on battery, and nothing asks it not to.
        unasked: bool,
    },
    /// Why not, in a sentence.
    No(String),
}

/// What to say if there is no answer, or nobody to ask.
pub fn nothing(deed: Deed) -> &'static str {
    match deed {
        Deed::Off => "Nothing here can turn the computer off",
        Deed::Sleep => "Nothing here can put the computer to sleep",
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum News {
    /// The answer to [`Machine::ask`].
    May(Deed, Leave),
    /// It will not, although it was told to.
    Refused(Deed, String),
    /// It is about to be suspended, by us or by anybody, and waits a moment for
    /// [`Machine::ready`].
    Sleeping,
    /// Somebody asked for the session to be locked.
    Lock,
    /// That is over. It may not have slept at all.
    Woken { slept: bool },
}

/// A computer. None of this waits: what comes of it arrives as [`News`].
pub trait Machine {
    fn ask(&self, deed: Deed);
    fn tell(&self, deed: Deed);
    /// We have done what there was to do before a suspend.
    fn ready(&self);
}

#[derive(Default)]
pub enum Power {
    #[default]
    Pretend,
    Given(Box<dyn Machine>),
}

impl Power {
    pub fn real(&self) -> bool {
        matches!(self, Power::Given(_))
    }

    pub fn ask(&self, deed: Deed) {
        if let Power::Given(machine) = self {
            machine.ask(deed);
        }
    }

    pub fn tell(&self, deed: Deed) {
        if let Power::Given(machine) = self {
            machine.tell(deed);
        }
    }

    pub fn ready(&self) {
        if let Power::Given(machine) = self {
            machine.ready();
        }
    }
}

impl App {
    /// From now on the world means it.
    pub fn empower(
        &mut self,
        events: &LoopHandle<'static, App>,
        machine: impl FnOnce(channel::Sender<News>) -> Result<Box<dyn Machine>>,
    ) -> Result<()> {
        let (news, inbox) = channel::channel();
        events
            .insert_source(inbox, |event, _, app| {
                if let Event::Msg(news) = event {
                    app.power_news(news);
                }
            })
            .map_err(|e| anyhow!("event loop: {}", e.error))?;
        self.power = Power::Given(machine(news)?);
        Ok(())
    }

    fn power_news(&mut self, news: News) {
        tracing::info!("the computer: {news:?}");
        self.stale = true;
        match news {
            News::May(Deed::Off, leave) => self.may_shut_down(leave),
            News::May(Deed::Sleep, leave) => self.may_suspend(leave),
            News::Refused(Deed::Off, why) => {
                self.still_on(&format!("The computer would not turn off. {why}"));
            }
            News::Refused(Deed::Sleep, why) => self.not_suspended(why),
            News::Sleeping => self.before_sleep(),
            News::Lock => self.lock_now(),
            News::Woken { slept } => self.after_sleep(slept),
        }
    }
}
