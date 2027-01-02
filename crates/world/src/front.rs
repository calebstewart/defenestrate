//! The front of a server from near by: where its display and its buttons are, what those would
//! do, and what it has to say. Fronts are measured in millimetres, from their top left.
//!
//! Nothing here switches anything, nor knows who does.

use crate::{
    clerk::{plain, wrap},
    hall::{FRONT, UNIT},
    room::Area,
    units::{Kind, State, Unit},
};
use glam::{Vec2, vec2};

/// How wide a front is, and how high one of its rack units.
pub const WIDE: f32 = FRONT * 1000.0;
pub const HIGH: f32 = UNIT * 1000.0;

/// How many letters fit on a line of the display.
const COLUMNS: usize = 28;
/// As much as anybody gets to say about a unit.
const LONGEST: usize = 200;

/// How much of the view a front takes up once you are there.
const SHARE: Vec2 = vec2(0.68, 0.5);

/// A round button: its middle, and its radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Round {
    pub at: Vec2,
    pub radius: f32,
}

impl Round {
    fn holds(self, at: Vec2, margin: f32) -> bool {
        self.at.distance(at) <= self.radius + margin
    }
}

/// Where everything is on a front.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub lamp: Vec2,
    /// The label.
    pub tape: Area,
    /// The display, and how many lines it shows.
    pub glass: Area,
    pub lines: usize,
    /// The middles of the two that go through the lines.
    pub earlier: Vec2,
    pub later: Vec2,
    pub power: Round,
    pub again: Round,
    /// The button that shows its log on the rack's console.
    pub log: Area,
    /// What a cover hides.
    pub cover: Area,
}

impl Layout {
    /// Of a front so many rack units high.
    pub fn of(high: u8) -> Layout {
        let area = |x: f32, y: f32, w: f32, h: f32| Area {
            from: vec2(x, y),
            to: vec2(x + w, y + h),
        };
        let round = |x, y, radius| Round {
            at: vec2(x, y),
            radius,
        };
        if high > 1 {
            Layout {
                lamp: vec2(27.0, 18.0),
                tape: area(40.0, 7.0, 262.0, 24.0),
                glass: area(312.0, 9.0, 106.0, 56.0),
                lines: 5,
                earlier: vec2(426.0, 16.0),
                later: vec2(426.0, 57.0),
                power: round(450.0, 27.0, 11.0),
                again: round(450.0, 64.0, 7.0),
                log: area(312.0, 70.5, 40.0, 13.0),
                cover: area(437.0, 3.0, 26.0, 2.0 * HIGH - 6.0),
            }
        } else {
            Layout {
                lamp: vec2(27.0, 15.0),
                tape: area(40.0, 7.0, 140.0, 22.0),
                glass: area(312.0, 5.0, 106.0, 34.0),
                lines: 3,
                earlier: vec2(426.0, 8.0),
                later: vec2(426.0, 21.0),
                power: round(448.0, 14.0, 8.0),
                again: round(448.0, 34.0, 5.5),
                log: area(420.0, 29.5, 13.0, 12.0),
                cover: area(436.0, 2.0, 24.0, HIGH - 4.0),
            }
        }
    }

    /// What is at this place, if its cover is on or not.
    pub fn at(&self, at: Vec2, covered: bool) -> Option<Part> {
        if covered && self.cover.holds(at, Vec2::ZERO) {
            return Some(Part::Cover);
        }
        if self.power.holds(at, 2.0) {
            return Some(Part::Power);
        }
        if self.again.holds(at, 2.0) {
            return Some(Part::Again);
        }
        if self.log.holds(at, Vec2::splat(-1.0)) {
            return Some(Part::Log);
        }
        let near = |middle: Vec2| (at - middle).abs().cmple(Vec2::splat(6.0)).all();
        if near(self.earlier) {
            return Some(Part::Earlier);
        }
        near(self.later).then_some(Part::Later)
    }
}

/// How many pixels of a view this large a front takes up that is so high.
pub fn pixels(high: u8, view: Vec2) -> Vec2 {
    let size = vec2(WIDE, HIGH * f32::from(high));
    let scale = (view * SHARE / size).min_element();
    (size * scale).round()
}

/// What you can click on a front.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Power,
    Again,
    Cover,
    Earlier,
    Later,
    /// Shows its log.
    Log,
}

/// What you can have done to a unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Act {
    Start,
    Stop,
    Restart,
}

/// What is in the place of a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Does(Act),
    /// It is there, but for later.
    Dull,
    /// A plate without one: nobody can do that from here.
    Plate,
}

/// What would go with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ends {
    /// What you see here, and your apps.
    Session,
    /// What your files are on, or this program.
    Files,
    /// All of it, if it fails: the computer then goes off.
    Computer,
    /// Nobody could tell.
    Unknown,
}

/// What there is between you and its buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Guard {
    #[default]
    Free,
    /// A cover to lift first.
    Covered(Ends),
    /// Not from here: it turns off the computer, puts it to sleep, or ends everything.
    Sealed,
}

/// When something runs without your doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Starts {
    WithComputer,
    WhenYouLogIn,
    ByItself,
}

/// What somebody knows about a unit who has looked closely.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Details {
    pub about: String,
    /// What else it is called.
    pub also: Vec<String>,
    /// Since when it has been on, as on a clock or a calendar.
    pub since: Option<String>,
    /// Why it failed.
    pub failed: Option<Why>,
    /// In bytes.
    pub memory: Option<u64>,
    pub process: Option<u32>,
    pub starts: Option<Starts>,
    /// Other units that start it.
    pub started_by: Vec<String>,
    pub file: Option<String>,
    pub can_start: bool,
    pub can_stop: bool,
    /// What its large button would do to others.
    pub guard: Guard,
    /// How many others would come or go with it.
    pub along: usize,
    /// It is only made up.
    pub made_up: bool,
}

impl Default for Details {
    fn default() -> Details {
        Details {
            about: String::new(),
            also: Vec::new(),
            since: None,
            failed: None,
            memory: None,
            process: None,
            starts: None,
            started_by: Vec::new(),
            file: None,
            can_start: true,
            can_stop: true,
            guard: Guard::Free,
            along: 0,
            made_up: false,
        }
    }
}

/// Whether it may have a log. Nothing runs for a device, nor for what others are made from.
pub fn writes(unit: &Unit) -> bool {
    unit.kind != Kind::Device && unit.state != State::Template
}

/// Whether the large button turns it off.
pub fn is_on(state: State) -> bool {
    matches!(state, State::Running | State::There | State::Changing)
}

/// The large button and the small one. Without details they are what its kind has.
pub fn buttons(kind: Kind, state: State, details: Option<&Details>) -> [Button; 2] {
    let none = [Button::Plate; 2];
    let (can_start, can_stop) = details.map_or((true, true), |d| (d.can_start, d.can_stop));
    if kind == Kind::Device
        || matches!(state, State::Template | State::Masked)
        || details.is_some_and(|d| d.guard == Guard::Sealed)
    {
        return none;
    }
    let on = is_on(state);
    // Only whoever made these can make them again.
    let starts = can_start && !matches!(kind, Kind::Scope | Kind::Slice);
    let power = match on {
        true if can_stop => Button::Does(Act::Stop),
        false if starts => Button::Does(Act::Start),
        _ => Button::Plate,
    };
    let restarts = matches!(
        kind,
        Kind::Service | Kind::Socket | Kind::Timer | Kind::Path
    );
    let again = if !restarts || !can_start || !can_stop {
        Button::Plate
    } else if on {
        Button::Does(Act::Restart)
    } else {
        Button::Dull
    };
    [power, again]
}

/// What a cover is there for, if it has one.
pub fn cover(buttons: [Button; 2], details: Option<&Details>) -> Option<Ends> {
    let does = buttons
        .iter()
        .any(|button| matches!(button, Button::Does(_)));
    match details?.guard {
        Guard::Covered(ends) if does => Some(ends),
        _ => None,
    }
}

/// Why something was not done, or how it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Why {
    /// The password was wrong, or nobody gave one. There is no telling which.
    NotAllowed,
    /// It takes a password, and no program is there to ask for it.
    NobodyAsks,
    /// Nobody answered, before it was asked for anything.
    Silent,
    /// The connection went while it was at it.
    Lost,
    /// It has a cover that you did not lift, as something has changed.
    Covered(Ends),
    Sealed,
    /// There is no such unit any more.
    Gone,
    /// Its program ended with this error.
    Program(i32),
    Crashed,
    /// It did not say in time that it is there.
    TooSlow,
    /// Too many times in a row.
    TooOften,
    /// Something it needs failed.
    Needs,
    /// It was not the time or the place for it, as its file says.
    Conditions,
    /// Somebody wanted something else of it meanwhile.
    Overtaken,
    /// The log has the reason.
    Other,
}

/// How it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// It is off, but was asked to for too long.
    Killed,
    /// It is off, until one of these starts it again.
    ComesBack(Vec<String>),
    Failed(Why),
}

/// What a unit is called in a sentence. Services need not say that they are one.
fn short(unit: &Unit) -> &str {
    match unit.kind {
        Kind::Service | Kind::Device => unit.label(),
        _ => &unit.id.name,
    }
}

impl Why {
    /// What a program that has failed has done, after "it failed:".
    fn of_program(self) -> Option<String> {
        Some(match self {
            Why::Program(error) => format!("its program ended with error {error}"),
            Why::Crashed => "its program crashed".into(),
            Why::TooSlow => "it took too long".into(),
            Why::TooOften => "it was started too often".into(),
            _ => return None,
        })
    }
}

/// What to say of it, in a sentence or two.
pub fn words(unit: &Unit, act: Act, outcome: &Outcome) -> String {
    let name = short(unit);
    let verb = match act {
        Act::Start => "start",
        Act::Stop => "stop",
        Act::Restart => "restart",
    };
    let why = match outcome {
        Outcome::Done => {
            return match act {
                Act::Start => format!("{name} has started"),
                Act::Stop => format!("{name} is off"),
                Act::Restart => format!("{name} has started again"),
            };
        }
        Outcome::Killed => return format!("{name} took too long to stop, so systemd ended it"),
        Outcome::ComesBack(others) => {
            let when = match others.first().and_then(|other| Kind::of(other)) {
                Some(Kind::Timer) => "when it is time",
                Some(Kind::Path) => "when its files change",
                _ => "when somebody calls",
            };
            let others = some(others);
            let starts = if others.contains(" and ") {
                "start"
            } else {
                "starts"
            };
            return format!("{name} is off, but {others} {starts} it again {when}");
        }
        Outcome::Failed(why) => *why,
    };
    match why {
        Why::NotAllowed => format!("You were not allowed to {verb} {name}"),
        Why::NobodyAsks => {
            let rest = match act {
                Act::Start => "stays off",
                Act::Stop | Act::Restart => "goes on",
            };
            format!("Nothing here can ask for your password, so {name} {rest}")
        }
        Why::Silent => "systemd does not answer. Nothing has changed".into(),
        Why::Lost => "systemd does not answer. Nobody knows what became of it".into(),
        Why::Covered(_) => {
            format!("Something hangs on {name} now. It has a cover, so nothing was done")
        }
        Why::Sealed => format!("{name} cannot be switched from here"),
        Why::Gone => format!("There is no {name} any more"),
        Why::Needs => format!("{name} did not {verb}, as something it needs failed"),
        Why::Conditions => format!("{name} did not {verb}: its file says that it is not to, now"),
        Why::Overtaken => format!("{name} did not {verb}: somebody wanted something else of it"),
        Why::Program(_) | Why::Crashed | Why::TooSlow | Why::TooOften => {
            let how = why.of_program().unwrap_or_default();
            format!("{name} did not {verb}: {how}")
        }
        Why::Other => format!("{name} did not {verb}. Its log may say why"),
    }
}

/// Some of them by name, and how many more.
fn some(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [one, other] => format!("{one} and {other}"),
        [one, rest @ ..] => format!("{one} and {} others", rest.len()),
    }
}

/// What lifting a cover would bring about, as the display says it then.
pub fn warning(ends: Ends) -> [&'static str; 2] {
    let first = match ends {
        Ends::Session => "Your session hangs on this. It would end, with your apps",
        Ends::Files => "Your files or this program are on it. They would go",
        Ends::Computer => "If this fails, the computer may go down with it",
        Ends::Unknown => "Nobody knows what hangs on this. Maybe your session",
    };
    [first, "Press again, or step back"]
}

/// What a click on this would do.
pub fn hint(unit: &Unit, part: Part, details: Option<&Details>) -> Option<String> {
    let name = &unit.id.name;
    let [power, again] = buttons(unit.kind, unit.state, details);
    let button = match part {
        Part::Earlier => return Some("Earlier lines".into()),
        Part::Later => return Some("More lines".into()),
        Part::Log => {
            let says = format!("Show the log of {name} on this rack's console");
            return writes(unit).then_some(says);
        }
        Part::Cover => {
            return Some(match cover([power, again], details)? {
                Ends::Session => format!("Lift the cover. {name} holds up your session"),
                Ends::Files => format!("Lift the cover. {name} holds your files"),
                Ends::Computer => format!("Lift the cover. If {name} fails, the computer goes off"),
                Ends::Unknown => format!("Lift the cover. Nobody knows what hangs on {name}"),
            });
        }
        Part::Power => power,
        Part::Again => again,
    };
    let act = match button {
        Button::Does(act) => act,
        Button::Dull => return Some(format!("{name} is off")),
        Button::Plate => {
            let sealed = details.is_some_and(|d| d.guard == Guard::Sealed);
            return Some(match unit.state {
                _ if sealed => format!("{name} cannot be switched from here"),
                State::Masked => format!("{name} is masked. It cannot be started"),
                _ if unit.kind == Kind::Device => "Unplug it to switch it off".into(),
                _ if part == Part::Again => format!("{name} cannot be restarted"),
                state if is_on(state) => format!("{name} cannot be stopped by hand"),
                _ => format!("{name} cannot be started by hand"),
            });
        }
    };
    let verb = match (act, unit.kind) {
        (Act::Restart, _) => "Restart",
        (Act::Start, Kind::Mount) => "Mount",
        (Act::Stop, Kind::Mount) => "Unmount",
        (Act::Start, Kind::Swap) => "Use",
        (Act::Stop, Kind::Swap) => "Stop using",
        (Act::Start, _) => "Power on",
        (Act::Stop, _) => "Power off",
    };
    Some(match details.map_or(0, |d| d.along) {
        0 => format!("{verb} {name}"),
        1 => format!("{verb} {name}, and 1 other with it"),
        more => format!("{verb} {name}, and {more} others with it"),
    })
}

/// Everything that the display has to say, as it breaks into lines. `asked` is what somebody
/// is at now.
pub fn lines(unit: &Unit, details: Option<&Details>, asked: Option<Act>) -> Vec<String> {
    let state = unit.state.words(unit.kind);
    let mut all = vec![match details.and_then(|d| d.since.as_ref()) {
        Some(since) if is_on(unit.state) && unit.state != State::Changing => {
            format!("{state} since {since}")
        }
        _ => state.to_owned(),
    }];
    all.extend(asked.map(|act| {
        let what = match act {
            Act::Start => "Asked to start",
            Act::Stop => "Asked to stop",
            Act::Restart => "Asked to restart",
        };
        what.to_owned()
    }));
    if let Some(d) = details {
        if d.made_up {
            all.push("Demonstration".into());
        }
        if let Some(how) = d.failed.and_then(Why::of_program)
            && unit.state == State::Failed
        {
            all.push(format!("Failed: {how}"));
        }
        if d.about != unit.id.name {
            all.push(d.about.clone());
        }
        let uses = match (d.memory, d.process) {
            (Some(bytes), Some(process)) => format!("{}, process {process}", size(bytes)),
            (Some(bytes), None) => size(bytes),
            (None, Some(process)) => format!("Process {process}"),
            (None, None) => String::new(),
        };
        all.push(uses);
        all.extend(d.starts.map(|starts| {
            let when = match starts {
                Starts::WithComputer => "Starts with the computer",
                Starts::WhenYouLogIn => "Starts when you log in",
                Starts::ByItself => "Starts only if asked to",
            };
            when.to_owned()
        }));
        if !d.started_by.is_empty() {
            all.push(format!("Started by {}", some(&d.started_by)));
        }
        match d.guard {
            Guard::Sealed => all.push("Cannot be switched from here".into()),
            Guard::Covered(Ends::Session) => all.push("Your session hangs on this".into()),
            Guard::Covered(Ends::Files) => all.push("Your files or this program are on it".into()),
            Guard::Covered(Ends::Computer) => all.push("If it fails, all ends".into()),
            Guard::Covered(Ends::Unknown) | Guard::Free => {}
        }
        if !d.also.is_empty() {
            all.push(format!("Also called {}", d.also.join(", ")));
        }
        all.extend(d.file.clone());
    }
    if unit.kind == Kind::Device {
        all.push("Unplug it to switch it off".into());
    }
    broken(all.iter().map(String::as_str))
}

/// Into lines that fit on the display.
pub fn broken<'a>(all: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let all = all.into_iter().map(|line| plain(line, LONGEST));
    all.flat_map(|line| wrap(&line, COLUMNS)).collect()
}

fn size(bytes: u64) -> String {
    const MB: u64 = 1 << 20;
    match bytes {
        _ if bytes >= 1 << 30 => format!("{:.1} GB", bytes as f64 / (1 << 30) as f64),
        _ if bytes >= MB => format!("{} MB", bytes / MB),
        _ => "Less than 1 MB".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::Side;

    fn unit(name: &str, state: State) -> Unit {
        Unit::new(Side::System, name, state).unwrap()
    }

    /// Nothing is on top of anything else, or past the edge.
    #[test]
    fn everything_has_its_place() {
        for high in [1, 2] {
            let all = Layout::of(high);
            let round = |r: Round| Area {
                from: r.at - r.radius,
                to: r.at + r.radius,
            };
            let small = |at: Vec2| Area {
                from: at - 5.0,
                to: at + 5.0,
            };
            let areas = [
                all.tape,
                all.glass,
                small(all.earlier),
                small(all.later),
                round(all.power),
                round(all.again),
                all.log,
            ];
            let plate = Area {
                from: vec2(15.0, 0.0),
                to: vec2(WIDE - 15.0, HIGH * f32::from(high)),
            };
            for (i, a) in areas.iter().enumerate() {
                assert!(plate.holds(a.from, Vec2::ZERO) && plate.holds(a.to, Vec2::ZERO));
                for b in &areas[i + 1..] {
                    let apart = a.to.cmple(b.from).any() || b.to.cmple(a.from).any();
                    assert!(apart, "{a:?} {b:?}");
                }
            }
            for button in [round(all.power), round(all.again)] {
                let under = all.cover.holds(button.from, Vec2::ZERO)
                    && all.cover.holds(button.to, Vec2::ZERO);
                assert!(under, "{button:?}");
            }
            assert_eq!(all.at(all.power.at, false), Some(Part::Power));
            assert_eq!(all.at(all.again.at, false), Some(Part::Again));
            assert_eq!(all.at(all.power.at, true), Some(Part::Cover));
            assert_eq!(all.at(all.again.at, true), Some(Part::Cover));
            assert_eq!(all.at(all.earlier, true), Some(Part::Earlier));
            assert_eq!(all.at(all.later, true), Some(Part::Later));
            assert_eq!(all.at(all.log.middle(), true), Some(Part::Log));
            assert_eq!(all.at(all.glass.middle(), false), None);
        }
    }

    #[test]
    fn it_fits_in_any_view() {
        for view in [
            vec2(1920.0, 1080.0),
            vec2(3440.0, 1000.0),
            vec2(1080.0, 1920.0),
        ] {
            for high in [1, 2] {
                let size = pixels(high, view);
                assert!(size.cmple(view * SHARE + 1.0).all(), "{size} in {view}");
            }
        }
        assert!((1250.0..1350.0).contains(&pixels(2, vec2(1920.0, 1080.0)).x));
    }

    #[test]
    fn each_kind_has_its_buttons() {
        use Button::{Does, Dull, Plate};
        let of = |name, state| buttons(Kind::of(name).unwrap(), state, None);
        let both = [Does(Act::Stop), Does(Act::Restart)];
        for name in ["a.service", "a.socket", "a.timer", "a.path"] {
            assert_eq!(of(name, State::There), both, "{name}");
            assert_eq!(of(name, State::Off), [Does(Act::Start), Dull], "{name}");
            assert_eq!(of(name, State::Failed), [Does(Act::Start), Dull], "{name}");
        }
        for name in ["a.mount", "a.automount", "a.swap", "a.target"] {
            assert_eq!(of(name, State::There), [Does(Act::Stop), Plate], "{name}");
            assert_eq!(of(name, State::Off), [Does(Act::Start), Plate], "{name}");
        }
        for name in ["a.scope", "a.slice"] {
            assert_eq!(of(name, State::There), [Does(Act::Stop), Plate], "{name}");
            assert_eq!(of(name, State::Off), [Plate, Plate], "{name}");
        }
        assert_eq!(of("a.device", State::There), [Plate, Plate]);
        assert_eq!(of("a@.service", State::Template), [Plate, Plate]);
        assert_eq!(of("a.service", State::Masked), [Plate, Plate]);
        // Or it would hang there for good.
        assert_eq!(of("a.service", State::Changing), both);
    }

    #[test]
    fn systemd_has_the_last_word_on_what_can_be_switched() {
        use Button::{Does, Plate};
        let of = |state, details: &Details| buttons(Kind::Service, state, Some(details));
        let mut details = Details {
            can_stop: false,
            ..Details::default()
        };
        assert_eq!(of(State::Running, &details), [Plate, Plate]);
        assert_eq!(of(State::Off, &details), [Does(Act::Start), Plate]);
        details = Details {
            guard: Guard::Sealed,
            ..Details::default()
        };
        assert_eq!(of(State::Off, &details), [Plate, Plate]);
        assert_eq!(cover(of(State::Off, &details), Some(&details)), None);
        details.guard = Guard::Covered(Ends::Files);
        let there = of(State::Running, &details);
        assert_eq!(cover(there, Some(&details)), Some(Ends::Files));
        // There is nothing under it.
        assert_eq!(cover([Plate; 2], Some(&details)), None);
        assert_eq!(cover(there, None), None);
    }

    #[test]
    fn it_says_what_a_button_would_do() {
        let says = |name, state, part, details: Option<&Details>| {
            hint(&unit(name, state), part, details).unwrap()
        };
        let cups = "cups.service";
        assert_eq!(
            says(cups, State::Running, Part::Power, None),
            "Power off cups.service"
        );
        assert_eq!(
            says(cups, State::Running, Part::Again, None),
            "Restart cups.service"
        );
        assert_eq!(
            says(cups, State::Off, Part::Again, None),
            "cups.service is off"
        );
        assert_eq!(
            says("home.mount", State::There, Part::Power, None),
            "Unmount home.mount"
        );
        let many = Details {
            along: 12,
            ..Details::default()
        };
        assert_eq!(
            says("a.slice", State::There, Part::Power, Some(&many)),
            "Power off a.slice, and 12 others with it"
        );
        let sealed = Details {
            guard: Guard::Sealed,
            ..Details::default()
        };
        let off = says("poweroff.target", State::Off, Part::Power, Some(&sealed));
        assert!(off.contains("cannot be switched"), "{off}");
    }

    #[test]
    fn it_says_how_it_ended() {
        let cups = unit("cups.service", State::Off);
        let says = |act, outcome| words(&cups, act, &outcome);
        for (act, outcome, expected) in [
            (Act::Stop, Outcome::Done, "cups is off"),
            (
                Act::Stop,
                Outcome::Failed(Why::NotAllowed),
                "You were not allowed to stop cups",
            ),
            (
                Act::Stop,
                Outcome::Failed(Why::NobodyAsks),
                "Nothing here can ask for your password, so cups goes on",
            ),
            (
                Act::Start,
                Outcome::Failed(Why::Program(1)),
                "cups did not start: its program ended with error 1",
            ),
            (
                Act::Start,
                Outcome::Failed(Why::Needs),
                "cups did not start, as something it needs failed",
            ),
            (
                Act::Stop,
                Outcome::Killed,
                "cups took too long to stop, so systemd ended it",
            ),
            (
                Act::Stop,
                Outcome::ComesBack(vec!["cups.socket".into()]),
                "cups is off, but cups.socket starts it again when somebody calls",
            ),
            (
                Act::Stop,
                Outcome::ComesBack(vec!["cups.path".into(), "cups.socket".into()]),
                "cups is off, but cups.path and cups.socket start it again when its files change",
            ),
        ] {
            assert_eq!(says(act, outcome), expected);
        }
        // Two of them may share the rest of their name.
        let socket = unit("cups.socket", State::Off);
        assert_eq!(
            words(&socket, Act::Stop, &Outcome::Done),
            "cups.socket is off"
        );
    }

    /// On the smallest display, too.
    #[test]
    fn a_warning_fits_on_the_display() {
        for ends in [Ends::Session, Ends::Files, Ends::Computer, Ends::Unknown] {
            let lines = broken(warning(ends));
            assert!(lines.len() <= Layout::of(1).lines, "{lines:?}");
        }
    }

    #[test]
    fn the_display_says_how_it_is_first() {
        let details = Details {
            about: "CUPS print scheduler".into(),
            since: Some("10:02".into()),
            memory: Some(12 << 20),
            process: Some(1184),
            starts: Some(Starts::WithComputer),
            started_by: vec!["cups.socket".into()],
            file: Some("/etc/systemd/system/cups.service".into()),
            ..Details::default()
        };
        let on = lines(&unit("cups.service", State::Running), Some(&details), None);
        assert_eq!(
            on[..5],
            [
                "Running since 10:02",
                "CUPS print scheduler",
                "12 MB, process 1184",
                "Starts with the computer",
                "Started by cups.socket",
            ]
        );
        assert!(on.iter().all(|line| line.chars().count() <= COLUMNS));
        assert_eq!(on[5..].concat(), "/etc/systemd/system/cups.service");
        let asked = lines(
            &unit("cups.service", State::Changing),
            Some(&details),
            Some(Act::Stop),
        );
        assert_eq!(asked[..2], ["Changing", "Asked to stop"]);
        // Nothing that a file says gets to move the letters about.
        let odd = Details {
            about: "a\u{1b}[31m\nb".into(),
            ..Details::default()
        };
        let odd = lines(&unit("cups.service", State::Off), Some(&odd), None);
        assert_eq!(odd, ["Off", "a [31m b"]);
    }
}
