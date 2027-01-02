//! The Rolodex that opens applications, and the cards pulled out of it.
//!
//! A card stands in for its app's window from the moment you pull it out. You
//! can carry it, hang it up or throw it away before there is a window at all.
//! Once there is one, the card takes that window's number, and goes when it has
//! turned over to show it.

use crate::{
    app::{Aimed, App, Id, Subject},
    desk::ON_GLASS,
    displays::DisplayId,
    files::parent_of,
    keepsakes::Sight,
    prompts::is_prompt,
    render::{
        Contents, FRAME, HANG, Leaf, Pane, backing,
        flying::{Flyer, Front},
        leaf_edge,
        rolodex::{Face, Note, Shows, rolodex},
        surface::Flat,
    },
    sound::Noise,
    ticks,
    windows::{AppWindow, Spot},
    x11::Behind,
};
use defenestrate_world::{
    apps::{self, Entry},
    carry::{Build, Flight, Make},
    hands::Item,
    monitor::metres_per_pixel,
    rolodex::{Pull, Rolodex, front},
    room::{Place, Quad, Room},
    workspace::RoomId,
};
use glam::{Vec2, Vec3, vec2};
use rustix::process::{Pid, Signal, kill_process_group};
use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData},
};
use std::{
    f32::consts::PI,
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const KEY_ESC: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const KEY_ENTER: u32 = 28;
const KEY_KEYPAD_ENTER: u32 = 96;
const KEY_HOME: u32 = 102;
const KEY_UP: u32 = 103;
const KEY_PAGE_UP: u32 = 104;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_END: u32 = 107;
const KEY_DOWN: u32 = 108;
const KEY_PAGE_DOWN: u32 = 109;

/// Seconds for the Rolodex to come up in front of you and open.
const OPEN: f32 = 0.3;
/// Seconds for a card to turn over.
const TURN: f32 = 0.4;
/// How long an app has to open a window.
const PATIENCE: Duration = Duration::from_secs(10);
/// An app that quits sooner than this never got going.
const AT_ONCE: Duration = Duration::from_secs(2);
/// How long you can read what is stamped on a card.
const FAILED: Duration = Duration::from_secs(4);
const NO_WINDOW: Duration = Duration::from_millis(3600);

#[derive(Default)]
pub struct Launcher {
    rolodex: Rolodex,
    /// How far it is open, from 0 to 1.
    open: f32,
    /// Seconds since it began to drop, once your hands were needed for a card.
    sinking: Option<f32>,
    /// You moved the mouse since you last pressed a key.
    pointing: bool,
    cards: Vec<Card>,
}

/// A card you pulled out.
struct Card {
    /// The number of its app's window, once there is one.
    id: Id,
    has_window: bool,
    entry: Entry,
    /// Where it is, until it has a window. Then that knows.
    room: RoomId,
    spot: Spot,
    /// The process we started, and whether it ended well once it has.
    pid: Option<u32>,
    ended: Option<bool>,
    /// What tells the app's window that it is the one.
    token: String,
    started: Instant,
    state: State,
    /// It is on its way out of the Rolodex, where it had this number.
    pull: Option<(usize, Pull)>,
    /// Seconds since it began to turn over.
    turned: f32,
}

#[derive(Clone, Copy)]
enum State {
    Starting,
    Failed(Instant),
    NoWindow(Instant),
}

impl Card {
    fn face(&self, size: Vec2, time: Duration) -> Face {
        let note = match self.state {
            State::Starting => Note::Starting((time.as_millis() / 333 % 3) as u8),
            State::Failed(_) => Note::Failed,
            State::NoWindow(_) => Note::NoWindow,
        };
        Face::App {
            name: self.entry.name.clone(),
            what: self.entry.what.clone(),
            icon: self.entry.icon.clone(),
            found: None,
            note,
            width: Face::width(size),
        }
    }
}

/// Whether a process is this one, or was started by it.
pub fn descends(mut pid: u32, from: u32) -> bool {
    for _ in 0..32 {
        if pid == from {
            return true;
        }
        match parent_of(pid).filter(|parent| *parent > 1) {
            Some(parent) => pid = parent,
            None => return false,
        }
    }
    false
}

/// What a window's app calls itself.
pub fn app_id(window: &AppWindow) -> Option<String> {
    with_states(window.toplevel().wl_surface(), |states| {
        let data = states.data_map.get::<XdgToplevelSurfaceData>()?;
        data.lock().ok()?.app_id.clone()
    })
}

/// Using the Rolodex.
impl App {
    fn fill_rolodex(&mut self) {
        let entries = apps::installed(&apps::data_dirs(), &apps::languages());
        self.launcher.rolodex.fill(entries);
    }

    /// You are about to see it for the first time.
    pub fn find_rolodex(&mut self) {
        if self.launcher.rolodex.count().1 == 0 {
            self.fill_rolodex();
        }
    }

    pub fn open_rolodex(&mut self) {
        // Something may have been installed since.
        self.fill_rolodex();
        self.launcher.sinking = None;
        self.launcher.pointing = false;
        for card in &mut self.launcher.cards {
            card.pull = None;
        }
        self.focus.stand(Subject::Rolodex);
        // On the front card, where a click does what Enter does, but below
        // what it says.
        let view = self.view_size();
        let pose = self.arms.hold_rolodex(&self.camera, 1.0, view);
        let card = pose.quad(&front());
        let at = card.centre + card.down * 0.38;
        let ndc = self.camera.view_projection(view).project_point3(at);
        self.cursor = vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0;
        self.notice = None;
        self.stale = true;
    }

    fn at_rolodex(&self) -> bool {
        self.focus.on() == Some(&Subject::Rolodex)
    }

    pub fn rolodex_press(&mut self, code: u32, typed: Option<char>) {
        const PAGE: isize = 12;
        let rolodex = &mut self.launcher.rolodex;
        let front = rolodex.picked();
        self.launcher.pointing = false;
        match code {
            KEY_ESC => {
                if !rolodex.clear() {
                    self.release();
                }
                self.stale = true;
                return;
            }
            KEY_ENTER | KEY_KEYPAD_ENTER => return self.pull_out(front),
            KEY_BACKSPACE => {
                rolodex.erase();
                self.sounds.play(Noise::Button);
            }
            KEY_UP => rolodex.step(-1),
            KEY_DOWN => rolodex.step(1),
            KEY_LEFT => rolodex.letter(false),
            KEY_RIGHT => rolodex.letter(true),
            KEY_PAGE_UP => rolodex.step(-PAGE),
            KEY_PAGE_DOWN => rolodex.step(PAGE),
            KEY_HOME => rolodex.step(isize::MIN),
            KEY_END => rolodex.step(isize::MAX),
            _ => {
                if let Some(c) = typed.filter(|c| !c.is_control()) {
                    rolodex.put(c);
                    self.sounds.play(Noise::Button);
                }
                self.stale = true;
                return;
            }
        }
        self.hear_cards(front);
        self.stale = true;
    }

    /// The wheel turned while it is open.
    pub fn flip(&mut self, y: f64) {
        let by = self.hands.turn(y);
        self.launcher.pointing = false;
        let front = self.launcher.rolodex.picked();
        self.launcher.rolodex.step(by);
        self.hear_cards(front);
    }

    /// They flip, if this one is not in front any more.
    fn hear_cards(&self, front: usize) {
        if self.launcher.rolodex.picked() != front {
            self.sounds.play(Noise::Card);
        }
    }

    /// The card under the mouse.
    fn card_under_mouse(&self) -> Option<usize> {
        let view = self.view_size();
        let pose = self.arms.hold_rolodex(&self.camera, 1.0, view);
        let way = self.camera.through(self.cursor, view);
        self.launcher.rolodex.pointed(&pose, self.camera.at, way)
    }

    pub fn point_at_rolodex(&mut self) {
        self.launcher.pointing = true;
    }

    pub fn click_rolodex(&mut self) {
        // The second half of a double click opens nothing.
        if self.launcher.open < 1.0 {
            return;
        }
        match self.card_under_mouse() {
            Some(index) => self.pull_out(index),
            None => self.release(),
        }
    }

    /// Take out a card and start its app.
    fn pull_out(&mut self, index: usize) {
        let Some(entry) = self.launcher.rolodex.entry(index).cloned() else {
            return;
        };
        self.sounds.play(Noise::CardOut);
        // One far away may still be flying by.
        let card = self.launcher.rolodex.cards().find(|c| c.index == index);
        let pull = card.map(|card| (index, Pull::new(&card)));
        self.launcher.rolodex.used(index);
        self.release();
        // Letters you typed do not walk you.
        self.held.let_go();

        let token = self.protocols.token();
        let pid = self.start_app(&entry, &token);
        let now = ticks::now();
        let id = self.next_id;
        self.launcher.cards.push(Card {
            id,
            has_window: false,
            entry,
            room: self.room.id.clone(),
            spot: Spot::Carried,
            pid,
            ended: None,
            token,
            started: now,
            state: if pid.is_some() {
                State::Starting
            } else {
                State::Failed(now)
            },
            pull,
            turned: 0.0,
        });
        self.next_id += 1;
        self.grab(id);
        self.launcher.sinking = Some(0.0);
        self.launcher.open = 0.0;
        self.stale = true;
    }

    fn start_app(&mut self, entry: &Entry, token: &str) -> Option<u32> {
        let mut words = entry.exec.clone();
        if entry.terminal {
            if self.terminal.is_empty() {
                self.notice(format!(
                    "{} needs a terminal, and there is none",
                    entry.name
                ));
                return None;
            }
            let around = self.terminal.iter().cloned().chain(["-e".into()]);
            words.splice(0..0, around);
        }
        let (program, args) = words.split_first()?;
        let mut command = Command::new(program);
        // A group of its own, so that all of it can be stopped.
        command.args(args).stdin(Stdio::null()).process_group(0);
        let dir = entry.dir.as_ref().filter(|dir| dir.is_dir());
        let dir = dir.cloned().unwrap_or_else(|| self.dir_for_apps());
        self.launch_in(command, &dir, Some(token))
    }

    /// Move the Rolodex and the cards on by `dt` seconds.
    pub fn work_launcher(&mut self, dt: f32) {
        let up = self.at_rolodex() && self.hands.shown() == Item::Rolodex;
        let launcher = &mut self.launcher;
        let by = if up { dt } else { -dt } / OPEN;
        launcher.open = (launcher.open + by).clamp(0.0, 1.0);
        launcher.sinking = launcher
            .sinking
            .map(|time| time + dt)
            .filter(|time| *time < 1.0);
        launcher.rolodex.advance(dt);
        for card in &mut launcher.cards {
            card.pull.take_if(|(_, pull)| !pull.advance(dt));
        }
        let pulling = launcher.cards.iter().any(|card| card.pull.is_some());
        if !self.at_rolodex()
            && !pulling
            && self.launcher.open == 0.0
            && self.launcher.sinking.is_none()
            && !self.launcher.rolodex.query().is_empty()
        {
            self.launcher.rolodex.reset();
        }
        let ids: Vec<Id> = self.launcher.cards.iter().map(|card| card.id).collect();
        for id in ids {
            self.work_card(id, dt);
        }
    }

    fn work_card(&mut self, id: Id, dt: f32) {
        let running = self.card(id).and_then(|card| card.pid).is_some_and(|pid| {
            let mut children = self.children.iter();
            children.any(|(child, _)| child.id() == pid)
        });
        let drawn = self.window(id).is_some_and(|w| w.picture.is_some());
        let Some(card) = self.launcher.cards.iter_mut().find(|card| card.id == id) else {
            return;
        };
        if card.has_window {
            if drawn && card.pull.is_none() {
                card.turned += dt;
            }
            if card.turned >= TURN {
                self.launcher.cards.retain(|card| card.id != id);
            }
            return;
        }
        let name = card.entry.name.clone();
        let now = ticks::now();
        match card.state {
            State::Starting if card.ended == Some(false) => {
                card.state = State::Failed(now);
                let when = if ticks::since(card.started) < AT_ONCE {
                    "at once "
                } else {
                    ""
                };
                self.notice(format!("{name} did not start: it quit {when}with an error"));
            }
            State::Starting if ticks::since(card.started) > PATIENCE => {
                card.state = State::NoWindow(now);
                self.notice(if running {
                    format!("{name} is running but has opened no window")
                } else {
                    format!("{name} ended without opening a window")
                });
            }
            State::Failed(since) if ticks::since(since) > FAILED => self.drop_out(id, true),
            State::NoWindow(since) if ticks::since(since) > NO_WINDOW => self.drop_out(id, false),
            _ => {}
        }
    }

    /// It goes by itself.
    fn drop_out(&mut self, id: Id, fly: bool) {
        if let Some(from) = self.discard(id, fly) {
            self.sounds.throw(self.camera.at.distance(from));
        }
    }

    /// Whether there is something to see that moves.
    pub fn launching(&self) -> bool {
        let up = self.at_rolodex() && self.hands.shown() == Item::Rolodex;
        self.launcher.open != up as u8 as f32
            || self.launcher.sinking.is_some()
            || self.launcher.rolodex.flipping()
            // One in another room turns over when you get there, unless it is
            // on a display.
            || self.launcher.cards.iter().any(|card| {
                let window = self.window(card.id);
                window.is_none_or(|window| {
                    window.room == self.room.id || self.display_of(window).is_some()
                })
            })
    }

    /// Whether the Rolodex is still dropping out of view.
    pub fn sinking(&self) -> bool {
        self.launcher.sinking.is_some_and(|time| time < 0.7)
    }
}

/// The cards you pulled out.
impl App {
    fn card(&self, id: Id) -> Option<&Card> {
        self.launcher.cards.iter().find(|card| card.id == id)
    }

    /// Whether a card stands in for this window, or for one that is to come.
    pub fn has_card(&self, id: Id) -> bool {
        self.card(id).is_some()
    }

    /// The cards that have no window yet.
    fn waiting(&self) -> impl Iterator<Item = &Card> {
        self.launcher.cards.iter().filter(|card| !card.has_window)
    }

    fn waiting_mut(&mut self) -> impl Iterator<Item = &mut Card> {
        let cards = self.launcher.cards.iter_mut();
        cards.filter(|card| !card.has_window)
    }

    /// The cards without a window that you have with you.
    pub fn carried_cards(&self) -> impl Iterator<Item = Id> {
        let cards = self.waiting().filter(|card| card.spot == Spot::Carried);
        cards.map(|card| card.id)
    }

    /// Whether what you hold is ready to be told where to go.
    pub fn ready_to_hang(&self) -> bool {
        let Some(id) = self.in_hand() else {
            return false;
        };
        let arrived = self.card(id).is_none_or(|card| {
            let there = card.pull.as_ref();
            matches!(card.state, State::Starting) && there.is_none_or(|(_, p)| p.nearly_there())
        });
        arrived && self.window(id).is_none_or(|w| w.thrown.is_none())
    }

    /// What the Rolodex calls the app whose windows call themselves this.
    pub fn app_named(&self, app_id: &str) -> Option<String> {
        self.launcher.rolodex.named(app_id).map(str::to_owned)
    }

    /// The name of a window or its card.
    pub fn name_of(&self, id: Id) -> Option<String> {
        let card = self.card(id).map(|card| card.entry.name.clone());
        card.or_else(|| Some(self.window(id)?.title()))
    }

    pub fn shape_of(&self, id: Id) -> Vec2 {
        match (self.card(id), self.window(id)) {
            (Some(card), _) => self.card_size(card),
            (None, Some(window)) => window.pixels(),
            _ => Vec2::ONE,
        }
    }

    pub fn card_on_display(&self, display: DisplayId) -> Option<Id> {
        let mut waiting = self.waiting();
        waiting
            .find(|card| card.spot == Spot::Display(display))
            .map(|card| card.id)
    }

    /// Have a card with you that waits for its window, if this is one.
    pub fn pack_card(&mut self, id: Id) {
        let here = self.room.id.clone();
        if let Some(card) = self.waiting_mut().find(|card| card.id == id) {
            (card.spot, card.room, card.pull) = (Spot::Carried, here, None);
        }
    }

    /// Whether a card waits in this spot.
    pub fn is_promised(&self, room: &RoomId, spot: Spot) -> bool {
        self.waiting()
            .any(|card| card.room == *room && card.spot == spot)
    }

    fn whereabouts(&self, card: &Card) -> (Spot, RoomId) {
        match self.window(card.id) {
            Some(window) => (window.spot, window.room.clone()),
            None => (card.spot, card.room.clone()),
        }
    }

    /// In app pixels: that of its window, once that has something to show.
    fn card_size(&self, card: &Card) -> Vec2 {
        let window = self.window(card.id).filter(|w| w.picture.is_some());
        window.map_or_else(|| self.usual(self.whereabouts(card).0), AppWindow::pixels)
    }

    /// Where a card hangs, if it does so in this room.
    fn card_place(&self, card: &Card) -> Option<Place> {
        let (spot, room) = self.whereabouts(card);
        if room != self.room.id {
            return None;
        }
        let place = match spot {
            Spot::Wall(slot) => self.slot(slot),
            Spot::Display(id) => self.displays.place(id)?.raised(ON_GLASS),
            _ => return None,
        };
        let pixels = self.card_size(card);
        Some(Place {
            size: pixels * metres_per_pixel(place.size, self.usual(spot), pixels),
            ..place
        })
    }

    /// Where a card is once it has arrived, if you can see it there, and how
    /// wide its frame is.
    fn card_rest(&self, card: &Card) -> Option<(Quad, f32)> {
        if let Some(place) = self.card_place(card) {
            if matches!(self.whereabouts(card).0, Spot::Display(_)) {
                return Some((place.raised(0.002).quad(), 0.0));
            }
            return Some((place.raised(HANG + 0.002).quad(), FRAME));
        }
        let carried = self.whereabouts(card).0 == Spot::Carried;
        (carried && self.hands.shown() == Item::Window(card.id)).then(|| {
            let quad = self.arms.hold(&self.camera, self.card_size(card));
            (quad, leaf_edge(&quad))
        })
    }

    /// What hangs on the walls of a room you may not be in, at the size it is there: the
    /// windows, and the cards that wait for theirs.
    pub fn hanging_in(&self, room: &Room) -> Vec<Place> {
        let at = |slot: usize, pixels: Vec2, spot: Spot| {
            let place = room.slots[slot % room.slots.len()];
            let place = place.raised((slot / room.slots.len()) as f32 * 0.15);
            Place {
                size: pixels * metres_per_pixel(place.size, self.usual(spot), pixels),
                ..place
            }
        };
        let windows = (self.windows.iter())
            .filter(|window| window.room == room.id && window.thrown.is_none())
            .filter_map(|window| match window.spot {
                Spot::Wall(slot) => Some(at(slot, window.pixels(), window.spot)),
                _ => None,
            });
        let cards = self
            .waiting()
            .filter(|card| card.pull.is_none())
            .filter_map(|card| match self.whereabouts(card) {
                (spot @ Spot::Wall(slot), there) if there == room.id => {
                    Some(at(slot, self.card_size(card), spot))
                }
                _ => None,
            });
        windows.chain(cards).collect()
    }

    /// The cards that hang in this room without a window, and where.
    pub fn waiting_here(&self) -> Vec<(Id, Place)> {
        self.waiting()
            .filter(|card| card.pull.is_none())
            .filter_map(|card| Some((card.id, self.card_place(card)?)))
            .collect()
    }

    /// Pick up a card that has no window yet. False if there is none.
    pub fn pick_up_card(&mut self, id: Id) -> bool {
        let Some(card) = self.waiting_mut().find(|card| card.id == id) else {
            return false;
        };
        card.spot = Spot::Carried;
        card.pull = None;
        self.grab(id);
        true
    }

    /// Hang up a card you carry, or cut short the way of one whose window you
    /// hang up. True if there is no window yet.
    pub fn put_down_card(&mut self, id: Id, spot: Spot) -> bool {
        let Some(card) = self.launcher.cards.iter_mut().find(|card| card.id == id) else {
            return false;
        };
        card.pull = None;
        if card.has_window {
            return false;
        }
        card.spot = spot;
        self.lose_window(id);
        true
    }

    /// Throw out a card and stop its app. False if it has a window, which gets
    /// asked instead.
    pub fn throw_out_card(&mut self, id: Id) -> bool {
        let Some(card) = self.waiting().find(|card| card.id == id) else {
            return false;
        };
        let pid = card.pid.filter(|_| card.ended.is_none());
        if let Some(pid) = pid.and_then(|pid| Pid::from_raw(pid as i32))
            && let Err(error) = kill_process_group(pid, Signal::TERM)
        {
            tracing::warn!("could not stop an app: {error}");
        }
        if self.discard(id, true).is_some() {
            self.sounds.throw(0.0);
        }
        true
    }

    /// A card is of no more use. It may fly out of the window, and then this is
    /// where from.
    fn discard(&mut self, id: Id, fly: bool) -> Option<Vec3> {
        let cards = &self.launcher.cards;
        let index = cards.iter().position(|card| card.id == id)?;
        let card = &self.launcher.cards[index];
        let carried = self.whereabouts(card).0 == Spot::Carried;
        // Out of the bag it always flies, or you would look for it there.
        let rest = if self.bagged().contains(&id) {
            let quad = self.bagged_quad(id, self.card_size(card));
            quad.map(|quad| (quad, leaf_edge(&quad)))
        } else {
            self.card_rest(card).filter(|_| fly)
        };
        let face = card.face(self.card_size(card), self.time());
        let card = self.launcher.cards.remove(index);
        self.protocols.forget(&card.token);
        if let Some((quad, edge)) = rest {
            let flight = Flight::new(quad, framed(edge), &self.room);
            self.flights.push((flight, Cargo::Card(face)));
        }
        if carried {
            self.lose_window(id);
        }
        self.close_ranks();
        self.stale = true;
        rest.map(|(quad, _)| quad.centre)
    }

    /// What there is to throw when a window goes before it has shown anything.
    pub fn take_face(&mut self, id: Id) -> Option<Face> {
        let card = self.card(id)?;
        let face = card.face(self.card_size(card), self.time());
        self.launcher.cards.retain(|card| card.id != id);
        Some(face)
    }

    /// Finish the way of whatever comes out of the Rolodex.
    pub fn cut_short(&mut self) {
        self.launcher.sinking = None;
        for card in &mut self.launcher.cards {
            card.pull = None;
        }
    }

    /// Cards you carry come along, and others follow a room that moved.
    pub fn bring_cards(&mut self, room: &RoomId) {
        for card in self.waiting_mut().filter(|c| c.spot == Spot::Carried) {
            card.room = room.clone();
        }
        for card in &mut self.launcher.cards {
            card.pull = None;
        }
    }

    pub fn evacuate_cards(&mut self, old: &RoomId, new: &RoomId) {
        let ids: Vec<Id> = self
            .waiting()
            .filter(|card| card.room == *old)
            .map(|card| card.id)
            .collect();
        for id in ids {
            let slot = self.free_slot(new);
            for card in self.waiting_mut().filter(|card| card.id == id) {
                card.room = new.clone();
                if matches!(card.spot, Spot::Wall(_) | Spot::Display(_)) {
                    card.spot = Spot::Wall(slot);
                }
            }
        }
    }

    /// Move the cards that wait on this room's walls to other spots.
    pub fn move_cards(&mut self, to: impl Fn(&App, usize) -> Option<usize>) {
        let here = self.room.id.clone();
        for index in 0..self.launcher.cards.len() {
            let card = &self.launcher.cards[index];
            if let Spot::Wall(slot) = card.spot
                && !card.has_window
                && card.room == here
                && let Some(slot) = to(self, slot)
            {
                self.launcher.cards[index].spot = Spot::Wall(slot);
            }
        }
    }

    /// A process we started ended, well or not.
    pub fn child_ended(&mut self, pid: u32, well: bool) {
        for card in &mut self.launcher.cards {
            if card.pid == Some(pid) {
                card.ended = Some(well);
            }
        }
    }
}

/// Which window belongs to which card.
impl App {
    /// The card that waits for a new window of this process.
    pub fn card_for(&self, pid: Option<u32>) -> Option<Id> {
        let pid = pid?;
        let own = |card: &&Card| card.pid.is_some_and(|from| descends(pid, from));
        // An app that runs already gets another window for the asking. The card
        // is its own if it calls itself what the card says.
        let names: Vec<String> = self
            .windows
            .iter()
            .filter(|w| w.pid == Some(pid))
            .filter_map(app_id)
            .collect();
        let same = |card: &&Card| names.iter().any(|name| card.entry.calls_itself(name));
        let mut waiting = self.waiting();
        waiting
            .find(own)
            .or_else(|| self.waiting().find(same))
            .map(|card| card.id)
    }

    /// Whether a window that has a spot by now may still turn out to be the
    /// one a card waits for.
    fn may_claim(&self, card: &Card, window: &AppWindow) -> bool {
        // Not a terminal you opened in the meantime, say, unless that program
        // was there before and only got another window.
        let elsewhere = window.pid.is_some_and(|pid| {
            let mut children = self.children.iter().map(|(child, _)| child.id());
            let another = children.any(|child| Some(child) != card.pid && descends(pid, child));
            let alone = self.windows.iter().filter(|w| w.pid == Some(pid)).count() < 2;
            another && alone
        });
        let free = match window.spot {
            Spot::Wall(_) | Spot::Display(_) | Spot::Carried => true,
            Spot::Tablet => self.is_guess(window.id),
            _ => false,
        };
        free && !elsewhere
            && !self.has_card(window.id)
            && window.opened >= card.started
            && window.thrown.is_none()
            && self.focused().is_none_or(|w| w.id != window.id)
    }

    /// An app says which of our cards this window came from.
    pub fn answers(&mut self, token: &str, surface: &WlSurface) {
        let window = (self.windows.iter()).find(|w| w.toplevel().wl_surface() == surface);
        let Some(window) = window else {
            return;
        };
        let id = window.id;
        let card = self.waiting().find(|card| card.token == token);
        let card = card.map(|card| (card.id, self.may_claim(card, window)));
        match card {
            Some((card, true)) => self.claim(card, id),
            Some(_) => {}
            None if self.runs_errand(token, id) => {}
            None => self.answers_you(token, id),
        }
    }

    /// A window says which app it belongs to.
    pub fn named(&mut self, surface: &WlSurface) {
        let window = (self.windows.iter()).find(|w| w.toplevel().wl_surface() == surface);
        let Some((window, name)) = window.and_then(|w| Some((w, app_id(w)?))) else {
            return;
        };
        if window.behind.as_ref().is_some_and(Behind::is_unsure) {
            // Its process says more, once we know that.
            return;
        }
        let id = window.id;
        let card = self
            .waiting()
            .find(|card| card.entry.calls_itself(&name) && self.may_claim(card, window))
            .map(|card| card.id);
        if let Some(card) = card {
            self.claim(card, id);
        } else if is_prompt(&name) {
            let here = self.room.id.clone();
            let mistook = self.mistook(id);
            if let Some(window) = self.window_mut(id) {
                window.prompt = true;
                if mistook {
                    // It has shown nothing yet, so nobody saw it there.
                    (window.room, window.spot) = (here, Spot::Carried);
                }
            }
            self.fit_window(id);
        }
    }

    /// This is the window that a card stands for.
    pub fn claim(&mut self, card: Id, id: Id) {
        // It may have been in your hands or your bag by itself.
        self.lose_window(id);
        self.renumber(card, id);
        let Some(card) = self.waiting_mut().find(|c| c.id == card) else {
            return;
        };
        card.id = id;
        card.has_window = true;
        card.state = State::Starting;
        let (room, spot) = (card.room.clone(), card.spot);
        let token = card.token.clone();
        self.protocols.forget(&token);
        self.not_for_tablet(id);
        if let Some(window) = self.window_mut(id) {
            (window.room, window.spot) = (room, spot);
        }
        self.close_ranks();
        self.stale = true;
    }

    /// That was not its window after all, or it closed before it showed a
    /// thing. True if the card waits on.
    pub fn give_back(&mut self, id: Id) -> bool {
        let Some(window) = self.window(id).filter(|w| w.picture.is_none()) else {
            return false;
        };
        let (room, spot) = (window.room.clone(), window.spot);
        let next = self.next_id;
        let Some(card) = self.launcher.cards.iter_mut().find(|card| card.id == id) else {
            return false;
        };
        (card.room, card.spot) = (room, spot);
        (card.id, card.has_window) = (next, false);
        self.next_id += 1;
        self.renumber(id, next);
        true
    }

    /// Without its card, a window is on its own.
    pub fn drop_card(&mut self, id: Id) {
        self.launcher.cards.retain(|card| card.id != id);
    }
}

/// What flies out of the window.
pub enum Cargo {
    Window(Flat),
    Card(Face),
    Keepsake(Sight),
    Mug,
}

/// A window or a card as it starts to fly, with a frame this wide around it. Only on a
/// wall does that have sides.
pub fn framed(edge: f32) -> Build {
    Build {
        make: Make::Framed,
        edge,
        depth: if edge == FRAME { HANG + 0.03 } else { 0.0 },
    }
}

/// Drawing them.
impl App {
    /// What is on its way out of the real window, and how far that is open.
    pub fn flight_contents(&self, contents: &mut Contents) {
        for (flight, cargo) in &self.flights {
            let solid = flight.solid();
            let front = match cargo {
                Cargo::Window(picture) => Front::Window(picture.id()),
                Cargo::Card(face) => Front::Face(face.clone()),
                Cargo::Mug => Front::Mug,
                Cargo::Keepsake(sight) => {
                    Front::Keepsake(sight.face.clone(), sight.print(&solid.quad))
                }
            };
            contents.ajar = contents.ajar.max(flight.opening());
            contents.flying.push(Flyer { solid, front });
        }
    }

    pub fn launcher_contents(&self, contents: &mut Contents, aimed: &Option<Aimed>) {
        let view = self.view_size();
        let launcher = &self.launcher;
        let pull = launcher.cards.iter().find_map(|card| card.pull.as_ref());
        let open = self.at_rolodex();
        let mut shows = Shows {
            rolodex: &launcher.rolodex,
            open,
            pointed: (open && launcher.pointing)
                .then(|| self.card_under_mouse())
                .flatten(),
            gone: pull.map(|(index, _)| *index),
        };
        let (m, faces) = (&mut contents.props, &mut contents.faces);
        if self.hands.shown() == Item::Rolodex && !self.arms.away() {
            let pose = self.arms.hold_rolodex(&self.camera, launcher.open, view);
            rolodex(m, faces, &pose, &shows);
        }
        let pose = self.arms.hold_rolodex(&self.camera, 1.0, view);
        if let Some(sunk) = launcher.sinking.and_then(|time| pose.sinking(time)) {
            shows.open = true;
            rolodex(m, faces, &sunk, &shows);
        }

        for card in &launcher.cards {
            let Some((rest, edge)) = self.card_rest(card) else {
                continue;
            };
            let face = |shape| card.face(shape, self.time());
            let size = self.card_size(card);
            if let Some((_, pull)) = &card.pull {
                let quad = pull.quad(&pose, &rest);
                let shape = vec2(quad.across.length(), quad.down.length());
                let edge = edge * pull.share() * shape.x / rest.across.length();
                backing(m, &quad, edge);
                faces.push((quad, face(shape)));
                continue;
            }
            match self.card_place(card) {
                // A monitor has a frame of its own.
                Some(_) if edge == 0.0 => {}
                Some(place) => contents.panes.push(Pane {
                    place,
                    texture: None,
                    mark: self.mark(card.id, aimed),
                }),
                None => backing(m, &rest, edge),
            }
            // It turns about its middle, but gets no nearer to the wall.
            let turned = (card.turned / TURN).min(1.0) * PI;
            let quad = Quad {
                across: rest.across * turned.cos().abs().max(0.02),
                ..rest
            };
            if turned < PI / 2.0 {
                faces.push((quad, face(size)));
            } else {
                let window = self.window(card.id);
                contents.leaves.push(Leaf {
                    quad,
                    texture: window.and_then(|w| w.picture.as_ref()).and_then(Flat::id),
                    framed: false,
                });
            }
        }
    }

    /// The Rolodex as it lies in the bag.
    pub fn lying_rolodex(&self, contents: &mut Contents, quad: &Quad) {
        let shows = Shows {
            rolodex: &self.launcher.rolodex,
            open: false,
            pointed: None,
            gone: None,
        };
        let pose = defenestrate_world::rolodex::Pose::lying(quad);
        rolodex(&mut contents.props, &mut contents.faces, &pose, &shows);
    }

    /// What is on this window's card, as long as its app has shown nothing.
    pub fn face_of(&self, id: Id) -> Option<Face> {
        let card = self.card(id)?;
        let drawn = self.window(card.id).is_some_and(|w| w.picture.is_some());
        (!drawn).then(|| card.face(self.card_size(card), self.time()))
    }
}
