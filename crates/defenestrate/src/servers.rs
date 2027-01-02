//! The server room: which units stand in its racks, and the floor plan by its door, where
//! you look for one.
//!
//! Nothing in here looks at the computer's own. Somebody else tells how those are, a
//! [`Watcher`], and the only one is `backend/tty/units.rs`, which cannot be made without a
//! session of our own. All others are made up: a headless run gets those that it asks for, and
//! a window in a desktop a few to look at.
//!
//! What you do in front of a server is in `servers/front.rs`, and at the console of a rack in
//! `servers/console.rs`.

mod console;
mod front;

pub use console::{Barred, Page, written};
pub use front::{MadeUp, Mood, Wish};

use crate::{
    app::{Aimed, App, Subject},
    render::{
        Contents,
        rolodex::Face,
        servers::{self as draw, Bay, Detail, Listing, Plan, Says},
    },
    sound::Noise,
};
use anyhow::{Context, Result, anyhow, bail};
use console::Console;
use defenestrate_world::{
    aim::{aim, along},
    front::{Act, Details, Outcome},
    hall::{Allotment, CONSOLE, Hall, Holds, Rack, SHEET, held_up, search},
    room::{Area, Place, Room},
    scan,
    travel::{Exit, Journey, Trip, out_of},
    units::{Kind, Side, State, Unit, UnitId, step},
    workspace::RoomId,
};
use front::Front;
use glam::{Vec2, vec2};
use jiff::civil::DateTime;
use smithay::reexports::calloop::{
    LoopHandle,
    channel::{self, Event},
};
use std::{collections::BTreeMap, path::Path, rc::Rc, time::Duration};

const KEY_ESC: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const KEY_ENTER: u32 = 28;
const KEY_KEYPAD_ENTER: u32 = 96;
const KEY_UP: u32 = 103;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_DOWN: u32 = 108;

/// How many made-up units there are to look at without a session.
pub const FEW: usize = 60;
/// Seconds for the plan to grow, and to shrink again.
const GROW: f32 = 0.35;
/// From farther away you cannot tell which server you mean.
const REACH: f32 = 5.0;
/// Racks nearer than this are painted in full. The next aisle is farther.
const NEAR: f32 = 2.3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// These are all of that side's units now.
    Are(Side, Vec<Unit>),
    /// Its systemd does not answer. What we last heard may still be so.
    Silent(Side),
    /// This one does something else now.
    Is(UnitId, State),
    /// What came of a close look at one. Without details nobody could tell.
    About(UnitId, Box<Details>),
    Unknown(UnitId),
    /// What came of something you wanted done.
    Ended(Wish, Outcome),
    /// What somebody has read of a log, for the reading with this number.
    Log(u32, Page),
}

/// Who knows how the computer's units are doing, and can have that changed. None of this
/// waits: what comes of it arrives as [`News`].
pub trait Watcher {
    /// Whose it can tell of.
    fn sides(&self) -> Vec<Side>;
    /// Whether anybody is near enough to care.
    fn watch(&self, on: bool);
    /// Look at one closely.
    fn look(&self, unit: &Unit);
    /// Have this done, which may take as long as somebody needs to type a password.
    fn ask(&self, wish: Wish);
    /// Read what this one has written, from its newest lines on, and go on with what it writes.
    /// Whatever was read before is over. `now` is for those who make it up.
    fn read(&self, unit: &Unit, round: u32, now: DateTime);
    /// The lines of that before this place.
    fn read_older(&self, before: &str);
    fn read_no_more(&self);
}

/// What we have from somebody who tells us of units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Word {
    /// Nothing yet.
    Waiting,
    Heard,
    Silent,
}

#[derive(Default)]
pub struct Servers {
    watcher: Option<Box<dyn Watcher>>,
    /// Of each side that the watcher has.
    word: BTreeMap<Side, Word>,
    units: BTreeMap<UnitId, Unit>,
    allot: Allotment,
    racks: Vec<Painted>,
    /// None of them are real.
    made_up: bool,
    /// The one you picked on the plan, until you leave.
    marked: Option<UnitId>,
    /// At which step of their flash the last picture shows the lights.
    shown: Option<u64>,
    placard: Placard,
    /// What we know from a close look, until they change.
    about: BTreeMap<UnitId, Details>,
    front: Option<Front>,
    /// What somebody is at, for you.
    asked: BTreeMap<UnitId, Act>,
    untold: Vec<String>,
    console: Option<Console>,
    /// Whose log each rack showed last.
    last_logs: BTreeMap<Rack, UnitId>,
    /// How many logs were read so far.
    round: u32,
    /// The racks are to be painted anew before the next picture.
    smudged: bool,
}

/// A rack, and what it looks like from afar and from near by.
struct Painted {
    rack: Rack,
    far: Rc<Bay>,
    near: Rc<Bay>,
    title: String,
}

#[derive(Default)]
struct Placard {
    /// How far it has grown, from 0 to 1.
    open: f32,
    typed: String,
    /// Which of those found, by the arrows.
    picked: usize,
    /// You moved the mouse since you last pressed a key.
    pointing: bool,
    /// The rack that is enlarged under the mouse.
    rack: Option<Rack>,
}

/// As in `unit cups.service failed`.
pub fn state_named(name: &str) -> Result<State> {
    Ok(match name {
        "running" => State::Running,
        "there" => State::There,
        "off" => State::Off,
        "changing" => State::Changing,
        "failed" => State::Failed,
        "template" => State::Template,
        "masked" => State::Masked,
        _ => bail!("a unit cannot be {name:?}"),
    })
}

/// This many made-up units, or those in this file.
pub fn listed(units: &str) -> Result<Vec<Unit>> {
    if let Ok(count) = units.parse() {
        return Ok(made_up(count));
    }
    let text = std::fs::read_to_string(Path::new(units));
    let text = text.with_context(|| format!("reading {units}"))?;
    let lines = text.lines().map(str::trim);
    let lines = lines.filter(|line| !line.is_empty() && !line.starts_with('#'));
    lines
        .map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            let [side, name, state, about @ ..] = &words[..] else {
                bail!("expected SIDE NAME STATE [WHAT IT IS], not {line:?}");
            };
            let side = match *side {
                "system" => Side::System,
                "yours" => Side::Yours,
                _ => bail!("a unit is of the system or yours, not {side:?}"),
            };
            let unit = Unit::new(side, *name, state_named(state)?);
            let mut unit = unit.with_context(|| format!("no units are like {name:?}"))?;
            unit.about = (!about.is_empty()).then(|| about.join(" "));
            Ok(unit)
        })
        .collect()
}

/// As many as you like, and always the same.
pub fn made_up(count: usize) -> Vec<Unit> {
    use State::{Changing, Failed, Masked, Off, Running, Template, There};
    const SYSTEM: [(&str, State); 40] = [
        ("toaster.service", Running),
        ("kettle.service", Running),
        ("doorbell.service", Running),
        ("goldfish-feeder.service", Failed),
        ("cookie-jar.service", Running),
        ("night-light.service", Off),
        ("polish-silver.service", There),
        ("umbrella-stand.service", There),
        ("slippers@.service", Template),
        ("slippers@left.service", Running),
        ("slippers@right.service", Running),
        ("vacuum.service", Masked),
        ("wind-the-clocks.service", Changing),
        ("letterbox.service", Running),
        ("attic-fan.service", Running),
        ("breadmaker.service", Off),
        ("water-the-plants.timer", There),
        ("put-out-the-cat.timer", There),
        ("wind-the-clocks.timer", There),
        ("dust.timer", Off),
        ("doorbell.socket", There),
        ("letterbox.socket", There),
        ("telephone.socket", There),
        ("biscuit-tin.path", There),
        ("letterbox.path", There),
        ("breakfast.target", There),
        ("bedtime.target", Off),
        ("everybody-home.target", There),
        ("-.mount", There),
        ("attic.mount", There),
        ("cellar.mount", There),
        ("garden-shed.mount", Off),
        ("garage.automount", There),
        ("under-the-sofa.swap", There),
        ("init.scope", Running),
        ("kitchen.slice", There),
        ("upstairs.slice", There),
        ("dev-teapot.device", There),
        ("dev-toaster.device", There),
        ("sys-house-door.device", There),
    ];
    const YOURS: [(&str, State); 20] = [
        ("music-box.service", Running),
        ("diary.service", Running),
        ("sketchbook.service", Off),
        ("reading-lamp.service", Running),
        ("knitting.service", Failed),
        ("tea.service", Running),
        ("crossword.service", There),
        ("pen@.service", Template),
        ("pen@blue.service", Running),
        ("call-your-mother.timer", There),
        ("stretch-your-legs.timer", There),
        ("diary.socket", There),
        ("music-box.socket", There),
        ("new-post.path", There),
        ("evening.target", There),
        ("weekend.target", Off),
        ("bookshelf.mount", There),
        ("session-1.scope", Running),
        ("desk.slice", There),
        ("dev-pencil.device", There),
    ];
    let named = (SYSTEM.iter().map(|unit| (Side::System, unit)))
        .chain(YOURS.iter().map(|unit| (Side::Yours, unit)))
        .filter_map(|(side, (name, state))| Unit::new(side, *name, *state));
    // More of the same, in the shares that a computer has.
    const MORE: [(Kind, State); 12] = [
        (Kind::Service, Running),
        (Kind::Device, There),
        (Kind::Service, There),
        (Kind::Service, Off),
        (Kind::Device, There),
        (Kind::Service, Running),
        (Kind::Target, There),
        (Kind::Service, Off),
        (Kind::Mount, There),
        (Kind::Service, There),
        (Kind::Socket, There),
        (Kind::Timer, There),
    ];
    let more = (0usize..).filter_map(|i| {
        let (kind, state) = MORE[i % MORE.len()];
        let side = [Side::System, Side::Yours][usize::from(i / MORE.len() % 3 == 2)];
        Unit::new(
            side,
            format!("drawer-{:03}.{}", i + 1, kind.suffix()),
            state,
        )
    });
    named.chain(more).take(count).collect()
}

impl Servers {
    /// Paint the racks anew, as their units are now.
    fn repaint(&mut self) {
        let hall = self.allot.hall();
        let paint = |rack: Rack| {
            let slots = self.allot.in_rack(rack);
            let bay = |detail| {
                let all = (&self.units, &self.about);
                Rc::new(Bay::new(rack, &slots, all, detail))
            };
            Painted {
                rack,
                far: bay(Detail::Far),
                near: bay(Detail::Near),
                title: self.title(rack),
            }
        };
        self.racks = hall.racks().map(paint).collect();
    }

    /// What is written over a rack: what kinds it has, or which part of one.
    fn title(&self, rack: Rack) -> String {
        let slots = self.allot.in_rack(rack);
        let units = slots.iter().filter_map(|slot| match &slot.holds {
            Holds::Unit(id) => self.units.get(id),
            _ => None,
        });
        let units: Vec<&Unit> = units.collect();
        let mut kinds: Vec<Kind> = units.iter().map(|unit| unit.kind).collect();
        kinds.dedup();
        let short = |unit: &Unit| unit.label().chars().take(11).collect::<String>();
        match (&kinds[..], &units[..]) {
            ([], _) => "SPARE".into(),
            ([kind], [first, .., last]) => {
                format!("{}  {} – {}", kind.title(), short(first), short(last))
            }
            _ => {
                let titles: Vec<&str> = kinds.iter().map(|kind| kind.title()).collect();
                titles.join(", ")
            }
        }
    }

    /// A picture shows the lights as they are at this time.
    pub fn shown(&mut self, time: Duration) {
        self.shown = Some(now(time));
    }

    /// Those that the plan is searched for, the best first.
    fn found(&self) -> Vec<&UnitId> {
        if self.placard.typed.is_empty() {
            return Vec::new();
        }
        search(self.units.values(), &self.placard.typed)
    }

    /// The same one among those found now, wherever it is in line. Without it, one close by.
    fn pick_again(&mut self, picked: Option<UnitId>) {
        let found = self.found();
        let at = found.iter().position(|id| Some(*id) == picked.as_ref());
        let last = found.len().saturating_sub(1);
        self.placard.picked = at.unwrap_or(self.placard.picked.min(last));
    }

    fn plan(&self, grown: bool) -> Plan {
        let typed = if grown { &*self.placard.typed } else { "" };
        let found = if grown { self.found() } else { Vec::new() };
        let marked = self.marked.as_ref().and_then(|id| self.allot.slot_of(id));
        Plan::new(
            self.allot.hall(),
            self.allot.slots(),
            &self.units,
            draw::Shown {
                grown,
                typed: typed.to_owned(),
                found: found.into_iter().cloned().collect(),
                marked: marked.map(|slot| (slot.rack, slot.span)),
                note: self.note(),
            },
        )
    }

    /// What the plan has to say about all of it.
    pub fn note(&self) -> Option<&'static str> {
        let any = |word| self.word.values().any(|other| *other == word);
        if self.made_up {
            Some("Demonstration")
        } else if any(Word::Silent) {
            Some("systemd does not answer")
        } else {
            any(Word::Waiting).then_some("Waiting for systemd")
        }
    }

    fn listing(&self, rack: Rack) -> Listing {
        Listing::new(rack, &self.allot.in_rack(rack), &self.units)
    }
}

fn now(time: Duration) -> u64 {
    step(time.as_millis() as u64)
}

/// What they are, and going there.
impl App {
    /// These are all the units there are, and none of them is real. Everything says so.
    pub fn make_up(
        &mut self,
        events: &LoopHandle<'static, App>,
        units: Vec<Unit>,
    ) -> Result<Rc<MadeUp>> {
        let ids = units.iter().map(|unit| unit.id.clone()).collect();
        let mut given = None;
        self.mind_units(events, |news| {
            let made_up = Rc::new(MadeUp::new(news, ids));
            given = Some(made_up.clone());
            Ok(Box::new(made_up))
        })?;
        let servers = &mut self.servers;
        servers.units = units.into_iter().map(|u| (u.id.clone(), u)).collect();
        servers.made_up = true;
        let all: Vec<UnitId> = servers.units.keys().cloned().collect();
        self.units_changed(&all)?;
        given.context("nobody made them up")
    }

    /// From now on the units are the computer's, and yours.
    pub fn mind_units(
        &mut self,
        events: &LoopHandle<'static, App>,
        watcher: impl FnOnce(channel::Sender<News>) -> Result<Box<dyn Watcher>>,
    ) -> Result<()> {
        let (news, inbox) = channel::channel();
        events
            .insert_source(inbox, |event, _, app| {
                if let Event::Msg(news) = event {
                    app.unit_news(news);
                }
            })
            .map_err(|e| anyhow!("event loop: {}", e.error))?;
        let watcher = watcher(news)?;
        let sides = watcher.sides().into_iter();
        self.servers.word = sides.map(|side| (side, Word::Waiting)).collect();
        self.servers.watcher = Some(watcher);
        self.watch_units();
        Ok(())
    }

    /// Only from home on is there any need to know, as that has the door.
    pub fn watch_units(&self) {
        if let Some(watcher) = &self.servers.watcher {
            watcher.watch(self.room.home.is_some() || self.room.id == RoomId::Servers);
        }
    }

    pub fn unit_news(&mut self, news: News) {
        let servers = &mut self.servers;
        let result = match news {
            News::Silent(side) => {
                servers.word.insert(side, Word::Silent);
                self.stale |= self.room.id == RoomId::Servers;
                Ok(())
            }
            News::Are(side, units) => {
                servers.word.insert(side, Word::Heard);
                let picked = servers
                    .found()
                    .get(servers.placard.picked)
                    .copied()
                    .cloned();
                let was = |unit: &Unit| servers.units.get(&unit.id).map(|unit| unit.state);
                let turned = units.iter().filter(|unit| was(unit) != Some(unit.state));
                let turned: Vec<UnitId> = turned.map(|unit| unit.id.clone()).collect();
                servers.units.retain(|id, _| id.side != side);
                let units = units.into_iter().map(|unit| (unit.id.clone(), unit));
                servers.units.extend(units);
                servers.pick_again(picked);
                self.units_changed(&turned)
            }
            News::Is(id, state) => match servers.units.get_mut(&id) {
                Some(unit) => {
                    unit.state = state;
                    self.units_changed(&[id])
                }
                None => Ok(()),
            },
            News::About(id, details) => {
                self.heard_about(id, Some(*details));
                Ok(())
            }
            News::Unknown(id) => {
                self.heard_about(id, None);
                Ok(())
            }
            News::Ended(wish, outcome) => {
                self.wish_ended(&wish, &outcome);
                Ok(())
            }
            News::Log(round, page) => {
                self.log_news(round, page);
                Ok(())
            }
        };
        if let Err(error) = result {
            tracing::error!("could not put the servers in their racks: {error:#}");
        }
    }

    /// One of them is doing this now. It is new if nobody has heard of it, and without a
    /// state it is gone.
    pub fn unit_is(&mut self, name: &str, state: Option<State>) -> Result<()> {
        let units = &mut self.servers.units;
        let known = units.keys().find(|id| id.name == name).cloned();
        let turned: Vec<UnitId> = known.iter().cloned().collect();
        match (known, state) {
            (Some(id), Some(state)) => {
                units.entry(id).and_modify(|unit| unit.state = state);
            }
            (Some(id), None) => {
                units.remove(&id);
            }
            (None, Some(state)) => {
                let unit = Unit::new(Side::System, name, state);
                let unit = unit.with_context(|| format!("no units are like {name:?}"))?;
                units.insert(unit.id.clone(), unit);
            }
            (None, None) => bail!("there is no {name}"),
        }
        self.units_changed(&turned)
    }

    /// These are in another state than before, and others may have come or gone.
    fn units_changed(&mut self, turned: &[UnitId]) -> Result<()> {
        self.front_changed(turned);
        let servers = &mut self.servers;
        servers.allot.follow(servers.units.values());
        let units = &servers.units;
        servers.marked.take_if(|id| !units.contains_key(id));
        servers.repaint();
        // From nowhere else can you see them.
        self.stale |= self.room.id == RoomId::Servers;
        self.refit_hall()?;
        // It may stick out now, or no longer.
        if self.at_server() {
            self.keep_at_server();
        }
        Ok(())
    }

    /// The room grows while you are in it.
    pub fn refit_hall(&mut self) -> Result<()> {
        let hall = self.servers.allot.hall();
        if self.room.hall.is_some_and(|there| there != hall) {
            // Even if that is gone meanwhile.
            let home = self.room.doors[0].to.clone();
            self.furnish(Room::servers(hall, home))?;
            self.keep_snapped();
        }
        Ok(())
    }

    /// The server room, or why you cannot go there.
    pub fn server_room(&self) -> Result<Room, String> {
        // With somebody to tell of them, its racks fill up once they do.
        if self.servers.units.is_empty() && self.servers.watcher.is_none() {
            return Err("The server room is not connected to anything yet".into());
        }
        let home = scan::home().ok_or("The server room has no way back")?;
        Ok(Room::servers(self.servers.allot.hall(), home))
    }

    pub fn go_to_servers(&mut self, exit: &Exit) {
        match self.server_room() {
            Ok(room) => {
                // A way out leads back here, wherever you go from in there.
                self.remember(out_of(&exit.place));
                let mut trip = Trip::new(&self.camera, &exit.place, room);
                trip.shuts = true;
                self.sounds.play(Noise::DoorOpen);
                self.trip = Some(Journey::Walk(trip));
                self.stale = true;
            }
            Err(why) => {
                self.hear(Noise::Refused, exit.place.centre);
                self.notice(why);
            }
        }
    }

    /// You are about to be in this room.
    pub fn leave_servers(&mut self, to: &RoomId) {
        if *to != RoomId::Servers {
            self.servers.marked = None;
            // What nobody had switched may be different by the time you are back.
            if !self.servers.made_up {
                self.servers.about.clear();
            }
        }
        self.leave_server();
        self.forget_console();
        self.leave_placard();
    }
}

/// The racks.
impl App {
    /// A server, or the plan on the pillar, and from how far.
    pub fn aimed_in_hall(&self, carrying: bool) -> Option<(f32, Aimed)> {
        let hall = self.room.hall.as_ref()?;
        if let Some(hit) = aim(&self.camera, [hall.placard()]) {
            return Some((hit.distance, Aimed::Placard));
        }
        let (rack, down, distance) = hall.aimed(&self.camera)?;
        if carrying || distance > REACH {
            return None;
        }
        match self.servers.allot.at(rack, down).map(|slot| &slot.holds) {
            Some(Holds::Unit(id)) => Some((distance, Aimed::Blade(id.clone()))),
            None if down == CONSOLE => Some((distance, Aimed::Console(rack))),
            _ => None,
        }
    }

    pub fn hall_hint(&self, aimed: &Option<Aimed>) -> Option<String> {
        match aimed {
            Some(Aimed::Placard) => Some("Click to look for a server on the floor plan".into()),
            Some(Aimed::Console(_)) => Some("Click to pull out the console".into()),
            Some(Aimed::Blade(id)) => {
                let says = self.says(id)?;
                let unit = self.servers.units.get(id)?;
                Some(if unit.state == State::Template {
                    says
                } else {
                    format!("{says}. Click to step up to it")
                })
            }
            _ => None,
        }
    }

    /// Its name, and how it is doing.
    fn says(&self, id: &UnitId) -> Option<String> {
        let unit = self.servers.units.get(id)?;
        let whose = match id.side {
            Side::System => "",
            Side::Yours => " (yours)",
        };
        Some(format!(
            "{}{whose}: {}",
            id.name,
            unit.state.words(unit.kind)
        ))
    }

    /// The racks whose fronts you may see, and how far away they are.
    fn racks_ahead(&self, hall: &Hall) -> impl Iterator<Item = (&Painted, Place, f32)> {
        let (camera, hall) = (self.camera, *hall);
        self.servers.racks.iter().filter_map(move |painted| {
            let front = hall.front(painted.rack);
            let way = front.centre - camera.at;
            let faces_you = way.dot(front.normal()) < 0.0;
            let ahead = way.dot(camera.forward()) > -1.0;
            (faces_you && ahead).then(|| (painted, front, vec2(way.x, way.z).length()))
        })
    }

    /// Whether a light that you may see has gone on or off since the last picture.
    fn lights_turned(&self) -> bool {
        self.servers.shown != Some(now(self.time())) && self.lights_flash()
    }

    /// Whether any light that you may see flashes.
    pub fn lights_flash(&self) -> bool {
        let Some(hall) = self.room.hall.filter(|_| !self.outside()) else {
            return false;
        };
        self.racks_ahead(&hall)
            .any(|(painted, ..)| painted.near.flashes)
    }

    /// Whether anything in here needs another picture.
    pub fn hall_moving(&self) -> bool {
        self.lights_turned()
            || self.console_moving()
            || self.servers.placard.open != f32::from(self.at_placard())
    }

    pub fn hall_contents(&self, contents: &mut Contents) {
        let Some(hall) = &self.room.hall else {
            return;
        };
        let servers = &self.servers;
        let at = now(self.time());
        for (painted, front, away) in self.racks_ahead(hall) {
            let sharp = away < NEAR;
            let bay = if sharp { &painted.near } else { &painted.far };
            contents.faces.push((front.quad(), Face::Bay(bay.clone())));
            contents
                .signs
                .push(draw::title(&front, painted.rack.side, &painted.title));
            for slot in servers.allot.in_rack(painted.rack) {
                let Holds::Unit(id) = &slot.holds else {
                    continue;
                };
                let Some(unit) = servers.units.get(id) else {
                    continue;
                };
                let marked = servers.marked.as_ref() == Some(id);
                let place = hall.place(slot.rack, slot.span);
                let out = draw::sticks_out(unit.state, marked);
                if out > 0.0 {
                    let about = servers.about.get(id);
                    let (says, detail) = if sharp {
                        (Some(Says::of(unit, about)), Detail::Near)
                    } else {
                        (None, Detail::Far)
                    };
                    let bay = Bay::alone(slot, unit, about, says, detail);
                    draw::pulled_out(&mut contents.props, &place, out, marked);
                    let face = place.raised(out).quad();
                    contents.faces.push((face, Face::Bay(Rc::new(bay))));
                }
                if unit.lit(at) {
                    draw::light(&mut contents.shining, &place.raised(out), unit, away);
                }
            }
        }
        for side in Side::ALL {
            for row in 0..hall.rows() {
                if let Some(end) = hall.end_of_row(side, row) {
                    contents.signs.push(draw::end_of_row(&end, side, row));
                }
            }
        }
        if let Some(slot) = servers
            .marked
            .as_ref()
            .and_then(|id| servers.allot.slot_of(id))
        {
            draw::arrows(&mut contents.props, hall, slot.rack);
        }
        self.front_contents(contents);
        self.console_contents(contents);
        self.placard_contents(hall, contents);
    }
}

/// The plan by the door.
impl App {
    pub fn at_placard(&self) -> bool {
        self.focus.on() == Some(&Subject::Placard)
    }

    /// Stand in front of it. It grows until it fills the view.
    pub fn step_to_placard(&mut self) {
        let Some(hall) = &self.room.hall else {
            return;
        };
        self.focus
            .snap(Subject::Placard, &self.camera, hall.at_placard());
        self.servers.placard = Placard::default();
        self.cursor = vec2(0.5, 0.5);
        self.notice = None;
        self.sounds.play(Noise::Flatten);
        self.stale = true;
    }

    fn shrink_placard(&mut self) {
        self.sounds.play(Noise::Flatten);
        self.release();
    }

    /// Nobody outside sees it, and it is back on its pillar when you come in.
    pub fn leave_placard(&mut self) {
        if self.at_placard() {
            self.focus.release(&self.camera);
        }
        self.servers.placard = Placard::default();
    }

    pub fn work_placard(&mut self, dt: f32) {
        let by = if self.at_placard() { dt } else { -dt } / GROW;
        let placard = &mut self.servers.placard;
        placard.open = (placard.open + by).clamp(0.0, 1.0);
    }

    /// Where the plan is now.
    fn held_plan(&self, hall: &Hall) -> Place {
        let t = self.servers.placard.open;
        let t = t * t * (3.0 - 2.0 * t);
        let (small, large) = (
            hall.placard(),
            held_up(&hall.at_placard(), self.view_size()),
        );
        Place {
            centre: small.centre.lerp(large.centre, t),
            size: small.size.lerp(large.size, t),
            ..small
        }
    }

    /// Where on the plan the mouse is, in its own units.
    fn on_plan(&self) -> Option<Vec2> {
        let hall = self.room.hall.as_ref()?;
        let way = self.camera.through(self.cursor, self.view_size());
        let hit = along(self.camera.at, way, [self.held_plan(hall)])?;
        Some(hit.uv * SHEET)
    }

    pub fn point_at_placard(&mut self) {
        let Some(hall) = self.room.hall else {
            return;
        };
        let at = self.on_plan();
        let stays = at.is_some_and(|at| {
            let rack = self.servers.placard.rack;
            rack.is_some_and(|rack| self.listed_at(&hall, rack).holds(at, Vec2::ZERO))
        });
        let placard = &mut self.servers.placard;
        placard.pointing = true;
        if !stays {
            placard.rack = at.and_then(|at| hall.rack_on_sheet(at));
        }
        self.stale = true;
    }

    /// Where the enlarged rack is on the plan.
    fn listed_at(&self, hall: &Hall, rack: Rack) -> Area {
        self.servers.listing(rack).area(&hall.on_sheet(rack))
    }

    /// The server you mean, by the mouse or by what you typed.
    fn picked_on_sheet(&self) -> Option<UnitId> {
        let (hall, placard) = (self.room.hall?, &self.servers.placard);
        if placard.open < 1.0 {
            return None;
        }
        if !placard.pointing {
            return self.servers.found().get(placard.picked).copied().cloned();
        }
        let (rack, at) = (placard.rack?, self.on_plan()?);
        let listed = self.listed_at(&hall, rack);
        if listed.holds(at, Vec2::ZERO) {
            let listing = self.servers.listing(rack);
            return listing.pick(at.y - listed.from.y).cloned();
        }
        let on = hall.on_sheet(rack);
        let down = (at.y - on.from.y) / on.size().y * f32::from(defenestrate_world::hall::UNITS);
        match &self.servers.allot.at(rack, down.max(0.0) as u8)?.holds {
            Holds::Unit(id) => Some(id.clone()),
            _ => None,
        }
    }

    pub fn click_placard(&mut self) {
        // Nor does the second half of a double click.
        if self.servers.placard.open < 1.0 {
            return;
        }
        self.point_at_placard();
        match self.picked_on_sheet() {
            Some(id) => self.mark_unit(id),
            None if self.on_plan().is_none() => self.shrink_placard(),
            None => {}
        }
    }

    /// Mark it, and go looking for it.
    fn mark_unit(&mut self, id: UnitId) {
        let slot = self.servers.allot.slot_of(&id);
        let rack = slot.map(|slot| slot.rack.name()).unwrap_or_default();
        self.shrink_placard();
        self.notice(format!("{} is in rack {rack}. Follow the arrows", id.name));
        self.servers.marked = Some(id);
    }

    pub fn placard_press(&mut self, code: u32, typed: Option<char>) {
        let placard = &mut self.servers.placard;
        placard.pointing = false;
        match code {
            KEY_ESC if placard.typed.is_empty() => return self.shrink_placard(),
            KEY_ESC => placard.typed.clear(),
            KEY_ENTER | KEY_KEYPAD_ENTER => {
                return match self.picked_on_sheet() {
                    Some(id) => self.mark_unit(id),
                    None => self.sounds.play(Noise::Refused),
                };
            }
            KEY_BACKSPACE => {
                placard.typed.pop();
            }
            KEY_UP | KEY_LEFT => return self.step_on_placard(-1),
            KEY_DOWN | KEY_RIGHT => return self.step_on_placard(1),
            _ => match typed.filter(|c| !c.is_control() && !c.is_whitespace()) {
                Some(c) => placard.typed.push(c),
                None => return,
            },
        }
        placard.picked = 0;
        self.sounds.play(Noise::Button);
        self.stale = true;
    }

    pub fn placard_wheel(&mut self, y: f64) {
        let by = self.hands.turn(y);
        if by != 0 {
            self.step_on_placard(by);
        }
    }

    /// To the next one that you have found, or the one before.
    fn step_on_placard(&mut self, by: isize) {
        let count = self.servers.found().len() as isize;
        let placard = &mut self.servers.placard;
        placard.pointing = false;
        if count > 0 {
            placard.picked = (placard.picked as isize + by).rem_euclid(count) as usize;
        }
        self.stale = true;
    }

    pub fn placard_caption(&self) -> Option<String> {
        if let Some((news, _)) = &self.notice {
            return Some(news.clone());
        }
        if let Some(id) = self.picked_on_sheet() {
            let how = if self.servers.placard.pointing {
                "Click"
            } else {
                "Enter"
            };
            return Some(format!("{}. {how} to mark it", self.says(&id)?));
        }
        Some(if self.servers.placard.typed.is_empty() {
            "Type a name or point at a rack. Esc to step back".into()
        } else {
            "No server is called that".into()
        })
    }

    fn placard_contents(&self, hall: &Hall, contents: &mut Contents) {
        let placard = &self.servers.placard;
        let sheet = self.held_plan(hall);
        let grown = placard.open > 0.0;
        let plan = Face::Plan(Rc::new(self.servers.plan(grown)));
        contents.faces.push((sheet.quad(), plan));
        if placard.open < 1.0 || !self.at_placard() {
            return;
        }
        let picked = self.picked_on_sheet();
        let rack = if placard.pointing {
            placard.rack
        } else {
            let slot = picked
                .as_ref()
                .and_then(|id| self.servers.allot.slot_of(id));
            slot.map(|slot| slot.rack)
        };
        let Some(rack) = rack else {
            return;
        };
        let listing = self.servers.listing(rack);
        let area = listing.area(&hall.on_sheet(rack));
        draw::ringed(
            &mut contents.props,
            &part_of(&sheet, &hall.on_sheet(rack), 0.001),
        );
        if let Some(row) = picked.and_then(|id| listing.row_of(&id)) {
            let row = Area {
                from: area.from + row.from,
                to: area.from + row.to,
            };
            draw::ringed(&mut contents.props, &part_of(&sheet, &row, 0.004));
        }
        let quad = part_of(&sheet, &area, 0.002).quad();
        contents.faces.push((quad, Face::Listing(Rc::new(listing))));
    }
}

/// Part of the plan, this far in front of it.
fn part_of(sheet: &Place, area: &Area, raised: f32) -> Place {
    let middle = (area.from + area.to) / 2.0;
    Place {
        centre: sheet.raised(raised).point(middle / SHEET),
        size: area.size() / SHEET * sheet.size,
        ..*sheet
    }
}

#[cfg(test)]
impl App {
    pub fn marked(&self) -> Option<&UnitId> {
        self.servers.marked.as_ref()
    }

    pub fn placard_open(&self) -> f32 {
        self.servers.placard.open
    }

    /// Where on the picture, from 0 to 1, a unit's rack on the grown plan is, and its name
    /// once that is enlarged.
    pub fn listed_on_screen(&self, name: &str) -> [Vec2; 2] {
        let hall = self.room.hall.expect("no server room");
        let mut units = self.servers.units.keys();
        let id = units.find(|id| id.name == name).expect("no such unit");
        let rack = self.servers.allot.slot_of(id).expect("no place").rack;
        let listing = self.servers.listing(rack);
        let row = listing.row_of(id).expect("not in the list");
        let on = hall.on_sheet(rack);
        let sheet = self.held_plan(&hall);
        let view = self.camera.view_projection(self.view_size());
        [on.middle(), listing.area(&on).from + row.middle()].map(|at| {
            let ndc = view.project_point3(sheet.point(at / SHEET));
            vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0
        })
    }

    /// Where the front of this unit's server is.
    pub fn blade(&self, name: &str) -> Option<Place> {
        let hall = self.room.hall.as_ref()?;
        let id = self.servers.units.keys().find(|id| id.name == name)?;
        let slot = self.servers.allot.slot_of(id)?;
        Some(hall.place(slot.rack, slot.span))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_up_as_many_as_you_like() {
        for count in [0, 1, FEW, 590, 2000] {
            let units = made_up(count);
            assert_eq!(units.len(), count);
            let all: BTreeMap<_, _> = units.iter().map(|unit| (&unit.id, unit)).collect();
            assert_eq!(all.len(), count, "two have the same name");
            assert_eq!(made_up(count), units);
        }
    }

    #[test]
    fn reads_a_list_of_units() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("units");
        let write = |text: &str| {
            std::fs::write(&file, text).unwrap();
            listed(file.to_str().unwrap())
        };
        let units = write("# mine\nsystem cups.service running\n\nyours tea.timer there\n");
        let units = units.unwrap();
        assert_eq!(units[0].id.side, Side::System);
        assert_eq!((units[1].kind, units[1].state), (Kind::Timer, State::There));
        let disk = write("system dev-sda.device there Fast Disk 9000").unwrap();
        assert_eq!(disk[0].label(), "Fast Disk 9000");
        for odd in [
            "cups.service running",
            "system cups running",
            "system a.timer up",
        ] {
            assert!(write(odd).is_err(), "{odd}");
        }
        assert!(listed("/nowhere/at/all").is_err());
    }
}
