//! The windows and files you have with you: one in your hands, the rest in your
//! bag. What the files are for is in `parcels.rs`. New
//! ones drop into it, where you see them in the corner of the picture.
//!
//! Hands know the window they hold by its number. Every other one whose spot is
//! `Spot::Carried` is in the bag. Cards from the Rolodex count as windows here.

use crate::{
    app::{App, Id, Subject},
    files::{called, start_of},
    launcher::descends,
    render::{Contents, Leaf, backing, hands as draw, leaf_edge, surface::Flat},
    sound::{Noise, passed},
    ticks,
    windows::{AppWindow, Spot},
};
use defenestrate_world::{
    bag::{ARRIVAL, Corner, DROP, RAISED, REST, STICKING_OUT, TIPS, WIDE},
    cabinet::FOLDER,
    hands::Item,
    room::Quad,
    workspace::RoomId,
};
use glam::{Vec2, vec3};
use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

/// How long something you asked for has to show up in your hands.
const PROMPT: Duration = Duration::from_secs(10);
/// How long a program that was there already has to open a terminal.
const SHARED: Duration = Duration::from_secs(5);
/// How long the news of a window stays.
const NEWS: Duration = Duration::from_secs(4);
/// Seconds between windows that fall in, should they come at once.
const APART: f32 = 0.3;
/// How fast the corner of the bag moves up and down, and when it starts to go
/// down again, in seconds after a window arrived.
const SPEED: f32 = 420.0;
const SINKS: f32 = 1.05;
/// Out of the picture, tips and all.
const HIDDEN: f32 = -TIPS - 6.0;

pub struct Luggage {
    /// In the order they became yours.
    order: Vec<Item>,
    /// The window you had to do with last.
    latest: Option<Id>,
    /// The same, if it may be a file.
    newest: Option<Item>,
    /// Those that fall into the bag, and for how many seconds. Less than
    /// nothing if they have yet to start.
    falling: Vec<(Item, f32)>,
    /// How far up the corner of the bag is.
    level: f32,
    news: Option<News>,
    asked: Vec<Asked>,
    /// Prompts that come to your hands as soon as those are free.
    prompts: Vec<Id>,
    /// A window we took for a terminal without being sure, and which.
    guess: Option<(Id, Guess)>,
    /// The terminal that is there when you start.
    pub first: Option<Program>,
}

impl Default for Luggage {
    fn default() -> Luggage {
        Luggage {
            order: Vec::new(),
            latest: None,
            newest: None,
            falling: Vec::new(),
            level: HIDDEN,
            news: None,
            asked: Vec::new(),
            prompts: Vec::new(),
            guess: None,
            first: None,
        }
    }
}

/// A program we started, whose window we wait for.
pub struct Program {
    pub pid: u32,
    pub since: Instant,
    /// When its process started, by the kernel's clock.
    started: Option<u64>,
}

impl Program {
    pub fn new(pid: u32) -> Program {
        Program {
            pid,
            since: ticks::now(),
            started: start_of(pid),
        }
    }

    pub fn owns(&self, pid: Option<u32>) -> bool {
        pid.is_some_and(|pid| descends(pid, self.pid))
    }

    /// Some terminals are one program with all the windows, which our command
    /// only asks for another. That was there before the command, or the bus started it
    /// for the command, and then it is none of ours.
    pub fn may_have_asked(&self, pid: Option<u32>) -> bool {
        // About a window that is nobody's there is nothing to guess.
        let Some(pid) = pid else {
            return false;
        };
        let older = start_of(pid).zip(self.started);
        let asked =
            older.is_none_or(|(theirs, ours)| theirs < ours) || !descends(pid, std::process::id());
        asked && ticks::since(self.since) < SHARED
    }
}

/// What we said last about new windows.
struct News {
    about: Vec<Id>,
    text: String,
    until: Instant,
}

enum Guess {
    /// The one that is there when you start.
    First(Program),
    Asked(Asked),
}

/// Something you opened yourself, which goes to your hands.
struct Asked {
    program: Program,
    token: String,
    terminal: bool,
}

/// A room's path, or only the end of it if that is long.
pub fn short(room: &RoomId) -> String {
    let all = called(room);
    match room.dir().and_then(Path::file_name) {
        Some(name) if all.chars().count() > 24 => format!("…/{}", name.display()),
        _ => all,
    }
}

/// What you have with you.
impl App {
    /// The windows you have with you, in the order of the wheel.
    pub fn luggage(&self) -> Vec<Id> {
        let windows = self.windows.iter();
        // One that has shown nothing yet is not there, unless its card is. Nor is a
        // prompt on its way to your hands.
        let there = |w: &&AppWindow| (w.seen || self.has_card(w.id)) && !self.is_coming_up(w.id);
        let windows = windows.filter(|w| w.spot == Spot::Carried && there(w));
        let mut all: Vec<Id> = windows.map(|w| w.id).chain(self.carried_cards()).collect();
        all.sort_by_key(|id| self.since(Item::Window(*id)));
        all
    }

    /// Which one of all it was to become yours.
    fn since(&self, item: Item) -> usize {
        let mut order = self.luggage.order.iter();
        order.position(|o| *o == item).unwrap_or(usize::MAX)
    }

    /// The windows and files you have with you, in the order of the wheel.
    pub fn belongings(&self) -> Vec<Item> {
        let windows = self.luggage().into_iter().map(Item::Window);
        let files = self.parcels.ids().map(Item::File);
        let keepsakes = self.keepsakes.ids().map(Item::Keepsake);
        let mut all: Vec<Item> = windows.chain(files).chain(keepsakes).collect();
        all.sort_by_key(|item| self.since(*item));
        all
    }

    /// Those that are in your bag.
    fn packed(&self) -> Vec<Item> {
        let held = self.hands.held();
        let mut all = self.belongings();
        all.retain(|item| *item != held);
        all
    }

    /// Of those, the one you had to do with last.
    pub fn newest(&self) -> Option<Item> {
        let packed = self.packed();
        let newest = self.luggage.newest.filter(|item| packed.contains(item));
        newest.or(packed.last().copied())
    }

    /// The shape of something you carry.
    pub fn shape(&self, item: Item) -> Vec2 {
        match item {
            Item::Window(id) => self.shape_of(id),
            Item::File(_) => FOLDER,
            Item::Keepsake(id) => self.keepsakes.shape(id),
            _ => Vec2::ONE,
        }
    }

    /// A file is yours from now on, and falls into your bag.
    pub fn pack(&mut self, item: Item) {
        self.luggage.order.push(item);
        self.luggage.newest = Some(item);
        self.fall_in(item);
    }

    /// See it fall, after what falls already.
    pub fn fall_in(&mut self, item: Item) {
        if self.filling().is_some() {
            // It is in there once you look.
            return;
        }
        let last = self.luggage.falling.iter().map(|(_, time)| *time);
        let start = last.fold(APART, f32::min) - APART;
        self.luggage.falling.push((item, start.min(0.0)));
    }

    /// What you hold, be it a window or a card that is to become one.
    pub fn in_hand(&self) -> Option<Id> {
        match self.hands.held() {
            Item::Window(id) => self.luggage().contains(&id).then_some(id),
            _ => None,
        }
    }

    /// Whether you hold a window or its card, or the trash can.
    pub fn hands_full(&self) -> bool {
        matches!(self.hands.held(), Item::Window(_)) || self.trash.in_hand()
    }

    /// The windows in your bag.
    pub fn bagged(&self) -> Vec<Id> {
        let held = self.hands.held();
        let mut all = self.luggage();
        all.retain(|id| Item::Window(*id) != held);
        all
    }

    /// The one in your bag that you had to do with last.
    pub fn latest(&self) -> Option<Id> {
        let bagged = self.bagged();
        let latest = self.luggage.latest.filter(|id| bagged.contains(id));
        latest.or(bagged.last().copied())
    }

    pub fn touched(&mut self, id: Id) {
        self.luggage.latest = Some(id);
        self.luggage.newest = Some(Item::Window(id));
    }

    /// You have this window with you from now on.
    pub fn carry(&mut self, id: Id) {
        let item = Item::Window(id);
        self.luggage.order.retain(|other| *other != item);
        self.luggage.order.push(item);
        self.touched(id);
        if let Some(window) = self.window_mut(id) {
            if matches!(window.spot, Spot::Display(_)) {
                // It was fullscreen there, and that was for the display.
                window.wishes = false;
            }
            window.spot = Spot::Carried;
        }
    }

    /// And straight in your hands.
    pub fn grab(&mut self, id: Id) {
        self.carry(id);
        self.hands.grab_window(id);
    }

    /// You do not carry this window any more. If you held it, the next thing
    /// comes up from below.
    pub fn lose_window(&mut self, id: Id) {
        self.lose(Item::Window(id));
    }

    /// The same for a file.
    pub fn lose(&mut self, item: Item) {
        if self.hands.lose(item) {
            self.arms.lower(true, f32::INFINITY);
        }
    }

    /// A window can stop being yours without closing, as when its app makes it
    /// another's dialog.
    pub fn check_luggage(&mut self) {
        let have = self.belongings();
        for item in [self.hands.held(), self.hands.shown()] {
            let passing = matches!(item, Item::Window(_) | Item::File(_) | Item::Keepsake(_));
            if passing && !have.contains(&item) {
                self.lose(item);
            }
        }
        self.luggage.falling.retain(|(item, _)| have.contains(item));
        self.empty_bag(&have);
        let carried = |item: &Item| {
            let own = |w: &&AppWindow| Item::Window(w.id) == *item;
            let window = self.windows.iter().find(own);
            have.contains(item) || window.is_some_and(|w| w.spot == Spot::Carried)
        };
        self.luggage.order.retain(carried);
    }

    /// A card gets the number of its window, or loses it again.
    pub fn renumber(&mut self, from: Id, to: Id) {
        self.hands.renumber(from, to);
        let luggage = &mut self.luggage;
        let (old, new) = (Item::Window(from), Item::Window(to));
        luggage.order.retain(|item| *item != new);
        luggage.falling.retain(|(item, _)| *item != new);
        let falling = luggage.falling.iter_mut().map(|(item, _)| item);
        let all = luggage.order.iter_mut().chain(falling);
        for item in all.chain(luggage.newest.as_mut()) {
            if *item == old {
                *item = new;
            }
        }
        if luggage.latest == Some(from) {
            luggage.latest = Some(to);
        }
        self.renumber_in_bag(from, to);
    }
}

/// Where a new window goes.
pub struct Place {
    /// The card that waits for it, which knows the rest.
    pub card: Option<Id>,
    pub room: RoomId,
    pub spot: Spot,
    pub asked: Option<Instant>,
}

/// New windows.
impl App {
    /// Where a window of this process goes, which came from that room.
    pub fn place_for(&mut self, pid: Option<u32>, from: &Option<RoomId>, id: Id) -> Place {
        let mut place = Place {
            // Only a card never has to guess.
            card: self.card_for(pid),
            room: self.room.id.clone(),
            spot: Spot::Carried,
            asked: None,
        };
        if place.card.is_some() {
            // That knows where to go.
        } else if self.is_first(pid, id) && from.as_ref().unwrap_or(&place.room).hangs_windows() {
            // On the roof and in the server room that one comes to your bag.
            place.room = from.clone().unwrap_or(place.room);
            place.spot = Spot::Wall(self.free_slot(&place.room));
        } else {
            place.asked = self.asked_for(pid, id);
            if place.asked.is_none() && self.is_for_tablet(pid, id) {
                place.spot = Spot::Tablet;
            }
        }
        place
    }

    /// Start a program for you, so that its window comes to your hands.
    pub fn ask_for(&mut self, command: Command, terminal: bool) -> bool {
        let token = self.protocols.token();
        let dir = self.dir_for_apps();
        let Some(pid) = self.launch_in(command, &dir, Some(&token)) else {
            self.protocols.forget(&token);
            return false;
        };
        self.luggage.asked.push(Asked {
            program: Program::new(pid),
            token,
            terminal,
        });
        true
    }

    /// This program, which runs already, may open a window for you.
    pub fn expect(&mut self, pid: u32, token: String) {
        self.luggage.asked.push(Asked {
            program: Program::new(pid),
            token,
            terminal: false,
        });
    }

    /// Whether this process has the window you asked for, and since when.
    fn asked_for(&mut self, pid: Option<u32>, id: Id) -> Option<Instant> {
        self.forget_late();
        let asked = &self.luggage.asked;
        let own = asked.iter().position(|asked| asked.program.owns(pid));
        let shared = |asked: &Asked| asked.terminal && asked.program.may_have_asked(pid);
        if let Some(index) = own {
            return Some(self.answered(index).program.since);
        }
        let index = asked.iter().position(shared)?;
        let asked = self.answered(index);
        let since = asked.program.since;
        self.luggage.guess = Some((id, Guess::Asked(asked)));
        Some(since)
    }

    fn answered(&mut self, index: usize) -> Asked {
        let asked = self.luggage.asked.remove(index);
        self.protocols.forget(&asked.token);
        asked
    }

    fn forget_late(&mut self) {
        let late = |asked: &mut Asked| ticks::since(asked.program.since) > PROMPT;
        for asked in self.luggage.asked.extract_if(.., late) {
            self.protocols.forget(&asked.token);
        }
    }

    /// An app shows what we gave it when you asked for this window.
    pub fn answers_you(&mut self, token: &str, id: Id) {
        self.forget_late();
        let asked = &self.luggage.asked;
        let Some(index) = asked.iter().position(|asked| asked.token == token) else {
            return;
        };
        let since = self.answered(index).program.since;
        if let Some(window) = self.window_mut(id) {
            window.asked = Some(since);
        }
        let ready = self.window(id).is_some_and(|w| w.seen);
        if ready && self.bagged().contains(&id) && self.can_hand_over(id) {
            self.hand_over(id);
        }
    }

    /// Whether this is the terminal you start with.
    fn is_first(&mut self, pid: Option<u32>, id: Id) -> bool {
        let Some(first) = &self.luggage.first else {
            return false;
        };
        let own = first.owns(pid);
        if !own && !first.may_have_asked(pid) {
            return false;
        }
        let first = self.luggage.first.take().map(Guess::First);
        self.luggage.guess = first.filter(|_| !own).map(|first| (id, first));
        true
    }

    /// This window is no terminal, whatever we took it for. Then that is still to come.
    /// True if we did.
    pub fn mistook(&mut self, id: Id) -> bool {
        let on_tablet = self.is_guess(id);
        self.not_for_tablet(id);
        let guess = self.luggage.guess.take_if(|(guess, _)| *guess == id);
        let Some((_, guess)) = guess else {
            return on_tablet;
        };
        match guess {
            Guess::First(first) => self.luggage.first = Some(first),
            Guess::Asked(asked) => self.luggage.asked.push(asked),
        }
        if let Some(window) = self.window_mut(id) {
            window.asked = None;
        }
        true
    }

    /// Whether you wait for this window with your hands free.
    fn can_hand_over(&self, id: Id) -> bool {
        let asked = self.window(id).and_then(|w| w.asked);
        asked.is_some_and(|since| ticks::since(since) < PROMPT)
            && !self.hands_full()
            && self.focus.on().is_none()
            && self.trip.is_none()
            && !self.outside()
            && !self.ending()
    }

    pub fn hand_over(&mut self, id: Id) {
        self.luggage
            .falling
            .retain(|(falling, _)| *falling != Item::Window(id));
        self.carry(id);
        self.take(Item::Window(id));
    }

    /// A new window has something to show, and no card to show it on.
    pub fn arrived(&mut self, id: Id) {
        self.stale = true;
        if self.window(id).is_some_and(|w| w.prompt) {
            self.luggage.prompts.push(id);
            if !self.outside()
                && let Some(text) = self.see_to_prompts()
            {
                self.tell_of(vec![id], text);
            }
            return;
        }
        if self.can_hand_over(id) {
            return self.hand_over(id);
        }
        self.carry(id);
        if self.outside() {
            // Nobody may see that. The bag shows it once you are back.
            return;
        }
        if self.focus.on() == Some(&Subject::Bag) {
            return self.drop_in(Item::Window(id));
        }
        self.fall_in(Item::Window(id));

        let now = ticks::now();
        let before = self.luggage.news.take_if(|news| news.until > now);
        let mut about = before.map_or(Vec::new(), |news| news.about);
        // A prompt is not in there.
        let bagged = self.bagged();
        about.retain(|id| bagged.contains(id));
        about.push(id);
        let text = self.in_bag(&about);
        self.tell_of(about, text);
    }

    fn tell_of(&mut self, about: Vec<Id>, text: String) {
        self.notice_for(text.clone(), NEWS);
        self.luggage.news = Some(News {
            about,
            text,
            until: ticks::now() + NEWS,
        });
    }

    /// Say no more that this window is in your bag or in your hands: it is another's
    /// dialog.
    pub fn no_news(&mut self, id: Id) {
        self.luggage.prompts.retain(|prompt| *prompt != id);
        let about = |news: &mut News| news.about.contains(&id);
        let Some(mut news) = self.luggage.news.take_if(about) else {
            return;
        };
        let said = |(text, _): &mut (String, Instant)| *text == news.text;
        if self.notice.take_if(said).is_none() {
            return;
        }
        news.about.retain(|other| *other != id);
        if !news.about.is_empty() {
            let text = self.in_bag(&news.about);
            self.tell_of(news.about, text);
        }
    }

    /// What there is to say about windows that fell into your bag.
    fn in_bag(&self, about: &[Id]) -> String {
        // A window you type in gets Tab.
        let tab = if self.focused().is_none() {
            " (Tab)"
        } else {
            ""
        };
        if about.len() > 1 {
            format!("{} windows opened. They are in your bag{tab}", about.len())
        } else {
            let window = about.first().and_then(|id| self.window(*id));
            let title = window.map(|w| w.title()).unwrap_or_default();
            let from = window.and_then(|w| w.from.as_ref()).map(short);
            let from = from.map_or(String::new(), |from| format!(", from {from}"));
            format!("{title} opened{from}. It is in your bag{tab}")
        }
    }
}

/// Prompts: windows that only ask you something, and do not say about which other.
impl App {
    /// Whether it is on its way to your hands.
    pub fn is_coming_up(&self, id: Id) -> bool {
        self.luggage.prompts.contains(&id)
    }

    /// Whether your hands can change what they hold, whatever you type in.
    fn may_hand_prompts(&self) -> bool {
        // Those you hold up, or choose from, yourself.
        let chosen = self.raised()
            || matches!(
                self.focus.on(),
                Some(
                    Subject::Raised
                        | Subject::Rolodex
                        | Subject::Bag
                        | Subject::Folder
                        | Subject::Print
                )
            );
        !chosen
            && self.trip.is_none()
            && !self.outside()
            && !self.asleep()
            && !self.ending()
            && !self.trash.busy()
    }

    /// Have the prompts that wait in your hands, if those are free, and say so or how
    /// to get there.
    pub fn see_to_prompts(&mut self) -> Option<String> {
        let waiting = |id: &Id| {
            let window = self.window(*id);
            window.is_some_and(|w| w.spot == Spot::Carried)
        };
        let waiting: Vec<Id> = (self.luggage.prompts.iter().copied())
            .filter(waiting)
            .collect();
        let last = self.window(*waiting.last()?)?.own_title();
        let last = last.filter(|title| !title.trim().is_empty());
        let last = last.unwrap_or_else(|| "A question".into());
        if !self.may_hand_prompts() {
            self.luggage.prompts = waiting;
            let said = self.focus.on().is_some() && !self.ending();
            return said
                .then(|| format!("{last} opened. Once you are done here it is in your hands"));
        }
        self.luggage.prompts.clear();
        self.put_can_back();
        for id in waiting {
            // What you held goes into the bag, also if that was a prompt.
            self.carry(id);
            self.take(Item::Window(id));
        }
        Some(if let None | Some(Subject::Ladder) = self.focus.on() {
            format!("{last} is in your hands. Right-click to use it")
        } else {
            format!("{last} is in your hands")
        })
    }
}

/// The corner of the bag.
impl App {
    fn corner(&self) -> Corner {
        Corner::new(&self.camera, self.view_size(), self.luggage.level)
    }

    /// Where the corner belongs right now.
    fn corner_level(&self) -> f32 {
        if self.bag.is_some() {
            return HIDDEN;
        }
        if self.filling().is_some() {
            return HIDDEN;
        }
        if self.luggage.falling.iter().any(|(_, time)| *time < SINKS) {
            return RAISED;
        }
        let looking = self.looking_through().is_some();
        if self.packed().is_empty() || self.ending() || looking {
            return HIDDEN;
        }
        match self.focus.on() {
            None | Some(Subject::Raised | Subject::Rolodex) => REST,
            Some(Subject::Window(_)) => self.beside_window(),
            Some(_) => HIDDEN,
        }
    }

    /// How much room there is to the left of the window you type in and below
    /// it, in a picture 1280 wide. A menu may hang lower than its window.
    pub fn below_window(&self) -> Option<(f32, f32)> {
        let window = self.focused()?;
        // Its frame, and a little air.
        const EDGE: f32 = 26.0;
        let view = self.view_size();
        let seen = self.eye().view_projection(view);
        let place = self.face(window);
        let high = window.window.geometry().size.h.max(1);
        let ends = window.menus.iter().map(|m| m.at.loc.y + m.at.size.h);
        let foot = ends.fold(high, i32::max) as f32 / high as f32;
        let foot = seen.project_point3(place.point(glam::vec2(0.0, foot)));
        let units = vec3(foot.x + 1.0, foot.y + 1.0, 0.0) * 640.0;
        Some((units.x - EDGE, units.y * view.y / view.x - EDGE))
    }

    /// As far up as it gets without covering what you type in.
    fn beside_window(&self) -> f32 {
        match self.below_window() {
            Some((left, below)) if left <= WIDE => (below - TIPS).clamp(HIDDEN, REST),
            _ => REST,
        }
    }

    /// Move it on by `dt` seconds.
    pub fn work_luggage(&mut self, dt: f32) {
        if !self.luggage.prompts.is_empty()
            && self.may_hand_prompts()
            && let Some(text) = self.see_to_prompts()
        {
            let about = self.in_hand().into_iter().collect();
            self.tell_of(about, text);
        }
        if self.bag.is_some() {
            self.luggage.falling.clear();
        }
        for (_, time) in &mut self.luggage.falling {
            *time += dt;
            if passed(*time, dt, DROP) {
                self.sounds.play(Noise::BagIn);
            }
        }
        self.luggage.falling.retain(|(_, time)| *time < ARRIVAL);
        let (to, by) = (self.corner_level(), SPEED * dt);
        let level = &mut self.luggage.level;
        *level += (to - *level).clamp(-by, by);
    }

    pub fn unpacking(&self) -> bool {
        !self.luggage.falling.is_empty() || self.luggage.level != self.corner_level()
    }

    /// Those that stick out of the bag, the newest last.
    fn sticking_out(&self) -> Vec<Item> {
        let mut all = self.packed();
        let falling = &self.luggage.falling;
        // Until it is in there.
        all.retain(|item| {
            let time = falling.iter().find(|(falling, _)| falling == item);
            time.is_none_or(|(_, time)| self.corner().falling(*time, Vec2::ONE).is_none())
        });
        all.split_off(all.len().saturating_sub(STICKING_OUT))
    }

    /// Where you see a window that is in your bag, if you do.
    pub fn bagged_quad(&self, id: Id, shape: Vec2) -> Option<Quad> {
        if self.bag.is_some() {
            return self.lying_quad(id);
        }
        let falling = self
            .luggage
            .falling
            .iter()
            .find(|(f, _)| *f == Item::Window(id));
        if let Some(quad) = falling.and_then(|(_, time)| self.corner().falling(*time, shape)) {
            return Some(quad);
        }
        let out = self.sticking_out();
        let index = out.iter().position(|other| *other == Item::Window(id));
        // It hops out of the bag even if that is out of sight.
        Some(
            self.corner()
                .sticking(index.unwrap_or(0), out.len().max(1), shape),
        )
    }

    pub fn luggage_contents(&self, contents: &mut Contents) {
        if self.luggage.level <= HIDDEN || self.bag.is_some() {
            return;
        }
        let corner = self.corner();
        draw::corner(&mut contents.props, &corner);
        let out = self.sticking_out();
        for (index, item) in out.iter().enumerate() {
            let quad = corner.sticking(index, out.len(), self.shape(*item));
            self.show_carried(contents, *item, quad);
        }
        for (item, time) in &self.luggage.falling {
            if let Some(quad) = corner.falling(*time, self.shape(*item)) {
                self.show_carried(contents, *item, quad);
            }
        }
    }

    /// Draw a window you carry, or the card in its place, or a file.
    pub fn show_carried(&self, contents: &mut Contents, item: Item, quad: Quad) {
        let id = match item {
            Item::Window(id) => id,
            Item::File(id) => {
                let face = self.file_face(id);
                return contents.faces.extend(face.map(|face| (quad, face)));
            }
            Item::Keepsake(id) => {
                if let Some(sight) = self.keepsakes.sight(id) {
                    sight.show(contents, quad);
                }
                return;
            }
            _ => return,
        };
        if let Some(face) = self.face_of(id) {
            backing(&mut contents.props, &quad, leaf_edge(&quad));
            contents.faces.push((quad, face));
            return;
        }
        let picture = self.window(id).and_then(|w| w.picture.as_ref());
        contents.leaves.push(Leaf {
            quad,
            texture: picture.and_then(Flat::id),
            framed: true,
        });
    }
}
