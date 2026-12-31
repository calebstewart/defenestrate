//! Going through the trash and emptying it: with the can in your arms, or on the
//! floor in front of it. What that does on disk is in `disk/trash.rs`.
//!
//! The can holds what the last look at the disks found, and each thing keeps its
//! number from one look to the next. Only two things here delete anything: a click
//! on the window with the can in your arms, and "Delete forever" on a paper.

use crate::{
    app::{App, Subject},
    disk::{
        Control, Trouble,
        trash::{Key, Kind as Is, Listing, Mounts, News, Scanner, Thing, Weight},
    },
    files::pretty,
    parcels::plain,
    properties,
    render::{
        Contents, Sign,
        lift::grouped,
        rolodex::Face,
        text::Text,
        trash::{self as draw, Button, Kind, MOTH, Sheet, button_at},
    },
    sound::Noise,
};
use defenestrate_world::{
    aim::onto,
    apps::data_dirs,
    cabinet::spread,
    hands::{Item, between},
    room::Quad,
    trash::{Ball, FALLING, Pile, Pose, Shake, Toss, lying_can},
};
use glam::{Vec3, vec2, vec3};
use jiff::{ZonedDateTime, civil::DateTime};
use rustix::fs::inotify::{self, CreateFlags};
use smithay::reexports::calloop::{
    Interest, LoopHandle, Mode, PostAction, channel,
    generic::Generic,
    timer::{TimeoutAction, Timer},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsStr,
    io,
    os::fd::AsFd,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

const KEY_ESC: u32 = 1;
const KEY_ENTER: u32 = 28;
const KEY_SPACE: u32 = 57;
const KEY_KEYPAD_ENTER: u32 = 96;
const KEY_UP: u32 = 103;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_DOWN: u32 = 108;

/// Changes come in bursts.
const SETTLE: Duration = Duration::from_millis(150);
/// Papers on the floor at most. The rest stays in the can.
const MOST: usize = 500;
/// Seconds for the can to get where it goes.
const MOVE: f32 = 0.3;
/// Seconds for a paper to be smoothed out, and until its buttons do something: no
/// double click deletes anything.
const SMOOTH: f32 = 0.22;
const CAREFUL: f32 = 0.5;
/// How much nearer the paper you point at is, so that nothing covers it.
const NEARER: f32 = 0.35;

/// Where the can belongs right now.
#[derive(Clone, Copy, PartialEq)]
enum Stance {
    Spot,
    Arms,
    Floor,
}

struct Carrying {
    /// How far from the window you may get.
    leash: f32,
    /// What was in it when you picked it up. Nothing else goes.
    what: Vec<Thing>,
}

struct Shaking {
    shake: Shake,
    /// How many there were, and which of those you see are large.
    count: usize,
    kinds: Vec<Kind>,
    /// What came of it, if that is known before you are done.
    came: Option<String>,
}

struct Floor {
    pile: Pile,
    picked: Option<u32>,
    /// The wheel picked it, not the mouse.
    by_wheel: bool,
    open: Option<Open>,
    /// Seconds since it was tipped out.
    time: f32,
}

/// The paper smoothed out in front of you.
struct Open {
    id: u32,
    from: Vec3,
    time: f32,
    says: Option<String>,
    /// It is on its way back.
    leaving: bool,
}

struct Tossing {
    toss: Toss,
    id: u32,
    kind: Kind,
    came: Option<Result<String, String>>,
}

/// What the worker was told to delete.
enum Job {
    All {
        keys: HashSet<Key>,
        control: Arc<Control>,
    },
    One {
        id: u32,
        thing: Box<Thing>,
    },
}

pub struct Trash {
    scanner: Scanner,
    /// Counts the looks at the disks. What was seen before a change counts no more.
    looks: u64,
    since: u64,
    listed: bool,
    pending: bool,
    /// What was trashed last comes first.
    things: Vec<(u32, Thing)>,
    next: u32,
    silent: usize,
    /// Of directories. Missing while they are being added up.
    weights: HashMap<Key, Option<Weight>>,
    jobs: VecDeque<Job>,
    /// On their way out, so no longer to be seen.
    going: HashSet<Key>,
    restoring: Vec<(u32, Thing)>,
    stance: Stance,
    from: Pose,
    moved: f32,
    carrying: Option<Carrying>,
    shaking: Option<Shaking>,
    floor: Option<Floor>,
    tossing: Option<Tossing>,
    /// How often it was tipped out.
    tips: u64,
}

fn things(count: usize) -> String {
    match count {
        1 => "1 thing".into(),
        count => format!("{} things", grouped(count)),
    }
}

/// A date as people say it.
fn day(when: DateTime, now: DateTime) -> String {
    let time = when.strftime("%H:%M");
    if when.date() == now.date() {
        format!("today, {time}")
    } else if now.date().yesterday().is_ok_and(|day| when.date() == day) {
        format!("yesterday, {time}")
    } else if when.year() == now.year() {
        when.strftime("%-d %B, %H:%M").to_string()
    } else {
        when.strftime("%-d %B %Y, %H:%M").to_string()
    }
}

/// A name that fits on a tag.
fn short(name: &str) -> String {
    let letters: Vec<char> = name.chars().collect();
    if letters.len() <= 24 {
        return name.into();
    }
    let part = |letters: &[char]| letters.iter().collect::<String>();
    format!(
        "{}…{}",
        part(&letters[..13]),
        part(&letters[letters.len() - 9..])
    )
}

fn name(thing: &Thing) -> String {
    thing.name.display().to_string()
}

/// The directory it was in.
fn dir(thing: &Thing) -> Option<&Path> {
    thing.origin.as_deref().and_then(Path::parent)
}

fn kind(thing: &Thing) -> Kind {
    match thing.kind {
        _ if thing.origin.is_none() => Kind::Lost,
        Is::Folder => Kind::Folder,
        Is::Link(_) => Kind::Link,
        Is::File | Is::Special => Kind::File,
    }
}

fn large(thing: &Thing) -> bool {
    thing.kind == Is::Folder
}

/// Whether this would be on a disk that is not there. Such are mounted in these
/// places, some of them in a directory for each user. Even the places may only
/// exist while something is mounted there.
fn unplugged(dir: &Path) -> bool {
    let missing = dir.ancestors().filter(|dir| !dir.exists()).last();
    let depth = |dir: &Path| dir.components().count();
    missing.is_some_and(|missing| {
        [("/run/media", 2), ("/media", 2), ("/mnt", 1)]
            .iter()
            .any(|&(place, levels)| {
                let place = Path::new(place);
                dir != place && dir.starts_with(place) && depth(missing) <= depth(place) + levels
            })
    })
}

/// Why it was not restored.
fn why_not_restored(thing: &Thing, trouble: &Trouble) -> String {
    let name = name(thing);
    let dir = dir(thing).unwrap_or(Path::new("/"));
    let from = pretty(dir);
    match trouble {
        Trouble::Taken => {
            format!("There is a {name} in {from} already. This one stays in the trash")
        }
        Trouble::NoFolder if unplugged(dir) => {
            format!("The disk {name} came from is not connected")
        }
        Trouble::NoFolder => format!("{from} is gone, so {name} has nowhere to go back to"),
        Trouble::NoNote => "Its note is missing, so nobody knows where to put it back".into(),
        Trouble::Across => {
            format!("{name} came from another disk. Restore it with your file manager")
        }
        Trouble::Gone => format!("{name} is no longer in the trash"),
        Trouble::Replaced => format!("That is a different {name} now. Look again"),
        Trouble::Kept => format!("{name} is back in {from}, but also still in the trash"),
        Trouble::Changed => format!("{name} changed on the way. Try again"),
        Trouble::NotCopyable => format!("{name} has nothing in it to copy to its own disk"),
        Trouble::Unsafe => format!("The disk of {from} cannot promise not to overwrite files"),
        Trouble::Stopped => format!("Stopped. {name} is still in the trash"),
        Trouble::Forbidden => "This run may not touch the trash: it was given no --mounts".into(),
        Trouble::Io(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            format!("You may not put files in {from}")
        }
        Trouble::Io(error) => format!("{name} stays in the trash: {}", plain(error)),
        Trouble::NoTrash | Trouble::Mounted | Trouble::Remains => {
            format!("{name} stays in the trash")
        }
    }
}

/// Why something was not deleted.
fn why_not_deleted(trouble: &Trouble) -> String {
    match trouble {
        Trouble::Replaced => "something else goes by that name now".into(),
        Trouble::Mounted => "another disk is mounted in there".into(),
        Trouble::Unsafe => "that disk cannot do it safely".into(),
        Trouble::Stopped => "it was stopped".into(),
        Trouble::Forbidden => "this run was given no --mounts".into(),
        Trouble::Io(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            "you may not delete that".into()
        }
        Trouble::Io(error) => plain(error),
        _ => "it stays in the trash".into(),
    }
}

/// What became of `all` things that were to go for good.
fn emptied(all: usize, kept: &[(Key, Trouble)]) -> String {
    let count = |which: fn(&Trouble) -> bool| kept.iter().filter(|(_, why)| which(why)).count();
    let earlier = count(|why| matches!(why, Trouble::Gone));
    let remains = count(|why| matches!(why, Trouble::Remains));
    let left = kept.len() - earlier - remains;
    let done = all - earlier - left;
    let are = |count| if count == 1 { "is" } else { "are" };
    if done == 0 && left == 0 {
        return "Another program emptied the trash already".into();
    }
    let mut text = if done == 0 {
        "Nothing is gone".into()
    } else {
        format!("{} {} gone for good", things(done), are(done))
    };
    if remains > 0 {
        let some = grouped(remains);
        text = format!("{text}, but some of {some} still takes up room");
    }
    let stays = |why: &Trouble| !matches!(why, Trouble::Gone | Trouble::Remains);
    if let Some((_, why)) = kept.iter().find(|(_, why)| stays(why)) {
        let some = grouped(left);
        text = format!("{text}. {some} would not go: {}", why_not_deleted(why));
    }
    text
}

impl Trash {
    pub fn new(events: LoopHandle<'static, App>, mounts: Mounts) -> anyhow::Result<Trash> {
        let failed = |e: String| anyhow::anyhow!("event loop: {e}");
        let watch = inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC)?;
        let source = Generic::new(watch.try_clone()?, Interest::READ, Mode::Level);
        let timer = events.clone();
        events
            .insert_source(source, move |_, fd, app: &mut App| {
                let mut buffer = [0u8; 4096];
                while matches!(rustix::io::read(fd.as_fd(), &mut buffer), Ok(1..)) {}
                app.trash.soon(&timer);
                Ok(PostAction::Continue)
            })
            .map_err(|e| failed(e.to_string()))?;
        let (sender, news) = channel::channel::<News>();
        events
            .insert_source(news, |event, _, app| match event {
                channel::Event::Msg(News::Listed(listing)) => app.found(listing),
                channel::Event::Msg(News::Weighed(key, weight)) => {
                    app.trash.weights.insert(key, Some(weight));
                    app.stale = true;
                }
                channel::Event::Closed => {}
            })
            .map_err(|e| failed(e.to_string()))?;
        let scanner = Scanner::new(mounts, watch, move |news| {
            // Nobody listens any more once we quit.
            let _ = sender.send(news);
        })?;
        Ok(Trash {
            scanner,
            looks: 0,
            since: 0,
            listed: false,
            pending: false,
            things: Vec::new(),
            next: 0,
            silent: 0,
            weights: HashMap::new(),
            jobs: VecDeque::new(),
            going: HashSet::new(),
            restoring: Vec::new(),
            stance: Stance::Spot,
            from: Pose::upright(),
            moved: 1.0,
            carrying: None,
            shaking: None,
            floor: None,
            tossing: None,
            tips: 0,
        })
    }

    /// See what is in the trash.
    pub fn look(&mut self) {
        self.looks += 1;
        self.scanner.look(self.looks);
    }

    /// The same, but only once whoever changes it pauses.
    fn soon(&mut self, events: &LoopHandle<'static, App>) {
        // While we empty it we know what goes on, and look when that is done.
        if self.pending || self.emptying().is_some() {
            return;
        }
        let set = events.insert_source(Timer::from_duration(SETTLE), |_, _, app| {
            app.trash.pending = false;
            app.trash.look();
            TimeoutAction::Drop
        });
        self.pending = set.is_ok();
    }

    /// Something was done to it, so what was seen until now is out of date.
    fn changed(&mut self) {
        self.since = self.looks + 1;
        self.look();
    }

    /// All that is in it, but for what is on its way out.
    fn inside(&self) -> impl DoubleEndedIterator<Item = &(u32, Thing)> {
        let going = &self.going;
        self.things.iter().filter(|(_, t)| !going.contains(&t.key))
    }

    fn get(&self, id: u32) -> Option<&Thing> {
        self.inside().find(|(own, _)| *own == id).map(|(_, t)| t)
    }

    /// How many are left to delete, if all of it goes.
    fn emptying(&self) -> Option<u64> {
        let all = self.jobs.iter().filter_map(|job| match job {
            Job::All { keys, control } => Some(control.left().min(keys.len() as u64)),
            Job::One { .. } => None,
        });
        all.reduce(|a, b| a + b)
    }

    /// Whether the can is in your arms.
    pub fn in_hand(&self) -> bool {
        self.carrying.is_some() || self.shaking.as_ref().is_some_and(|s| s.shake.busy())
    }

    /// Whether your arms are busy with it or with what was in it.
    pub fn in_arms(&self) -> bool {
        self.in_hand() || self.stance == Stance::Floor
    }

    /// Whether you are shaking it out or tossing something, and all else waits.
    pub fn busy(&self) -> bool {
        self.shaking.as_ref().is_some_and(|s| s.shake.busy())
            || self.tossing.as_ref().is_some_and(|t| t.toss.busy())
    }

    pub fn moving(&self) -> bool {
        self.moved < 1.0
            || self.shaking.is_some()
            || self.tossing.is_some()
            || !self.jobs.is_empty()
            || self.floor.as_ref().is_some_and(|floor| {
                let open = floor.open.as_ref();
                floor.pile.moving()
                    || self.stance != Stance::Floor
                    || open.is_some_and(|open| open.time < CAREFUL)
                    || (floor.pile.is_empty() && floor.time < MOTH)
            })
    }

    /// What keeps you from logging out, if the trash does.
    pub fn unfinished(&self) -> Option<String> {
        if self.emptying().is_some() {
            return Some("The trash is still being emptied".into());
        }
        if let Some(Job::One { thing, .. }) = self.jobs.front() {
            return Some(format!("{} is still being deleted", name(thing)));
        }
        let (_, thing) = self.restoring.first()?;
        Some(format!("{} is still on its way back", name(thing)))
    }

    /// Add up the directories nobody has added up yet.
    fn weigh(&mut self) {
        for (_, thing) in &self.things {
            if thing.kind == Is::Folder && !self.weights.contains_key(&thing.key) {
                self.weights.insert(thing.key.clone(), None);
                self.scanner.weigh(thing.clone());
            }
        }
    }

    fn size(&self, thing: &Thing) -> Option<u64> {
        match self.weights.get(&thing.key) {
            Some(Some(weight)) => Some(weight.bytes),
            _ => thing.size,
        }
    }

    fn silence(&self) -> Option<String> {
        match self.silent {
            0 => None,
            1 => Some("One disk does not answer, so its trash is left out".into()),
            n => Some(format!(
                "{n} disks do not answer, so their trash is left out"
            )),
        }
    }
}

/// The can.
impl App {
    fn stand_can(&mut self, stance: Stance) {
        self.trash.from = self.can_pose();
        self.trash.moved = 0.0;
        self.trash.stance = stance;
        self.stale = true;
    }

    fn can_pose(&self) -> Pose {
        let trash = &self.trash;
        if let Some(shaking) = trash.shaking.as_ref().filter(|s| s.shake.busy()) {
            return shaking.shake.pose(&self.room);
        }
        let to = match trash.stance {
            Stance::Spot => Pose::upright(),
            Stance::Arms => Pose::held(&self.camera, &self.arms),
            Stance::Floor => Pose::lying(),
        };
        Pose::between(&trash.from, &to, trash.moved)
    }

    /// Pick the can up. That alone does nothing to what is in it.
    pub fn lift_can(&mut self) {
        let what: Vec<Thing> = self.trash.inside().map(|(_, t)| t.clone()).collect();
        if what.is_empty() {
            let hint = self.trash_hint();
            return self.notice(hint);
        }
        if let Some(id) = self.file_in_hand() {
            self.hands.stow();
            self.fall_in(Item::File(id));
        }
        self.sounds.play(Noise::Can);
        self.trash.carrying = Some(Carrying {
            leash: self.room.leash(&self.camera),
            what,
        });
        self.notice = None;
        self.trash.weigh();
        self.stand_can(Stance::Arms);
    }

    /// Back to its spot, if you have it.
    pub fn put_can_back(&mut self) {
        if self.trash.carrying.take().is_some() {
            if let Some(can) = self.room.trash() {
                self.hear(Noise::Can, can.top());
            }
            self.stand_can(Stance::Spot);
        }
    }

    /// Shake it out of the window. This deletes what was in it for good.
    pub fn empty_out(&mut self) {
        let from = self.can_pose();
        let Some(Carrying { what, .. }) = self.trash.carrying.take() else {
            return;
        };
        self.sounds.play(Noise::Shake);
        let keys: HashSet<Key> = what.iter().map(|thing| thing.key.clone()).collect();
        self.trash.going.extend(keys.iter().cloned());
        self.trash.shaking = Some(Shaking {
            shake: Shake::new(&self.camera, from),
            count: what.len(),
            kinds: what.iter().take(FALLING).map(kind).collect(),
            came: None,
        });
        self.trash.stance = Stance::Spot;
        self.trash.moved = 1.0;
        let control = self.parcels.erase(what);
        self.trash.jobs.push_back(Job::All { keys, control });
        self.stale = true;
    }

    /// The worker is done deleting.
    pub fn erased(&mut self, all: usize, kept: Vec<(Key, Trouble)>) {
        self.stale = true;
        // Out of the trash, even if not all of it is gone.
        let gone = |why: &Trouble| matches!(why, Trouble::Gone | Trouble::Remains);
        let stays: HashSet<&Key> = kept
            .iter()
            .filter(|(_, why)| !gone(why))
            .map(|(key, _)| key)
            .collect();
        let trash = &mut self.trash;
        match trash.jobs.pop_front() {
            Some(Job::All { keys, .. }) => {
                trash
                    .things
                    .retain(|(_, t)| !keys.contains(&t.key) || stays.contains(&t.key));
                trash.going.retain(|key| !keys.contains(key));
                trash.changed();
                let text = emptied(all, &kept);
                match trash.shaking.as_mut().filter(|s| s.shake.busy()) {
                    Some(shaking) => shaking.came = Some(text),
                    None => self.tell(text),
                }
            }
            Some(Job::One { id, thing }) => {
                trash.going.remove(&thing.key);
                let name = name(&thing);
                let result = match kept.first() {
                    None | Some((_, Trouble::Gone)) => Ok(format!("{name} is gone for good")),
                    Some((_, Trouble::Remains)) => Ok(format!(
                        "{name} is out of the trash, but some of it still takes up room"
                    )),
                    Some((_, why)) => Err(format!("{name} would not go: {}", why_not_deleted(why))),
                };
                if result.is_ok() {
                    trash.things.retain(|(_, t)| t.key != thing.key);
                }
                trash.changed();
                let tossing = trash.tossing.as_mut();
                match tossing.filter(|t| t.id == id && t.toss.busy()) {
                    Some(tossing) => tossing.came = Some(result),
                    None => self.tossed(id, result),
                }
            }
            None => {}
        }
    }

    /// A paper is gone, or comes back in through the window.
    fn tossed(&mut self, id: u32, result: Result<String, String>) {
        if result.is_err()
            && let Some(large) = self.trash.get(id).map(large)
            && let Some(floor) = &mut self.trash.floor
        {
            floor.pile.add(id, large, Some(vec3(4.9, 1.7, -2.2)));
        }
        let (Ok(text) | Err(text)) = result;
        self.tell(text);
    }

    /// What there is in the trash now.
    fn found(&mut self, listing: Listing) {
        let trash = &mut self.trash;
        if listing.asked < trash.since {
            return;
        }
        self.stale = true;
        trash.listed = true;
        trash.silent = listing.silent;
        let mut known: HashMap<Key, u32> = HashMap::new();
        known.extend(trash.things.drain(..).map(|(id, t)| (t.key, id)));
        let mut new = Vec::new();
        for thing in listing.things {
            let id = known.remove(&thing.key).unwrap_or_else(|| {
                trash.next += 1;
                new.push((trash.next, large(&thing)));
                trash.next
            });
            trash.things.push((id, thing));
        }
        let missing = known;
        trash.weights.retain(|key, _| !missing.contains_key(key));
        let mut lost = None;
        if let Some(floor) = &mut trash.floor {
            for id in missing.values() {
                floor.pile.take(*id);
                let open = floor.open.take_if(|open| open.id == *id && !open.leaving);
                lost = lost.or(open);
            }
            for (id, large) in new.into_iter().rev() {
                if floor.pile.len() < MOST {
                    floor.pile.add(id, large, None);
                }
            }
        }
        let mut emptied = false;
        if let Some(carrying) = &mut trash.carrying {
            carrying
                .what
                .retain(|thing| !missing.contains_key(&thing.key));
            emptied = carrying.what.is_empty();
        }
        if trash.floor.is_some() || trash.carrying.is_some() {
            trash.weigh();
        }
        if emptied {
            self.put_can_back();
            self.tell("Another program emptied the trash".into());
        } else if lost.is_some() {
            self.tell("That is no longer in the trash".into());
        }
    }

    /// Another room has another can, with the same in it.
    pub fn leave_trash(&mut self) {
        let trash = &mut self.trash;
        trash.carrying = None;
        trash.floor = None;
        trash.stance = Stance::Spot;
        trash.moved = 1.0;
        let shaking = trash.shaking.take();
        let tossing = trash.tossing.take();
        trash.look();
        if let Some(text) = shaking.and_then(|shaking| shaking.came) {
            self.tell(text);
        }
        if let Some((id, came)) = tossing.and_then(|t| Some((t.id, t.came?))) {
            self.tossed(id, came);
        }
    }

    /// Move all of that on by `dt` seconds.
    pub fn work_trash(&mut self, dt: f32) {
        self.trash.moved = (self.trash.moved + dt / MOVE).min(1.0);
        if let Some(carrying) = &self.trash.carrying {
            let strayed = self.room.from_window(&self.camera) > carrying.leash;
            let elsewhere = self.trip.is_some() || self.focus.on().is_some();
            if strayed || elsewhere {
                self.put_can_back();
            }
            if strayed {
                self.notice("You stepped away, so the can is back in its spot");
            }
        }
        self.work_shake(dt);
        self.work_toss(dt);
        self.work_floor(dt);
    }

    fn work_shake(&mut self, dt: f32) {
        let Some(shaking) = &mut self.trash.shaking else {
            return;
        };
        let busy = shaking.shake.busy();
        let on = shaking.shake.advance(dt);
        if busy {
            self.camera = shaking.shake.camera();
        }
        let came = if shaking.shake.busy() {
            None
        } else {
            shaking.came.take()
        };
        if !on {
            self.trash.shaking = None;
        }
        if let Some(text) = came {
            self.notice_for(text, Duration::from_secs(4));
        }
    }

    fn work_toss(&mut self, dt: f32) {
        let Some(tossing) = &mut self.trash.tossing else {
            return;
        };
        let (busy, thrown) = (tossing.toss.busy(), tossing.toss.thrown());
        let on = tossing.toss.advance(dt);
        if tossing.toss.thrown() && !thrown {
            self.sounds.play(Noise::Throw);
        }
        if busy {
            self.camera = tossing.toss.camera();
        }
        let over = busy && !tossing.toss.busy();
        let came = if over { tossing.came.take() } else { None };
        let id = tossing.id;
        if !on {
            self.trash.tossing = None;
        }
        if let Some(came) = came {
            self.tossed(id, came);
        }
        if over {
            // The picture may have another shape by now.
            self.keep_snapped();
        }
    }

    fn work_floor(&mut self, dt: f32) {
        let looking = self.focus.on() == Some(&Subject::Floor);
        if !looking && self.trash.stance == Stance::Floor {
            // You stood up.
            self.sounds.play(Noise::Can);
            self.stand_can(Stance::Spot);
            if let Some(floor) = &mut self.trash.floor {
                floor.open = None;
                floor.picked = None;
                floor.pile.gather();
            }
        }
        let Some(floor) = &mut self.trash.floor else {
            return;
        };
        floor.time += dt;
        floor.pile.advance(dt);
        if let Some(open) = &mut floor.open {
            open.time += dt;
        }
        if floor.pile.gathered() {
            self.trash.floor = None;
        } else if looking {
            self.point_at_floor_again();
        }
    }
}

/// On the floor.
impl App {
    /// Squat in front of the can and tip it out.
    pub fn tip_out(&mut self) {
        let papers = self.trash.inside().take(MOST);
        let papers: Vec<_> = papers.map(|(id, t)| (*id, large(t))).collect();
        self.trash.tips += 1;
        self.sounds.play(Noise::Tip);
        self.trash.floor = Some(Floor {
            pile: Pile::tip(papers, self.trash.tips),
            picked: None,
            by_wheel: false,
            open: None,
            time: 0.0,
        });
        self.trash.weigh();
        // For a disk that was plugged in just now. The rest falls in after.
        self.trash.look();
        self.stand_can(Stance::Floor);
        let view = self.room.at_trash(self.view_size());
        self.focus.snap(Subject::Floor, &self.camera, view);
        self.cursor = vec2(0.5, 0.5);
        self.notice = None;
    }

    /// Whether you can do anything down there right now.
    fn settled(&self) -> bool {
        !self.focus.gliding() && !self.trash.busy()
    }

    fn reading_sheet(&self) -> bool {
        self.trash.floor.as_ref().is_some_and(|f| f.open.is_some())
    }

    pub fn floor_key(&mut self, code: u32) {
        match code {
            KEY_ESC if self.reading_sheet() => self.crumple(),
            KEY_ESC => self.release(),
            _ if self.reading_sheet() || !self.settled() => {}
            KEY_SPACE => self.jiggle_floor(),
            KEY_ENTER | KEY_KEYPAD_ENTER => self.smooth(),
            KEY_DOWN | KEY_RIGHT => self.step_papers(1),
            KEY_UP | KEY_LEFT => self.step_papers(-1),
            _ => {}
        }
    }

    pub fn floor_wheel(&mut self, y: f64) {
        let by = self.hands.turn(y);
        if by != 0 && self.settled() && !self.reading_sheet() {
            self.step_papers(by);
        }
    }

    /// The wheel goes through all of them, also those that are buried.
    fn step_papers(&mut self, by: isize) {
        if let Some(floor) = &mut self.trash.floor {
            floor.picked = floor.pile.along(floor.picked, by);
            floor.by_wheel = floor.picked.is_some();
        }
        self.notice = None;
        self.stale = true;
    }

    fn jiggle_floor(&mut self) {
        self.sounds.play(Noise::Jiggle);
        if let Some(floor) = &mut self.trash.floor {
            floor.pile.jiggle();
            floor.picked = None;
            floor.by_wheel = false;
        }
        self.notice = None;
        self.stale = true;
    }

    /// The mouse moved.
    pub fn point_at_floor(&mut self) {
        if self.focus.on() != Some(&Subject::Floor) {
            return;
        }
        if let Some(floor) = &mut self.trash.floor {
            floor.by_wheel = false;
        }
        self.point_at_floor_again();
    }

    fn point_at_floor_again(&mut self) {
        let way = self.camera.through(self.cursor, self.view_size());
        let free = self.settled() && !self.at_jiggle();
        let Some(floor) = &mut self.trash.floor else {
            return;
        };
        if !floor.by_wheel && floor.open.is_none() {
            let steady = free && !floor.pile.moving();
            let under = floor.pile.pointed(self.camera.at, way);
            floor.picked = under.filter(|_| steady).map(|(id, _)| id);
        }
    }

    /// Whether there is a button to jiggle, and the mouse is on it.
    fn at_jiggle(&self) -> bool {
        self.can_jiggle() && self.at_button()
    }

    fn can_jiggle(&self) -> bool {
        let floor = self.trash.floor.as_ref();
        floor.is_some_and(|f| f.open.is_none() && f.pile.len() > 1) && !self.trash.busy()
    }

    pub fn click_on_floor(&mut self) {
        if !self.settled() {
            return;
        }
        if self.reading_sheet() {
            return self.click_sheet();
        }
        if self.at_jiggle() {
            self.sounds.play(Noise::Button);
            return self.jiggle_floor();
        }
        let way = self.camera.through(self.cursor, self.view_size());
        let picked = self.trash.floor.as_ref().and_then(|floor| floor.picked);
        if picked.is_some() {
            self.smooth();
        } else if lying_can().hit(self.camera.at, way).is_some() {
            self.release();
        }
    }

    /// Smooth out the paper you point at.
    fn smooth(&mut self) {
        let Some(floor) = &mut self.trash.floor else {
            return;
        };
        let ball = floor.pile.balls().find(|b| Some(b.id) == floor.picked);
        if let Some(ball) = ball {
            self.sounds.play(Noise::Flatten);
            floor.open = Some(Open {
                id: ball.id,
                from: ball.at,
                time: 0.0,
                says: None,
                leaving: false,
            });
        }
        self.notice = None;
        self.stale = true;
    }

    /// Crumple it again. Nothing happens to the file.
    fn crumple(&mut self) {
        if let Some(floor) = &mut self.trash.floor {
            if floor.open.take().is_some() {
                self.sounds.play(Noise::Crumple);
            }
            floor.picked = None;
            floor.by_wheel = false;
        }
        self.stale = true;
    }

    /// The button of the open paper that the mouse is on, or `None` in it if it is
    /// on the paper but on none of them.
    fn on_sheet(&self) -> Option<Option<Button>> {
        let way = self.camera.through(self.cursor, self.view_size());
        let quad = spread(&self.camera, self.view_size());
        let (uv, _) = onto(self.camera.at, way, &quad)?;
        Some(button_at(uv))
    }

    fn click_sheet(&mut self) {
        let floor = self.trash.floor.as_ref();
        let Some(open) = floor.and_then(|floor| floor.open.as_ref()) else {
            return;
        };
        if open.time < CAREFUL || open.leaving {
            return;
        }
        let id = open.id;
        if matches!(self.on_sheet(), Some(Some(_))) {
            self.sounds.play(Noise::Button);
        }
        match self.on_sheet() {
            None | Some(Some(Button::Dismiss)) => self.crumple(),
            Some(Some(Button::Restore)) => self.restore_paper(id),
            Some(Some(Button::Delete)) => self.delete_paper(id),
            Some(None) => {}
        }
    }

    fn restore_paper(&mut self, id: u32) {
        let Some(thing) = self.trash.get(id).cloned() else {
            return self.crumple();
        };
        let known = thing.origin.is_some();
        let floor = self.trash.floor.as_mut();
        if let Some(open) = floor.and_then(|floor| floor.open.as_mut()) {
            open.leaving = known;
            open.says = (!known).then(|| why_not_restored(&thing, &Trouble::NoNote));
        }
        if known {
            self.trash.restoring.push((id, thing.clone()));
            self.parcels.restore(thing);
        }
        self.stale = true;
    }

    /// The worker has put it back, or not.
    pub fn restored(&mut self, key: &Key, result: Result<PathBuf, Trouble>) {
        self.stale = true;
        let trash = &mut self.trash;
        let Some(at) = trash.restoring.iter().position(|(_, t)| t.key == *key) else {
            return;
        };
        let (id, thing) = trash.restoring.remove(at);
        let open = trash.floor.as_mut().and_then(|floor| floor.open.as_mut());
        let open = open.filter(|open| open.id == id);
        if let Err(trouble) = result {
            let text = why_not_restored(&thing, &trouble);
            match open {
                Some(open) => {
                    open.leaving = false;
                    open.says = Some(text);
                }
                None => self.tell(text),
            }
            return self.trash.changed();
        }
        let seen = open.is_some();
        trash.things.retain(|(_, t)| t.key != *key);
        trash.changed();
        if let Some(floor) = &mut trash.floor {
            floor.pile.take(id);
        }
        if seen {
            self.crumple();
        }
        let (name, dir) = (name(&thing), dir(&thing).unwrap_or(Path::new("/")));
        if seen && !self.outside() {
            self.fly_home(name.clone(), dir, !large(&thing));
        }
        self.tell(format!("{name} is back in {}", pretty(dir)));
    }

    /// Stand up and toss it out of the window. This deletes it for good.
    fn delete_paper(&mut self, id: u32) {
        let Some(thing) = self.trash.get(id).cloned() else {
            return self.crumple();
        };
        self.crumple();
        if let Some(floor) = &mut self.trash.floor {
            floor.pile.take(id);
        }
        self.trash.tossing = Some(Tossing {
            toss: Toss::new(&self.camera),
            id,
            kind: kind(&thing),
            came: None,
        });
        self.trash.going.insert(thing.key.clone());
        self.parcels.erase(vec![thing.clone()]);
        let thing = Box::new(thing);
        self.trash.jobs.push_back(Job::One { id, thing });
    }
}

/// What there is to read and to see.
impl App {
    /// The can stands there, and you hold nothing to throw in.
    pub fn trash_hint(&self) -> String {
        let trash = &self.trash;
        let count = trash.inside().count();
        if let Some(left) = trash.emptying() {
            return format!("Emptying: {} to go", things(left as usize));
        }
        if !trash.listed {
            return "Looking at what is in the trash".into();
        }
        let silence = trash.silence();
        match (count, silence) {
            (0, None) => "The trash can is empty".into(),
            (0, Some(silence)) => silence,
            (_, Some(silence)) => format!("Trash can, {}. {silence}", things(count)),
            (_, None) => format!(
                "Trash can, {}: click to go through it, E to pick it up",
                things(count)
            ),
        }
    }

    /// What is at stake with the can in your arms. `aimed` at the window or not.
    pub fn stake(&self, aimed: bool) -> Option<String> {
        let what = &self.trash.carrying.as_ref()?.what;
        let sizes = || what.iter().map(|thing| self.trash.size(thing));
        let known: u64 = sizes().flatten().sum();
        let least = if sizes().any(|size| size.is_none()) {
            "at least "
        } else {
            ""
        };
        let disks: HashSet<Option<&Path>> = what.iter().map(Thing::disk).collect();
        let disks = match disks.len() {
            0 | 1 => String::new(),
            n => format!(", on {n} disks"),
        };
        let does = if aimed {
            "Click to empty it for good"
        } else {
            "Click the window to empty it for good"
        };
        let (count, size) = (things(what.len()), properties::size(known));
        Some(format!(
            "{count}, {least}{size}{disks}. {does}. Esc to put it back"
        ))
    }

    pub fn floor_caption(&self) -> Option<String> {
        let news = self.notice.as_ref().map(|(text, _)| text.clone());
        let floor = self.trash.floor.as_ref()?;
        if self.trash.busy() || floor.open.is_some() {
            return None;
        }
        if let Some(thing) = floor.picked.and_then(|id| self.trash.get(id)) {
            let name = name(thing);
            let from = dir(thing).map(|dir| format!(", from {}", pretty(dir)));
            let Some(from) = from else {
                return Some(format!("{name}, its note is missing"));
            };
            let when = thing
                .when
                .map(|when| day(when, ZonedDateTime::now().datetime()));
            let when = when.map_or(String::new(), |when| format!(", {when}"));
            return Some(format!("{name}{from}{when}"));
        }
        let way = self.camera.through(self.cursor, self.view_size());
        if self.settled() && lying_can().hit(self.camera.at, way).is_some() {
            return Some("Click to put it all back and stand up".into());
        }
        if news.is_some() {
            return news;
        }
        let count = floor.pile.len();
        let all = self.trash.inside().count();
        Some(match count {
            _ if all > count => format!(
                "The newest {} of {}. Click one, or Space to jiggle",
                grouped(count),
                things(all)
            ),
            0 if !self.trash.listed => "Looking at what is in the trash".into(),
            0 => "The trash is empty. Esc to stand up".into(),
            1 => "1 thing. Click it to flatten it".into(),
            _ => format!("{}. Click one, or Space to jiggle", things(count)),
        })
    }

    fn sheet(&self, thing: &Thing, open: &Open) -> Sheet {
        let mut rows = Vec::new();
        match dir(thing) {
            Some(dir) => rows.push(("Was in", pretty(dir))),
            None => rows.push(("Was in", "Nobody knows: its note is missing".into())),
        }
        let when = thing
            .when
            .map(|when| day(when, ZonedDateTime::now().datetime()));
        rows.extend(when.map(|when| ("Trashed", when)));
        let weight = self.trash.weights.get(&thing.key);
        let size = match (weight, thing.size) {
            (Some(Some(Weight { bytes, files })), _) => {
                let files = match files {
                    1 => "1 file".into(),
                    n => format!("{} files", grouped(*n as usize)),
                };
                format!("{} in {files}", properties::size(*bytes))
            }
            (_, Some(bytes)) => properties::size(bytes),
            (_, None) => "Counting…".into(),
        };
        let what = match &thing.kind {
            Is::Folder => "Folder".into(),
            Is::Link(to) => {
                rows.push(("Leads to", pretty(to)));
                "Symlink".into()
            }
            Is::Special => "Something other than a file".into(),
            Is::File => {
                let name: &OsStr = &thing.name;
                properties::kind_by_name(Path::new(name), &data_dirs())
            }
        };
        rows.push(("Kind", what));
        rows.push(("Size", size));
        rows.extend(thing.disk().map(|disk| ("On disk", pretty(disk))));
        Sheet {
            name: name(thing),
            kind: kind(thing),
            rows,
            says: open.says.clone(),
            hot: self.on_sheet().flatten(),
            ready: open.time >= CAREFUL && !open.leaving,
        }
    }

    pub fn trash_contents(&self, contents: &mut Contents) {
        let trash = &self.trash;
        let looking = self.focus.on() == Some(&Subject::Floor);
        let out = trash.floor.as_ref().map_or(0, |floor| floor.pile.len());
        let mut count = trash.inside().count().saturating_sub(out);
        let m = &mut contents.props;
        if let Some(shaking) = &trash.shaking {
            if shaking.shake.busy() {
                count = (shaking.count as f32 * shaking.shake.left()).ceil() as usize;
            }
            let large: Vec<bool> = shaking.kinds.iter().map(|k| *k == Kind::Folder).collect();
            for ball in shaking.shake.falling(&self.room, self.camera.at, &large) {
                draw::paper(m, &ball, shaking.kinds[ball.id as usize], false);
            }
        }
        if self.room.trash().is_some() {
            draw::can(m, &self.can_pose(), count);
        }
        if let Some(tossing) = &trash.tossing
            && let Some(ball) = tossing.toss.paper(&self.room, self.camera.at)
        {
            let ball = Ball {
                id: tossing.id,
                ..ball
            };
            draw::paper(m, &ball, tossing.kind, false);
        }
        let Some(floor) = &trash.floor else {
            return;
        };
        if floor.pile.is_empty() && looking && floor.time < MOTH && trash.listed {
            draw::moth(m, floor.time);
        }
        let kinds: HashMap<u32, Kind> = trash.inside().map(|(id, t)| (*id, kind(t))).collect();
        let picked = floor.picked.filter(|_| looking && floor.open.is_none());
        let open = floor.open.as_ref().map(|open| open.id);
        for ball in floor.pile.balls() {
            if Some(ball.id) != picked && Some(ball.id) != open {
                draw::shadow(m, &ball);
            }
        }
        for ball in floor.pile.balls() {
            let kind = kinds.get(&ball.id).copied().unwrap_or(Kind::File);
            if Some(ball.id) == open {
                continue;
            }
            if Some(ball.id) != picked {
                draw::paper(m, &ball, kind, false);
                continue;
            }
            let ball = self.lifted(ball, floor.by_wheel);
            draw::paper(m, &ball, kind, true);
            let tag = trash
                .get(ball.id)
                .map(|thing| self.tag(&ball, &name(thing)));
            contents.signs.extend(tag);
        }
        if looking && self.can_jiggle() {
            contents.captions.push(self.jiggle_sign());
        }
        if let Some(open) = &floor.open
            && let Some(thing) = trash.get(open.id)
        {
            let quad = spread(&self.camera, self.view_size());
            let share = 0.12 / quad.across.length();
            let from = Quad {
                centre: open.from,
                across: quad.across * share,
                down: quad.down * share,
            };
            let quad = between(&from, &quad, (open.time / SMOOTH).min(1.0));
            let face = Face::Sheet(self.sheet(thing, open));
            contents.faces.push((quad, face));
        }
    }

    /// The paper you point at comes to the front, and out of the pile if the wheel
    /// found it there.
    fn lifted(&self, ball: Ball, out: bool) -> Ball {
        let mut at = ball.at;
        if out {
            at += vec3(-0.06, 0.2, 0.0);
        }
        Ball {
            at: self.camera.at + (at - self.camera.at) * NEARER,
            size: ball.size * NEARER,
            ..ball
        }
    }

    /// A tag with its name, just below it.
    fn tag(&self, ball: &Ball, name: &str) -> Sign {
        const HIGH: f32 = 40.0;
        let quad = spread(&self.camera, self.view_size());
        let (right, down) = (quad.across.normalize(), quad.down.normalize());
        let towards = (self.camera.at - ball.at).normalize_or(Vec3::Y);
        let far = (ball.at - self.camera.at).length();
        let pixel = far * 0.034 / HIGH;
        Sign {
            text: Text::line(short(name), HIGH as u16, 1200),
            centre: ball.at + down * (ball.size + far * 0.02) + towards * ball.size,
            before: 0.5,
            right: right * pixel,
            down: down * pixel,
            paper: crate::render::cozy::HIGHLIGHT,
            ink: crate::render::cozy::WHITE,
            marker: crate::render::cozy::HIGHLIGHT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_when_as_people_do() {
        let now: DateTime = "2026-01-01T10:00:00".parse().unwrap();
        for (when, says) in [
            ("2026-01-01T09:14:00", "today, 09:14"),
            ("2025-12-31T23:02:59", "yesterday, 23:02"),
            ("2025-12-29T16:03:00", "29 December 2025, 16:03"),
        ] {
            assert_eq!(day(when.parse().unwrap(), now), says);
        }
        let now = "2026-12-31T10:00:00".parse().unwrap();
        let when = "2026-12-09T08:05:00".parse().unwrap();
        assert_eq!(day(when, now), "9 December, 08:05");
    }

    #[test]
    fn knows_a_missing_disk_from_a_missing_folder() {
        assert!(unplugged("/mnt/surely no such disk/a".as_ref()));
        assert!(unplugged(
            "/run/media/nobody/surely no such disk/a".as_ref()
        ));
        assert!(!unplugged("/surely no such directory/a".as_ref()));
        assert!(!unplugged("/".as_ref()));
    }

    #[test]
    fn long_names_lose_their_middle() {
        assert_eq!(short("report.pdf"), "report.pdf");
        let long = short("a very long name indeed, naïvely chosen.tar.gz");
        assert_eq!(long, "a very long n…en.tar.gz");
    }
}
