//! What the computer runs, as systemd has it: units, what kind each is, how it is doing and
//! what light that is.
//!
//! Nothing here knows where they come from.

/// Whose systemd it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    /// The computer's.
    System,
    /// Yours.
    Yours,
}

impl Side {
    pub const ALL: [Side; 2] = [Side::System, Side::Yours];
}

/// In the order they stand in the racks: those you use most come first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Service,
    Timer,
    Socket,
    Path,
    Target,
    Mount,
    Automount,
    Swap,
    Scope,
    Slice,
    Device,
}

impl Kind {
    pub const ALL: [Kind; 11] = [
        Kind::Service,
        Kind::Timer,
        Kind::Socket,
        Kind::Path,
        Kind::Target,
        Kind::Mount,
        Kind::Automount,
        Kind::Swap,
        Kind::Scope,
        Kind::Slice,
        Kind::Device,
    ];

    /// What its units' names end in, after the dot.
    pub fn suffix(self) -> &'static str {
        match self {
            Kind::Service => "service",
            Kind::Timer => "timer",
            Kind::Socket => "socket",
            Kind::Path => "path",
            Kind::Target => "target",
            Kind::Mount => "mount",
            Kind::Automount => "automount",
            Kind::Swap => "swap",
            Kind::Scope => "scope",
            Kind::Slice => "slice",
            Kind::Device => "device",
        }
    }

    /// Of a unit with this name.
    pub fn of(name: &str) -> Option<Kind> {
        let (_, suffix) = name.rsplit_once('.')?;
        Kind::ALL.into_iter().find(|kind| kind.suffix() == suffix)
    }

    /// What is written on the strip that they start with.
    pub fn title(self) -> &'static str {
        match self {
            Kind::Service => "SERVICES",
            Kind::Timer => "TIMERS",
            Kind::Socket => "SOCKETS",
            Kind::Path => "PATHS",
            Kind::Target => "TARGETS",
            Kind::Mount => "MOUNTS",
            Kind::Automount => "AUTOMOUNTS",
            Kind::Swap => "SWAP",
            Kind::Scope => "SCOPES",
            Kind::Slice => "SLICES",
            Kind::Device => "DEVICES",
        }
    }

    /// How many rack units high its servers are.
    pub fn high(self) -> u8 {
        match self {
            Kind::Service | Kind::Mount => 2,
            _ => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    /// A program of its own runs.
    Running,
    /// It is active, but nothing runs: a job that ended well, a mounted disk, a socket.
    There,
    Off,
    /// On its way to another of these.
    Changing,
    Failed,
    /// Only other units are made from it.
    Template,
    /// Nobody can start it.
    Masked,
}

/// What its light does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Light {
    Dark,
    Flashing,
    Green,
    Orange,
    Red,
}

/// How long each of the four steps of a flash takes, in milliseconds.
pub const STEP: u64 = 250;

/// Which step of their flash the lights are at, this long after some moment.
pub fn step(millis: u64) -> u64 {
    millis / STEP
}

impl State {
    /// `None` if it has no light at all.
    pub fn light(self) -> Option<Light> {
        match self {
            State::Running => Some(Light::Flashing),
            State::There => Some(Light::Green),
            State::Off => Some(Light::Dark),
            State::Changing => Some(Light::Orange),
            State::Failed => Some(Light::Red),
            State::Template | State::Masked => None,
        }
    }

    /// In a few words, for a unit of this kind.
    pub fn words(self, kind: Kind) -> &'static str {
        match (self, kind) {
            (State::Running, _) => "Running",
            (State::There, Kind::Service) => "Done: it ended well",
            (State::There, Kind::Timer) => "Waiting for its time",
            (State::There, Kind::Socket) => "Listening",
            (State::There, Kind::Path) => "Watching",
            (State::There, Kind::Target) => "Reached",
            (State::There, Kind::Mount) => "Mounted",
            (State::There, Kind::Automount) => "Waiting to mount",
            (State::There, Kind::Device) => "Plugged in",
            (State::There, Kind::Swap | Kind::Scope | Kind::Slice) => "In use",
            (State::Off, _) => "Off",
            (State::Changing, _) => "Changing",
            (State::Failed, _) => "Failed",
            (State::Template, _) => "A template: others are made from it",
            (State::Masked, _) => "Masked: it cannot be started",
        }
    }
}

/// Which one it is. The computer and you may each have one by the same name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitId {
    pub side: Side,
    /// In full, such as `cups.service`.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Unit {
    pub id: UnitId,
    pub kind: Kind,
    pub state: State,
    /// What a device is, as its name says little.
    pub about: Option<String>,
}

impl Unit {
    /// `None` if there are no units of that kind.
    pub fn new(side: Side, name: impl Into<String>, state: State) -> Option<Unit> {
        let name = name.into();
        let kind = Kind::of(&name)?;
        Some(Unit {
            id: UnitId { side, name },
            kind,
            state,
            about: None,
        })
    }

    /// What its label says. The strip above has its kind.
    pub fn label(&self) -> &str {
        let name = self.id.name.rsplit_once('.').map_or("", |(name, _)| name);
        self.about.as_deref().unwrap_or(name)
    }

    /// How many rack units high it is.
    pub fn high(&self) -> u8 {
        match self.state {
            State::Template => 1,
            _ => self.kind.high(),
        }
    }

    /// Which of the four groups its light flashes with.
    fn group(&self) -> u64 {
        self.id.name.bytes().fold(7u64, |all, byte| {
            (all.wrapping_mul(31) + u64::from(byte)) % 65_521
        }) % 4
    }

    /// Whether its light is on at this step. They flash once a second.
    pub fn lit(&self, step: u64) -> bool {
        match self.state.light() {
            None | Some(Light::Dark) => false,
            Some(Light::Flashing) => (step + self.group()) % 4 != 3,
            Some(_) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(name: &str, state: State) -> Unit {
        Unit::new(Side::System, name, state).unwrap()
    }

    #[test]
    fn its_name_says_what_kind_it_is() {
        for kind in Kind::ALL {
            let name = format!("a.b@c.{}", kind.suffix());
            assert_eq!(Kind::of(&name), Some(kind));
            assert_eq!(unit(&name, State::Off).label(), "a.b@c");
        }
        for odd in ["", "cups", "cups.snapshot", "service"] {
            assert_eq!(Kind::of(odd), None, "{odd}");
        }
        let root = unit("-.mount", State::There);
        assert_eq!((root.label(), root.high()), ("-", 2));
    }

    #[test]
    fn only_what_runs_flashes() {
        for state in [
            State::Running,
            State::There,
            State::Off,
            State::Changing,
            State::Failed,
            State::Template,
            State::Masked,
        ] {
            let unit = unit("cups.service", state);
            let on = (0..4).filter(|step| unit.lit(*step)).count();
            let expected = match state {
                State::Running => 3,
                State::There | State::Changing | State::Failed => 4,
                _ => 0,
            };
            assert_eq!(on, expected, "{state:?}");
        }
    }

    #[test]
    fn they_take_turns() {
        let all: Vec<_> = (0..40)
            .map(|i| unit(&format!("worker{i}.service"), State::Running))
            .collect();
        for step in 0..4 {
            let dark = all.iter().filter(|unit| !unit.lit(step)).count();
            assert!((3..=20).contains(&dark), "{dark} at {step}");
        }
    }
}
