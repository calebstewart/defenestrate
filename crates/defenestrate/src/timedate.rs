//! What the world knows of the computer's time: that it may be able to move it, and that
//! something may get it from the network.
//!
//! Nothing here can do either. It works like `power.rs`: until somebody gives the world a
//! [`Keeper`], every wish fails. The only one that means it is `backend/tty/timedate.rs`,
//! which cannot be made without a session of our own.

use crate::app::App;
use anyhow::{Result, anyhow};
use jiff::SignedDuration;
use smithay::reexports::calloop::{
    LoopHandle,
    channel::{self, Event},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    /// Move the time by this much. Not to a moment, as somebody may have to type a
    /// password first.
    Move(SignedDuration),
    /// Get it from the network, or no longer.
    Sync(bool),
}

/// Why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The password was wrong, or nobody gave one. There is no telling which.
    NotAllowed,
    /// It takes a password, and no program is there to ask for it.
    NobodyAsks,
    /// It gets its time from the network.
    Synced,
    /// That is longer ago than it takes.
    TooEarly,
    /// It has nothing that could.
    Nothing,
    /// We are in a window on another desktop.
    Nested,
    /// The log has the reason.
    Other,
}

impl Why {
    /// In a sentence.
    pub fn words(self, wish: Wish) -> &'static str {
        let moves = matches!(wish, Wish::Move(_));
        match (self, wish) {
            (Why::NotAllowed, Wish::Move(_)) => "You were not allowed to set the time",
            (Why::NotAllowed, Wish::Sync(false)) => "You were not allowed to unplug network time",
            (Why::NotAllowed, Wish::Sync(true)) => "You were not allowed to plug in network time",
            (Why::NobodyAsks, _) if moves => {
                "Nothing here can ask for your password, so the time stays"
            }
            (Why::NobodyAsks, _) => "Nothing here can ask for your password, so the plug stays",
            (Why::Synced, _) => "Network time is on. Pull the plug first",
            (Why::TooEarly, _) => "The computer will not go back that far",
            (Why::Nothing, _) if moves => "Nothing here can set the computer's time",
            (Why::Nothing, _) => "The computer has no network time",
            (Why::Nested, _) => "Only a session of its own can set the time",
            (Why::Other, _) if moves => "The computer would not set its time",
            (Why::Other, Wish::Sync(false)) => "Network time would not stop",
            (Why::Other, _) => "Network time would not start",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum News {
    /// Whether it gets its time from the network, if it could.
    Synced(Option<bool>),
    /// It did so. It may not `last` until after the next start.
    Done {
        wish: Wish,
        lasts: bool,
    },
    Failed(Wish, Why),
}

/// Who keeps the computer's time. None of this waits: what comes of it arrives as [`News`].
pub trait Keeper {
    /// See whether it gets its time from the network.
    fn look(&self);
    /// This may take as long as somebody needs to type a password.
    fn ask(&self, wish: Wish);
}

impl App {
    /// From now on the clock on the wall means it.
    pub fn keep_time(
        &mut self,
        events: &LoopHandle<'static, App>,
        keeper: impl FnOnce(channel::Sender<News>) -> Result<Box<dyn Keeper>>,
    ) -> Result<()> {
        let (news, inbox) = channel::channel();
        events
            .insert_source(inbox, |event, _, app| {
                if let Event::Msg(news) = event {
                    app.time_news(news);
                }
            })
            .map_err(|e| anyhow!("event loop: {}", e.error))?;
        let keeper = keeper(news)?;
        keeper.look();
        self.ladder.keeper = Some(keeper);
        Ok(())
    }
}
