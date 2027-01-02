//! What the world knows of the computer's Wi-Fi: which networks there are, which one it
//! is on, and that something may change that.
//!
//! Nothing here can. It works like `timedate.rs`: until somebody gives the world a
//! [`Tuner`], the box on the mast says that it is out of order.

use crate::{app::App, guard::Secret};
use anyhow::{Result, anyhow};
use defenestrate_world::sky::{Heard, Net};
use smithay::reexports::calloop::{
    LoopHandle,
    channel::{self, Event},
};

/// Not `Debug`, as there may be a password in it.
pub enum Wish {
    /// Be on this one, rather than on any other. With a password that is new, and is kept
    /// only once it works.
    Join(Net, Option<Secret>),
    /// Be on none, and do not go back to one unasked.
    Leave,
    /// Turn the radio on or off.
    Radio(bool),
}

/// Why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    WrongPassword,
    /// It takes so many characters. Nobody tried.
    TooShort(usize),
    OutOfReach,
    /// It is there, and did not let us in. That may be the password, or how far away it is.
    Unmoved,
    /// It let us in, but gave us no address.
    NoAddress,
    /// Somebody would have to allow it, and did not.
    NotAllowed,
    /// The log has the reason.
    Other,
}

impl Why {
    /// What to say if `name` did not work out.
    pub fn words(self, name: &str) -> String {
        match self {
            Why::WrongPassword => format!("That is not the password of “{name}”"),
            Why::TooShort(least) => format!("It takes {least} characters or more"),
            Why::OutOfReach => format!("“{name}” is too far away now"),
            Why::Unmoved => {
                format!(
                    "“{name}” did not let you in. Is its password right, and are you near enough?"
                )
            }
            Why::NoAddress => format!("“{name}” let you in but gave you no address"),
            Why::NotAllowed => "You were not allowed to change the network".into(),
            Why::Other => format!("Could not connect to “{name}”. The log says why"),
        }
    }
}

/// Whether there is anything to hear with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Radio {
    On,
    Off,
    /// A key or a switch keeps it off.
    Blocked,
    /// There is none.
    Missing,
    /// NetworkManager is not there to ask.
    Silent,
    /// We are in a window on another desktop.
    #[default]
    Nested,
}

impl Radio {
    /// What is wrong with it, if anything.
    pub fn words(self) -> Option<&'static str> {
        Some(match self {
            Radio::On => return None,
            Radio::Off => "The radio is off. Click the lever to turn it on",
            Radio::Blocked => "A key or a switch on the computer keeps the radio off",
            Radio::Missing => "This computer has no Wi-Fi",
            Radio::Silent => "NetworkManager is not running",
            Radio::Nested => "Only a session of its own has the Wi-Fi",
        })
    }
}

/// How far it is with getting into a network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Knocking,
    /// It is in, and waits for an address.
    Waiting,
}

/// What the computer is on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Link {
    #[default]
    None,
    Joining(Net, Stage),
    On {
        net: Net,
        /// Where to sign in, if it wants that before it lets you any further.
        page: Option<String>,
    },
}

impl Link {
    pub fn net(&self) -> Option<&Net> {
        match self {
            Link::None => None,
            Link::Joining(net, _) | Link::On { net, .. } => Some(net),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Radio(Radio),
    /// All access points there are to hear, and every network that you have been on.
    Heard(Vec<Heard>, Vec<Net>),
    Link(Link),
    /// Nothing came of it. For a wrong password also if nobody gave one.
    Failed(Net, Why),
    /// It is on this one, but will not know its password the next time.
    Unsaved(Net),
    /// It did not do this.
    Refused(Deed, Why),
}

/// What you can wish for that is about no network of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deed {
    /// Leave the network it is on.
    Leave,
    /// Turn the radio on or off.
    Radio,
}

/// Who tunes the computer's radio. None of this waits: what comes of it arrives as
/// [`News`], and only that says how things are.
pub trait Tuner {
    /// Say all there is to know.
    fn look(&self);
    /// Listen for networks again.
    fn scan(&self);
    /// Whether you hold the antenna, and could be asked for a password.
    fn hold(&self, held: bool);
    fn ask(&self, wish: Wish);
}

impl App {
    /// From now on the antenna means it.
    pub fn tune(
        &mut self,
        events: &LoopHandle<'static, App>,
        tuner: impl FnOnce(channel::Sender<News>) -> Result<Box<dyn Tuner>>,
    ) -> Result<()> {
        let (news, inbox) = channel::channel();
        events
            .insert_source(inbox, |event, _, app| {
                if let Event::Msg(news) = event {
                    app.sky_news(news);
                }
            })
            .map_err(|e| anyhow!("event loop: {}", e.error))?;
        let tuner = tuner(news)?;
        tuner.look();
        self.mast.tuner = Some(tuner);
        Ok(())
    }
}
