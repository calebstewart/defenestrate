//! Standing in front of a server: reading its display, and having its unit switched.
//!
//! Nothing in here switches one. It is asked of whoever tells us of the units, which waits for
//! systemd and for your signature, and all that time the display shows what systemd says of it
//! and not what you asked for.

use super::{
    Barred, News, Page, Servers,
    console::{self, Beside},
    written,
};
use crate::{
    app::{App, Subject},
    render::{
        Contents,
        rolodex::Face,
        servers::{Bay, Detail, Says, sticks_out},
    },
    sound::Noise,
    ticks,
};
use defenestrate_world::{
    aim::along,
    camera::Camera,
    console::{Level, Line},
    front::{
        Act, Button, Details, Guard, HIGH, Layout, Outcome, Part, WIDE, Why, broken, buttons,
        cover, hint, lines, pixels, warning, words, writes,
    },
    hall::Slot,
    room::Place,
    units::{Side, State, Unit, UnitId},
};
use glam::{Vec2, vec2};
use jiff::{ZonedDateTime, civil::DateTime};
use smithay::reexports::calloop::channel;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

const KEY_ESC: u32 = 1;
const KEY_UP: u32 = 103;
const KEY_PAGE_UP: u32 = 104;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_DOWN: u32 = 108;
const KEY_PAGE_DOWN: u32 = 109;

/// For so long its buttons do nothing once you are there, nor what was under a cover, nor after
/// something was done. The second half of a double click is not meant for them.
const PAUSE: Duration = Duration::from_millis(500);

/// What you want done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    pub id: UnitId,
    pub act: Act,
    /// You have lifted its cover, and know what may come of it.
    pub lifted: bool,
}

/// What we know of the one in front of you.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Known {
    /// Somebody is looking.
    Waiting,
    Yes,
    /// Nobody could tell.
    No,
}

/// The server in front of you.
pub(super) struct Front {
    pub(super) id: UnitId,
    /// Since when its buttons are there to press.
    since: Instant,
    known: Known,
    /// Its cover is up.
    lifted: bool,
    /// The first line that its display shows.
    first: usize,
    hot: Option<Part>,
    /// What became of what you did, until you do something else or leave.
    told: Option<String>,
}

impl Servers {
    /// Somebody waits for what comes of a wish that polkit may want your signature for.
    pub fn asks(&self) -> Option<String> {
        let mut asked = self.asked.keys().filter(|id| id.side == Side::System);
        let first = asked.next()?;
        Some(match asked.next() {
            None => format!("the server of {}", first.name),
            Some(_) => "the server room".into(),
        })
    }

    /// What you hear of once you are back.
    pub fn untold(&mut self) -> Vec<String> {
        std::mem::take(&mut self.untold)
    }

    /// The one in front of you, and what we know of it.
    fn faced(&self) -> Option<(&Front, &Unit, Option<&Details>)> {
        let front = self.front.as_ref()?;
        Some((front, self.units.get(&front.id)?, self.about.get(&front.id)))
    }

    /// Everything its display has to say now.
    fn display(&self) -> Vec<String> {
        let Some((front, unit, details)) = self.faced() else {
            return Vec::new();
        };
        let ends = cover(buttons(unit.kind, unit.state, details), details);
        let mut all = match (&front.told, ends) {
            (_, Some(ends)) if front.lifted => broken(warning(ends)),
            (Some(told), _) => broken([told.as_str()]),
            _ => Vec::new(),
        };
        if front.known == Known::No {
            all.extend(broken(["systemd does not answer"]));
        }
        let asked = self.asked.get(&front.id).copied();
        all.extend(lines(unit, details, asked));
        all
    }

    /// How it is painted while you stand there, and how far out of its rack it is.
    pub(super) fn bay_ahead(&self, slot: &Slot, view: Vec2) -> Option<Bay> {
        let (front, unit, details) = self.faced()?;
        let hot = front.hot.filter(|_| {
            // That it does nothing yet shows, too.
            !self.asked.contains_key(&front.id)
        });
        let alarmed = front.lifted || front.told.is_some();
        let says = Says::from(unit, details, &self.display(), front.first);
        let says = says.with_you(hot, front.lifted, alarmed);
        let wide = pixels(unit.high(), view).x.max(1.0) as u32;
        Some(Bay::alone(
            slot,
            unit,
            details,
            Some(says),
            Detail::Front(wide),
        ))
    }
}

impl App {
    pub fn at_server(&self) -> bool {
        self.focus.on() == Some(&Subject::Server)
    }

    /// The front of a unit's server, as far out of its rack as it is.
    fn front_of(&self, id: &UnitId) -> Option<(Place, &Unit)> {
        let (hall, servers) = (self.room.hall.as_ref()?, &self.servers);
        let (slot, unit) = (servers.allot.slot_of(id)?, servers.units.get(id)?);
        let marked = servers.marked.as_ref() == Some(id);
        let place = hall.place(slot.rack, slot.span);
        Some((place.raised(sticks_out(unit.state, marked)), unit))
    }

    /// The view square to it, its letters as sharp as they get.
    fn facing_server(&self, id: &UnitId) -> Option<Camera> {
        let (place, unit) = self.front_of(id)?;
        let pixels = pixels(unit.high(), self.view_size());
        Some(self.facing_place(place, pixels, 1.0))
    }

    /// Step up to one, from the aisle or from one next to it.
    pub fn use_blade(&mut self, id: &UnitId) {
        let marked = &mut self.servers.marked;
        let found = marked.take_if(|marked| marked == id).is_some();
        let Some(unit) = self.servers.units.get(id).cloned() else {
            return;
        };
        if unit.state == State::Template {
            // There is no server to step up to.
            if found {
                self.sounds.play(Noise::Button);
            }
            self.stale = true;
            return;
        }
        let Some(view) = self.facing_server(id) else {
            return;
        };
        self.drop_cover();
        self.focus.snap(Subject::Server, &self.camera, view);
        self.servers.front = Some(Front {
            id: id.clone(),
            since: ticks::now(),
            known: Known::Waiting,
            lifted: false,
            first: 0,
            hot: None,
            told: None,
        });
        self.cursor = vec2(0.5, 0.5);
        self.notice = None;
        self.look_closely();
        self.stale = true;
    }

    /// Ask how the one in front of you is, in detail.
    pub(super) fn look_closely(&mut self) {
        let servers = &mut self.servers;
        let Some(front) = &mut servers.front else {
            return;
        };
        match (&servers.watcher, servers.units.get(&front.id)) {
            (Some(watcher), Some(unit)) => watcher.look(unit),
            _ => front.known = Known::No,
        }
    }

    /// Follow it if it moves, and the picture if that changes.
    pub fn keep_at_server(&mut self) {
        let id = self.servers.front.as_ref().map(|front| front.id.clone());
        if let Some(view) = id.and_then(|id| self.facing_server(&id)) {
            self.focus.resnap(&self.camera, view);
        }
    }

    /// How they are has changed, maybe also the one in front of you. `turned` are those that
    /// do something else now.
    pub(super) fn front_changed(&mut self, turned: &[UnitId]) {
        let servers = &mut self.servers;
        // What its button would do is another thing now.
        let ahead = servers.front.as_ref().map(|front| &front.id);
        for id in turned.iter().filter(|id| Some(*id) != ahead) {
            servers.about.remove(id);
        }
        if let Some(watcher) = servers.watcher.as_ref().filter(|_| servers.made_up) {
            // That costs nothing, and they all say that they are not real.
            let units = turned.iter().filter_map(|id| servers.units.get(id));
            units.for_each(|unit| watcher.look(unit));
        }
        let units = &servers.units;
        servers.about.retain(|id, _| units.contains_key(id));
        let Some(front) = &mut servers.front else {
            return;
        };
        if !units.contains_key(&front.id) {
            let gone = format!("{} is gone", front.id.name);
            self.leave_server();
            self.notice(gone);
            return;
        }
        let turns = turned.contains(&front.id);
        if turns {
            front.known = Known::Waiting;
            self.drop_cover();
        }
        if turns || self.servers.front.as_ref().map(|f| f.known) == Some(Known::No) {
            self.look_closely();
        }
    }

    pub(super) fn heard_about(&mut self, id: UnitId, details: Option<Details>) {
        let servers = &mut self.servers;
        if !servers.units.contains_key(&id) {
            return;
        }
        if let Some(front) = servers.front.as_mut().filter(|front| front.id == id) {
            front.known = match details {
                Some(_) => Known::Yes,
                None => Known::No,
            };
        }
        if let Some(details) = details
            && servers.about.get(&id) != Some(&details)
        {
            servers.about.insert(id, details);
            servers.smudged = true;
        }
        self.stale |= self.room.hall.is_some();
    }

    pub(super) fn wish_ended(&mut self, wish: &Wish, outcome: &Outcome) {
        let servers = &mut self.servers;
        servers.asked.remove(&wish.id);
        let (side, name) = (wish.id.side, wish.id.name.as_str());
        let known = servers.units.get(&wish.id).cloned();
        let Some(unit) = known.or_else(|| Unit::new(side, name, State::Off)) else {
            return;
        };
        let told = words(&unit, wish.act, outcome);
        let outside = self.outside();
        match &mut self.servers.front {
            Some(front) if front.id == wish.id && !outside => {
                // That it is so now its display says anyway.
                front.told = (*outcome != Outcome::Done).then_some(told);
                front.first = 0;
                // Until we know how it is now, or you would undo it by a click too many.
                front.known = Known::Waiting;
                front.since = ticks::now();
                self.look_closely();
            }
            _ if outside => self.servers.untold.push(told),
            _ => self.notice(told),
        }
        self.stale = true;
    }

    /// Step back from it, and its cover falls shut.
    pub fn leave_server(&mut self) {
        if self.at_server() {
            self.focus.release(&self.camera);
        }
        self.work_front();
    }

    /// Nobody holds it up any more.
    fn drop_cover(&mut self) {
        if let Some(front) = &mut self.servers.front
            && std::mem::take(&mut front.lifted)
        {
            front.first = 0;
            self.sounds.play(Noise::RedCover);
            self.stale = true;
        }
    }

    pub fn work_front(&mut self) {
        if self.servers.front.is_some() && !self.at_server() {
            self.drop_cover();
            self.servers.front = None;
            self.stale = true;
        }
        if std::mem::take(&mut self.servers.smudged) {
            self.servers.repaint();
        }
    }

    /// Where on the front before you the mouse is, in millimetres.
    fn on_front(&self) -> Option<Vec2> {
        let (place, unit) = self.front_of(&self.servers.front.as_ref()?.id)?;
        let way = self.camera.through(self.cursor, self.view_size());
        let hit = along(self.camera.at, way, [place])?;
        Some(hit.uv * vec2(WIDE, HIGH * f32::from(unit.high())))
    }

    pub fn point_at_server(&mut self) {
        let at = self.on_front();
        let hot = self.servers.faced().and_then(|(front, unit, details)| {
            let ends = cover(buttons(unit.kind, unit.state, details), details);
            Layout::of(unit.high()).at(at?, ends.is_some() && !front.lifted)
        });
        if let Some(front) = &mut self.servers.front {
            front.hot = hot;
        }
        self.stale = true;
    }

    pub fn click_server(&mut self) {
        self.point_at_server();
        if self.on_front().is_none() {
            return match self.beside() {
                // Nor does the second half of a double click take you two further.
                Some(_) if self.focus.gliding() => {}
                Some(Beside::Server(id)) => self.use_blade(&id),
                Some(Beside::Drawer(rack)) => self.pull_drawer(rack),
                None => self.release(),
            };
        }
        let hot = self.servers.front.as_ref().and_then(|front| front.hot);
        match hot {
            None => {}
            Some(Part::Earlier) => self.step_on_display(-1),
            Some(Part::Later) => self.step_on_display(1),
            Some(Part::Cover) => self.lift_cover(),
            Some(Part::Log) => self.show_log(),
            Some(part @ (Part::Power | Part::Again)) => self.press_on_server(part),
        }
    }

    /// Too early to press anything.
    fn too_early(&self) -> bool {
        let front = self.servers.front.as_ref();
        front.is_none_or(|front| ticks::since(front.since) < PAUSE)
    }

    /// On the console of its rack.
    fn show_log(&mut self) {
        if self.too_early() {
            return;
        }
        if let Some((front, unit, _)) = self.servers.faced()
            && writes(unit)
        {
            let id = front.id.clone();
            self.sounds.play(Noise::Button);
            self.open_console(&id, Some(id.clone()));
        }
    }

    fn lift_cover(&mut self) {
        if self.too_early() {
            return;
        }
        if let Some(front) = &mut self.servers.front {
            front.lifted = true;
            front.since = ticks::now();
            front.first = 0;
            front.told = None;
        }
        self.sounds.play(Noise::RedCover);
        self.point_at_server();
    }

    fn press_on_server(&mut self, part: Part) {
        if self.too_early() {
            return;
        }
        let servers = &mut self.servers;
        let Some((front, unit, details)) = servers.faced() else {
            return;
        };
        let [power, again] = buttons(unit.kind, unit.state, details);
        let button = if part == Part::Power { power } else { again };
        let busy = front.known != Known::Yes || servers.asked.contains_key(&front.id);
        let (Button::Does(act), false, Some(watcher)) = (button, busy, &servers.watcher) else {
            self.sounds.play(Noise::Refused);
            return;
        };
        let wish = Wish {
            id: front.id.clone(),
            act,
            lifted: front.lifted,
        };
        servers.asked.insert(wish.id.clone(), act);
        watcher.ask(wish);
        if let Some(front) = &mut servers.front {
            // It falls shut as you press.
            front.lifted = false;
            front.told = None;
            front.first = 0;
        }
        self.sounds.play(Noise::Button);
        self.stale = true;
    }

    fn step_on_display(&mut self, by: isize) {
        let count = self.servers.display().len();
        let Some((front, unit, _)) = self.servers.faced() else {
            return;
        };
        let last = count.saturating_sub(Layout::of(unit.high()).lines);
        let first = front.first.min(last).saturating_add_signed(by).min(last);
        if let Some(front) = &mut self.servers.front
            && front.first != first
        {
            front.first = first;
            self.sounds.play(Noise::Button);
            self.stale = true;
        }
    }

    pub fn server_press(&mut self, code: u32) {
        match code {
            KEY_ESC => self.release(),
            KEY_UP | KEY_LEFT => self.step_on_display(-1),
            KEY_DOWN | KEY_RIGHT => self.step_on_display(1),
            KEY_PAGE_UP => self.step_on_display(-3),
            KEY_PAGE_DOWN => self.step_on_display(3),
            _ => {}
        }
    }

    pub fn server_wheel(&mut self, y: f64) {
        let by = self.hands.turn(y);
        if by != 0 {
            self.step_on_display(by);
        }
    }

    pub fn server_caption(&self) -> Option<String> {
        if let Some((news, _)) = &self.notice {
            return Some(news.clone());
        }
        let (front, unit, details) = self.servers.faced()?;
        let switch = matches!(front.hot, Some(Part::Power | Part::Again | Part::Cover));
        if switch && self.servers.asked.contains_key(&front.id) {
            return Some("systemd is at it".into());
        }
        if switch && front.known != Known::Yes {
            return Some(match front.known {
                Known::No => "systemd does not answer".into(),
                _ => format!("Asking systemd about {}", front.id.name),
            });
        }
        let hint = front.hot.and_then(|part| hint(unit, part, details));
        hint.or_else(|| Some(format!("{}. Esc to step back", self.says(&front.id)?)))
    }

    pub(super) fn front_contents(&self, contents: &mut Contents) {
        let Some(front) = &self.servers.front else {
            return;
        };
        let slot = self.servers.allot.slot_of(&front.id);
        let bay = slot.and_then(|slot| self.servers.bay_ahead(slot, self.view_size()));
        if let (Some(bay), Some((place, _))) = (bay, self.front_of(&front.id)) {
            // In front of what its rack shows there.
            let face = place.raised(0.0006).quad();
            contents.faces.push((face, Face::Bay(Rc::new(bay))));
        }
    }
}

#[cfg(test)]
impl App {
    /// Where this is on the front of a unit's server.
    pub fn on_blade(&self, name: &str, part: Part) -> Option<glam::Vec3> {
        let id = self.servers.units.keys().find(|id| id.name == name)?;
        let (place, unit) = self.front_of(id)?;
        let all = Layout::of(unit.high());
        let at = match part {
            Part::Power => all.power.at,
            Part::Again => all.again.at,
            Part::Cover => all.cover.middle(),
            Part::Earlier => all.earlier,
            Part::Later => all.later,
            Part::Log => all.log.middle(),
        };
        let size = vec2(WIDE, HIGH * f32::from(unit.high()));
        Some(place.point(at / size))
    }

    pub fn rack_of(&self, name: &str) -> defenestrate_world::hall::Rack {
        let mut ids = self.servers.units.keys();
        let id = ids.find(|id| id.name == name).expect("no such unit");
        self.servers.allot.slot_of(id).expect("no place").rack
    }

    pub fn state_of(&self, name: &str) -> Option<State> {
        let units = &self.servers.units;
        let unit = units.values().find(|unit| unit.id.name == name);
        unit.map(|unit| unit.state)
    }

    /// The name of the unit under this one.
    pub fn below(&self, name: &str) -> Option<String> {
        let id = self.servers.units.keys().find(|id| id.name == name)?;
        let slot = self.servers.allot.slot_of(id)?;
        let below = self.servers.allot.at(slot.rack, slot.span.end())?;
        match &below.holds {
            defenestrate_world::hall::Holds::Unit(id) => Some(id.name.clone()),
            _ => None,
        }
    }

    /// Everything that the display in front of you says.
    pub fn display(&self) -> String {
        self.servers.display().join(" ")
    }

    pub fn cover_lifted(&self) -> Option<bool> {
        self.servers.front.as_ref().map(|front| front.lifted)
    }
}

/// How long a made-up unit takes to come or go.
const MADE_UP_TAKES: Duration = Duration::from_millis(700);

/// What becomes of switching made-up units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mood {
    Fine,
    /// It takes this long.
    Slow(Duration),
    /// Your signature was wrong.
    Refuses,
    /// Nobody is there to ask for it.
    NoAgent,
    /// Nothing starts, and nothing stops by itself.
    Fails,
    /// Nobody answers.
    Silent,
}

/// The log that somebody reads of a made-up unit.
#[derive(Default)]
struct Reading {
    of: Option<UnitId>,
    now: DateTime,
    lines: Vec<Line>,
    /// What you had them say, each with its unit.
    said: Vec<(String, Level, String)>,
    /// Nobody may read it.
    barred: bool,
    /// They go on talking by themselves.
    talks: bool,
    /// Which reading this is. Those who still talk for another stop.
    round: Arc<AtomicU32>,
}

/// So many lines are read at once.
const NEWEST: usize = 500;
const OLDER: usize = 1000;
/// From one line to the next, if they talk by themselves.
const BREATH: Duration = Duration::from_millis(2600);

/// Another line every now and then, for as long as somebody reads.
fn chatter(
    news: channel::Sender<News>,
    now: Arc<AtomicU32>,
    round: u32,
    unit: UnitId,
    count: usize,
) {
    ticks::pretend_to_take(BREATH, move || {
        if now.load(Ordering::Relaxed) != round {
            return;
        }
        let when = written(ZonedDateTime::now().datetime(), "now");
        let line = console::talk(&unit, count, when);
        if news.send(News::Log(round, Page::New(vec![line]))).is_ok() {
            chatter(news, now, round, unit, count + 1);
        }
    });
}

/// Switches units that are made up, and nothing else.
pub struct MadeUp {
    news: channel::Sender<News>,
    mood: RefCell<Mood>,
    units: Vec<UnitId>,
    log: RefCell<Reading>,
    guards: RefCell<std::collections::BTreeMap<String, Guard>>,
}

impl MadeUp {
    pub(super) fn new(news: channel::Sender<News>, units: Vec<UnitId>) -> MadeUp {
        use defenestrate_world::front::Ends;
        let guards = [
            ("-.mount", Guard::Covered(Ends::Files)),
            ("session-1.scope", Guard::Covered(Ends::Session)),
            ("upstairs.slice", Guard::Covered(Ends::Session)),
            ("bedtime.target", Guard::Sealed),
        ];
        let guards = guards.map(|(name, guard)| (name.to_owned(), guard));
        MadeUp {
            news,
            mood: RefCell::new(Mood::Fine),
            units,
            log: RefCell::default(),
            guards: RefCell::new(guards.into()),
        }
    }

    pub fn feel(&self, mood: Mood) {
        self.mood.replace(mood);
    }

    /// What there is from now on between you and the buttons of one.
    pub fn guard(&self, name: &str, guard: Guard) {
        self.guards.borrow_mut().insert(name.to_owned(), guard);
    }

    /// Have them go on writing by themselves.
    pub fn have_them_talk(&self) {
        self.log.borrow_mut().talks = true;
    }

    /// Whether you may read what the system's have written.
    pub fn bar(&self, barred: bool) {
        self.log.borrow_mut().barred = barred;
    }

    /// Have one write this.
    pub fn say(&self, name: &str, level: Level, says: &str) {
        let mut log = self.log.borrow_mut();
        log.said.push((name.to_owned(), level, says.to_owned()));
        let Some(id) = log.of.clone().filter(|id| id.name == name) else {
            return;
        };
        let when = written(log.now, "now");
        let line = console::say(&id, level, says, log.lines.len(), when);
        log.lines.push(line.clone());
        let round = log.round.load(Ordering::Relaxed);
        let _ = self.news.send(News::Log(round, Page::New(vec![line])));
    }

    fn guard_of(&self, id: &UnitId) -> Guard {
        let guards = self.guards.borrow();
        guards.get(&id.name).copied().unwrap_or_default()
    }

    /// Those that start it: they have the same name, and do that for a living.
    fn started_by(&self, id: &UnitId) -> Vec<String> {
        let Some(stem) = id.name.strip_suffix(".service") else {
            return Vec::new();
        };
        let all = ["path", "socket", "timer"].map(|kind| format!("{stem}.{kind}"));
        let there = |name: &String| {
            let mut units = self.units.iter();
            units.any(|other| other.side == id.side && other.name == *name)
        };
        all.into_iter().filter(there).collect()
    }
}

impl super::Watcher for Rc<MadeUp> {
    fn sides(&self) -> Vec<Side> {
        Vec::new()
    }

    fn watch(&self, _: bool) {}

    fn look(&self, unit: &Unit) {
        let id = unit.id.clone();
        let _ = self.news.send(if *self.mood.borrow() == Mood::Silent {
            News::Unknown(id)
        } else {
            let details = Details {
                about: unit.about.clone().unwrap_or_default(),
                started_by: self.started_by(&id),
                guard: self.guard_of(&id),
                made_up: true,
                ..Details::default()
            };
            News::About(id, Box::new(details))
        });
    }

    fn read(&self, unit: &Unit, round: u32, now: DateTime) {
        let mut log = self.log.borrow_mut();
        log.round.store(round, Ordering::Relaxed);
        if log.barred && unit.id.side == Side::System {
            let page = Page::Barred(Barred::NotAllowed);
            let _ = self.news.send(News::Log(round, page));
            return;
        }
        let mut lines = console::made_up(unit, now);
        for (_, level, says) in log.said.iter().filter(|(name, ..)| *name == unit.id.name) {
            let when = written(now, "now");
            lines.push(console::say(&unit.id, *level, says, lines.len(), when));
        }
        let newest = lines[lines.len().saturating_sub(NEWEST)..].to_vec();
        if log.talks && unit.state == State::Running {
            let (news, now) = (self.news.clone(), log.round.clone());
            chatter(news, now, round, unit.id.clone(), lines.len());
        }
        log.of = Some(unit.id.clone());
        log.now = now;
        log.lines = lines;
        let _ = self.news.send(News::Log(round, Page::New(newest)));
    }

    fn read_older(&self, before: &str) {
        let log = self.log.borrow();
        let end = log.lines.iter().position(|line| line.place == before);
        let end = end.unwrap_or(0);
        let from = end.saturating_sub(OLDER);
        let page = Page::Older {
            before: before.to_owned(),
            lines: log.lines[from..end].to_vec(),
            whole: from == 0,
        };
        let round = log.round.load(Ordering::Relaxed);
        let _ = self.news.send(News::Log(round, page));
    }

    fn read_no_more(&self) {
        let mut log = self.log.borrow_mut();
        log.round.store(0, Ordering::Relaxed);
        log.of = None;
    }

    fn ask(&self, wish: Wish) {
        let mood = self.mood.borrow().clone();
        let failed = |why| vec![News::Ended(wish.clone(), Outcome::Failed(why))];
        let is = |state| News::Is(wish.id.clone(), state);
        let on = match wish.id.name.rsplit_once('.') {
            Some((_, "service")) => State::Running,
            _ => State::There,
        };
        let changes = match self.guard_of(&wish.id) {
            Guard::Covered(ends) if !wish.lifted => Err(Why::Covered(ends)),
            Guard::Sealed => Err(Why::Sealed),
            _ => match mood {
                Mood::Refuses => Err(Why::NotAllowed),
                Mood::NoAgent => Err(Why::NobodyAsks),
                Mood::Silent => Err(Why::Silent),
                Mood::Fine | Mood::Slow(_) | Mood::Fails => Ok(()),
            },
        };
        let then = match (changes, wish.act) {
            (Err(why), _) => failed(why),
            (Ok(()), Act::Stop) => {
                let others = self.started_by(&wish.id);
                let outcome = match others.is_empty() {
                    _ if mood == Mood::Fails => Outcome::Killed,
                    true => Outcome::Done,
                    false => Outcome::ComesBack(others),
                };
                vec![is(State::Off), News::Ended(wish.clone(), outcome)]
            }
            (Ok(()), _) if mood == Mood::Fails => {
                let mut all = vec![is(State::Failed)];
                all.extend(failed(Why::Program(1)));
                all
            }
            (Ok(()), _) => vec![is(on), News::Ended(wish.clone(), Outcome::Done)],
        };
        if changes.is_ok() {
            let _ = self.news.send(is(State::Changing));
        }
        let news = self.news.clone();
        let time = match mood {
            Mood::Slow(time) => time,
            _ => MADE_UP_TAKES,
        };
        ticks::pretend_to_take(time, move || {
            for one in then {
                let _ = news.send(one);
            }
        });
    }
}
