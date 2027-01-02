//! The files you have with you: out of a cabinet, into your bag, and on to
//! another cabinet, the copier or the trash can. What that does on disk is in
//! `disk.rs`; until you drop a file nothing happens there.

use crate::{
    app::{Aimed, App, Subject},
    disk::{Control, Job, Original, Report, Seen, Source, Trouble, Worker, trash::Thing},
    files::pretty,
    properties::{Properties, properties},
    render::{Contents, folder, rolodex::Face},
    sound::Noise,
    ticks,
    trash::ON_FIRE,
};
use defenestrate_world::{
    aim::onto,
    cabinet::{FOLDER, REACH, TOP_DRAWER, spread},
    hands::{Item, between},
    machines::{Goal, READY, SLIDE, STAY, SWEEP, Toss, drawer},
    room::{File, Look, Quad},
};
use glam::{Vec3, vec2};
use rustix::fs::{Access, access};
use smithay::reexports::calloop::{LoopHandle, channel};
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

/// Seconds for a folder to come out of the drawer and open.
const OPENING: f32 = 0.22;
/// After this long, something under way makes room in your hands for the next.
const SLOW: Duration = Duration::from_millis(300);

/// A file you have with you, or are to have a copy of.
struct Parcel {
    id: u32,
    original: Original,
    name: String,
    file: File,
    copy: bool,
    work: Option<Work>,
}

/// It is being moved, copied or trashed.
struct Work {
    job: Job,
    control: Arc<Control>,
    since: Instant,
}

impl Parcel {
    /// The directory it is from.
    fn from(&self) -> &Path {
        self.original.path.parent().unwrap_or(Path::new("/"))
    }

    fn face(&self) -> Face {
        let share = self.work.as_ref().map(|work| work.control.share());
        Face::Folder {
            name: self.name.clone(),
            from: pretty(self.from()),
            look: self.file.look,
            copy: self.copy,
            percent: share.map(|share| (share * 100.0) as u8),
        }
    }
}

/// The folder that lies open in front of you: one from the drawer, or of a file that you
/// have with you.
struct Open {
    file: File,
    original: Original,
    held: Option<u32>,
    properties: Properties,
    /// Where it was before.
    card: Quad,
    time: f32,
}

pub struct Parcels {
    all: Vec<Parcel>,
    next: u32,
    open: Option<Open>,
    worker: Worker,
    /// Folders on their way out of your hands, and the noise they land with.
    tosses: Vec<(Toss, Face, Option<Noise>)>,
    /// Seconds since something was dropped in the cabinet, while its drawer
    /// moves, and since the copier's light set off.
    dropped: Option<f32>,
    /// Whether you heard the drawer open, and not shut yet.
    drawer: bool,
    sweep: Option<f32>,
    /// What there is to tell once you are back in, and how much that is.
    untold: Option<(String, usize)>,
}

type Outcome = Result<PathBuf, Trouble>;

impl Parcels {
    /// Without `may_erase`, what is in the trash stays there.
    pub fn new(events: LoopHandle<'static, App>, may_erase: bool) -> anyhow::Result<Parcels> {
        let (sender, results) = channel::channel::<Report>();
        events
            .insert_source(results, |event, _, app| {
                let channel::Event::Msg(report) = event else {
                    return;
                };
                match report {
                    Report::File(id, result) => app.carried_out(id, result),
                    Report::Erased { all, kept } => app.erased(all, kept),
                    Report::Restored(key, result) => app.restored(&key, result),
                    Report::Saved(id, result) => app.saved(id, result),
                }
            })
            .map_err(|e| anyhow::anyhow!("event loop: {e}"))?;
        let worker = Worker::new(may_erase, move |report| {
            // Nobody listens any more once we quit.
            let _ = sender.send(report);
        })?;
        Ok(Parcels {
            all: Vec::new(),
            next: 0,
            open: None,
            worker,
            tosses: Vec::new(),
            dropped: None,
            drawer: false,
            sweep: None,
            untold: None,
        })
    }

    /// Delete these from the trash for good.
    pub fn erase(&mut self, things: Vec<Thing>) -> Arc<Control> {
        self.worker.erase(things)
    }

    /// Put this back where it was before it was trashed.
    pub fn restore(&mut self, thing: Thing) {
        self.worker.restore(thing);
    }

    /// Make a new file of a keepsake.
    pub fn save(&mut self, id: u32, what: Source, dir: PathBuf, name: OsString) -> Arc<Control> {
        self.worker.save(id, what, dir, name)
    }

    fn get(&self, id: u32) -> Option<&Parcel> {
        self.all.iter().find(|parcel| parcel.id == id)
    }

    fn get_mut(&mut self, id: u32) -> Option<&mut Parcel> {
        self.all.iter_mut().find(|parcel| parcel.id == id)
    }

    pub fn has(&self, id: u32) -> bool {
        self.get(id).is_some()
    }

    pub fn ids(&self) -> impl Iterator<Item = u32> {
        self.all.iter().map(|parcel| parcel.id)
    }

    /// The one that was taken from here, if you have it. A copy was not.
    fn out(&self, path: &Path) -> Option<&Parcel> {
        let mut all = self.all.iter();
        all.find(|parcel| !parcel.copy && parcel.original.path == path)
    }

    pub fn is_out(&self, path: &Path) -> bool {
        self.out(path).is_some()
    }

    /// Something is on its way, on disk.
    fn busy(&self) -> Option<&Parcel> {
        self.all.iter().find(|parcel| parcel.work.is_some())
    }
}

/// An error in as few words as there are.
pub fn plain(error: &io::Error) -> String {
    let all = error.to_string();
    let end = all.find(" (os error").unwrap_or(all.len());
    all[..end].to_owned()
}

/// Why it did not happen, in words.
fn explain(parcel: &Parcel, job: &Job, trouble: &Trouble) -> String {
    let (name, from) = (&parcel.name, pretty(parcel.from()));
    let to = match job {
        Job::Move(dir) | Job::Copy(dir) => Some(dir),
        Job::Trash => None,
    };
    let there = to.map_or("the trash".into(), |dir| pretty(dir));
    match trouble {
        Trouble::Taken => format!("There is a {name} in {there} already"),
        Trouble::Gone => format!("{name} is no longer in {from}"),
        Trouble::Replaced => {
            format!("{name} is a different file now. Return it and take it out again")
        }
        Trouble::Changed => format!("{name} changed on the way. Try again"),
        Trouble::NotCopyable => format!("{name} has nothing in it to copy"),
        Trouble::Unsafe => format!("The disk of {there} cannot promise not to overwrite files"),
        Trouble::NoTrash => format!("The disk {name} is on has no trash"),
        Trouble::Stopped => format!("Stopped. {name} is still in {from}"),
        Trouble::Kept => format!("{name} is in {there} now, but also still in {from}"),
        // Only for what is in the trash.
        Trouble::NoFolder
        | Trouble::NoNote
        | Trouble::Across
        | Trouble::Mounted
        | Trouble::Remains
        | Trouble::Forbidden => format!("{name} stays with you"),
        Trouble::Io(error) => match (error.kind(), to) {
            (io::ErrorKind::PermissionDenied, Some(dir))
                if access(dir, Access::WRITE_OK).is_err() =>
            {
                format!("You may not put files in {there}")
            }
            (io::ErrorKind::PermissionDenied, _) if matches!(job, Job::Copy(_)) => {
                format!("You may not read {name}")
            }
            (io::ErrorKind::PermissionDenied, _) => {
                format!("You may not take {name} out of {from}")
            }
            (io::ErrorKind::ReadOnlyFilesystem, _) => {
                format!("Nothing can be written there: {name} stays with you")
            }
            (io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded, _) => {
                format!("There is no room left for {name} in {there}")
            }
            (io::ErrorKind::NotFound, Some(dir)) if !dir.exists() => format!("{there} is gone"),
            _ => format!("{name} stays with you: {}", plain(error)),
        },
    }
}

/// At the drawer.
impl App {
    /// Take a folder out and open it. If you have its file already, that goes
    /// back in instead.
    pub fn open_folder(&mut self, index: usize) {
        let Some(file) = self.room.files.get(index).cloned() else {
            return;
        };
        if let Some(id) = self.parcels.out(&file.path).map(|parcel| parcel.id) {
            return self.return_file(id);
        }
        let folders = self.room.folders(self.drawer);
        let Some(folder) = folders.iter().find(|folder| folder.file == index) else {
            return;
        };
        let original = match Original::look(&file.path) {
            Ok(original) => original,
            Err(error) => {
                return self.notice(format!("{}: {}", file.name.display(), plain(&error)));
            }
        };
        self.notice = None;
        self.sounds.play(Noise::FolderOut);
        self.parcels.open = Some(Open {
            properties: properties(&file),
            card: folder.card.quad(),
            file,
            original,
            held: None,
            time: 0.0,
        });
        self.stale = true;
    }

    pub fn close_folder(&mut self) {
        if self.parcels.open.take().is_some() {
            self.sounds.play(Noise::FolderBack);
        }
        self.stale = true;
    }

    /// Whether a folder lies open in front of you.
    pub fn reading(&self) -> bool {
        self.parcels.open.is_some()
    }

    /// The file it is of, as long as that is in this room or with you.
    pub fn check_folder(&mut self) {
        let on = self.focus.on();
        let there = |open: &Open| match open.held {
            None => on == Some(&Subject::Cabinet) && self.room.files.contains(&open.file),
            // And it is not on its way either.
            Some(id) => match on {
                Some(Subject::Folder) => self.hands.held() == Item::File(id),
                on => on == Some(&Subject::Bag) && self.parcels.has(id),
            },
        };
        if !self.parcels.open.as_ref().is_none_or(there) {
            self.shut_folder();
        }
    }

    /// A click opens the file, or puts the folder back if it is beside that.
    pub fn click_folder(&mut self) {
        let way = self.camera.through(self.cursor, self.view_size());
        let Some(open) = &self.parcels.open else {
            return;
        };
        let quad = self.spread_of(open);
        // Nor does the second half of a double click do anything.
        if open.held.is_some() && (open.time < OPENING || self.press_beneath()) {
            return;
        }
        let Some(open) = &self.parcels.open else {
            return;
        };
        if onto(self.camera.at, way, &quad).is_some() {
            let file = open.file.clone();
            self.open_file(&file);
        } else {
            self.shut_folder();
        }
    }

    /// Put the file of the open folder in your bag.
    pub fn pocket(&mut self) {
        let Some(open) = self.parcels.open.take() else {
            return;
        };
        self.stale = true;
        let id = self.parcels.next;
        self.parcels.next += 1;
        let parcel = Parcel {
            id,
            original: open.original,
            name: open.file.name.display().to_string(),
            file: open.file,
            copy: false,
            work: None,
        };
        if let Err(trouble) = parcel.original.check() {
            let text = match trouble {
                Trouble::Replaced => format!("{} is a different file now", parcel.name),
                _ => explain(&parcel, &Job::Trash, &trouble),
            };
            return self.notice(text);
        }
        self.notice(format!("{} is in your bag", parcel.name));
        self.sounds.play(Noise::FolderOut);
        self.parcels.all.push(parcel);
        self.pack(Item::File(id));
    }
}

/// In your hands.
impl App {
    /// The file you hold.
    pub fn file_in_hand(&self) -> Option<u32> {
        match self.hands.held() {
            Item::File(id) if self.parcels.has(id) => Some(id),
            _ => None,
        }
    }

    pub fn file_name(&self, id: u32) -> Option<String> {
        let parcel = self.parcels.get(id)?;
        Some(if parcel.copy {
            format!("Copy of {}", parcel.name)
        } else {
            parcel.name.clone()
        })
    }

    pub fn file_face(&self, id: u32) -> Option<Face> {
        self.parcels.get(id).map(Parcel::face)
    }

    /// Open the folder of a file you have with you. There you can let go of it too, which
    /// stops one that is on its way.
    pub fn open_held(&mut self, id: u32) {
        let Some(parcel) = self.parcels.get(id) else {
            return;
        };
        if parcel.work.is_some() || matches!(parcel.original.check(), Err(Trouble::Gone)) {
            return self.return_file(id);
        }
        let (file, original) = (parcel.file.clone(), parcel.original.clone());
        let lying = self
            .bag
            .as_ref()
            .and_then(|bag| bag.quad_of(Item::File(id)));
        self.parcels.open = Some(Open {
            properties: properties(&file),
            card: lying.unwrap_or_else(|| self.arms.hold(&self.camera, FOLDER)),
            file,
            original,
            held: Some(id),
            time: 0.0,
        });
        if lying.is_none() {
            self.focus.stand(Subject::Folder);
            self.cursor = vec2(0.5, 0.5);
        }
        self.notice = None;
        self.sounds.play(Noise::FolderOut);
        self.stale = true;
    }

    /// Shut it, and hold the file again if it is of one.
    pub fn shut_folder(&mut self) {
        if self.focus.on() == Some(&Subject::Folder) {
            self.release();
        } else {
            self.close_folder();
        }
    }

    /// Where the open folder is, with room for its buttons if it has any.
    fn spread_of(&self, open: &Open) -> Quad {
        let mut quad = spread(&self.camera, self.view_size());
        if open.held.is_some() {
            quad.centre -= quad.down * 0.08;
        }
        quad
    }

    /// Where the open folder of a file you have is, what that is, and whether it is a copy.
    pub fn held_folder(&self) -> Option<(Quad, Seen, bool)> {
        let open = self.parcels.open.as_ref()?;
        let copy = self.parcels.get(open.held?)?.copy;
        let quad = self.spread_of(open);
        let there = open.time >= OPENING;
        there.then(|| (quad, Seen::from(&open.original), copy))
    }

    /// Put the file of the open folder on your clipboard.
    pub fn copy_folder(&mut self) {
        let Some(open) = &self.parcels.open else {
            return;
        };
        let parcel = open.held.and_then(|id| self.parcels.get(id));
        if let (Some(parcel), Err(trouble)) = (parcel, open.original.check()) {
            let text = explain(parcel, &Job::Trash, &trouble);
            self.sounds.play(Noise::Refused);
            return self.notice(text);
        }
        let file = Seen::from(&open.original);
        self.copy_file(file);
    }

    /// Let go of the file of the open folder.
    pub fn return_open(&mut self) {
        let held = self.parcels.open.as_ref().and_then(|open| open.held);
        if let Some(id) = held {
            self.shut_folder();
            self.return_file(id);
        }
    }

    /// Let go of a file: on disk nothing happens. One that is on its way stops
    /// first, and stays with you.
    pub fn return_file(&mut self, id: u32) {
        let Some(parcel) = self.parcels.get(id) else {
            return;
        };
        if let Some(work) = &parcel.work {
            work.control.stop();
            return self.notice(format!("Stopping {}", parcel.name));
        }
        let (name, from) = (&parcel.name, pretty(parcel.from()));
        let text = if parcel.copy {
            format!("Copy of {name} discarded")
        } else if matches!(parcel.original.check(), Err(Trouble::Gone)) {
            format!("{name} is no longer in {from}")
        } else {
            format!("{name} is back in {from}")
        };
        self.sounds.play(Noise::FolderBack);
        self.toss(id, Goal::Away, 0.0);
        self.forget_file(id);
        self.notice(text);
    }

    /// Something to do with the file you hold, at what you click.
    pub fn use_file(&mut self, id: u32, at: &Aimed) {
        let Some(parcel) = self.parcels.get(id) else {
            return;
        };
        if parcel.work.is_some() {
            return self.notice(format!("{} is still on its way", parcel.name));
        }
        let Some(here) = self.room.id.dir().map(Path::to_owned) else {
            return;
        };
        if matches!(at, Aimed::Trash) && self.trash.burns() {
            return self.notice(ON_FIRE);
        }
        match at {
            Aimed::Cabinet if parcel.copy => self.start(id, Job::Copy(here)),
            Aimed::Cabinet if parcel.from() == here => self.return_file(id),
            Aimed::Cabinet => self.start(id, Job::Move(here)),
            Aimed::Trash if parcel.copy => {
                let text = format!("Copy of {} discarded", parcel.name);
                self.toss_in_trash(id);
                self.forget_file(id);
                self.take_next_file();
                self.notice(text);
            }
            Aimed::Trash => self.start(id, Job::Trash),
            Aimed::Copier => self.xerox(id),
            _ => {}
        }
    }

    /// The original goes back, and you hold a copy. There is none on disk until
    /// you drop it.
    fn xerox(&mut self, id: u32) {
        let Some(parcel) = self.parcels.get(id) else {
            return;
        };
        let name = &parcel.name;
        if parcel.copy {
            return self.notice(format!("This is a copy of {name} already"));
        }
        if parcel.file.look == Look::Broken {
            return self.notice(format!("{name} leads nowhere, so there is nothing to copy"));
        }
        if let Err(trouble) = parcel.original.check() {
            let text = explain(parcel, &Job::Trash, &trouble);
            return self.notice(text);
        }
        let text = format!(
            "You have a copy. {name} is back in {}",
            pretty(parcel.from())
        );
        self.toss(id, Goal::Away, SWEEP / 2.0);
        self.parcels.sweep = Some(0.0);
        if let Some(copier) = self.room.copier() {
            self.hear(Noise::Copy, copier.top());
        }
        if let Some(parcel) = self.parcels.get_mut(id) {
            parcel.copy = true;
        }
        self.notice(text);
    }

    fn start(&mut self, id: u32, job: Job) {
        let parcels = &mut self.parcels;
        let Some(parcel) = parcels.all.iter_mut().find(|parcel| parcel.id == id) else {
            return;
        };
        let control = (parcels.worker).start(id, parcel.original.clone(), job.clone());
        parcel.work = Some(Work {
            job,
            control,
            since: ticks::now(),
        });
        self.stale = true;
    }

    /// The worker is done with one, one way or the other.
    fn carried_out(&mut self, id: u32, result: Outcome) {
        self.stale = true;
        let Some(parcel) = self.parcels.get_mut(id) else {
            return;
        };
        let Some(Work { job, .. }) = parcel.work.take() else {
            return;
        };
        let done = matches!(result, Ok(_) | Err(Trouble::Kept));
        // It is pasted from where it is now.
        let moved = match (&result, &job) {
            (Ok(to), Job::Move(_)) => Some((Seen::from(&parcel.original), to.clone())),
            _ => None,
        };
        let text = match (&result, &job) {
            (Err(trouble), _) => explain(parcel, &job, trouble),
            (Ok(_), Job::Trash) => format!("{} is in the trash", parcel.name),
            (Ok(to), Job::Move(dir) | Job::Copy(dir)) => {
                let name: OsString = to.file_name().unwrap_or_default().into();
                format!("{} is in {} now", name.display(), pretty(dir))
            }
        };
        if done {
            let held = self.file_in_hand() == Some(id);
            match job {
                Job::Trash => {
                    self.toss_in_trash(id);
                    self.trash.look();
                }
                Job::Move(dir) | Job::Copy(dir) if self.room.id.is(&dir) => {
                    if self.toss(id, self.drawer_goal(), READY) {
                        self.parcels.dropped = Some(0.0);
                    }
                }
                Job::Move(_) | Job::Copy(_) => {}
            }
            self.forget_file(id);
            if held {
                self.take_next_file();
            }
        }
        match moved {
            Some((from, to)) => self.follow_file(&from, &to),
            None => self.look_after_files(),
        }
        self.tell(text);
    }

    /// Say what became of a file, now or once you are back in.
    pub fn tell(&mut self, text: String) {
        if self.outside() {
            // It names your files, so not where anybody can see it.
            let before = self.parcels.untold.take().map_or(0, |(_, count)| count);
            self.parcels.untold = Some((text, before + 1));
        } else {
            self.notice(text);
        }
    }

    /// What happened to your files while you were on the porch.
    pub fn untold(&mut self) -> Option<String> {
        let (text, count) = self.parcels.untold.take()?;
        Some(match count {
            1 => text,
            n => format!("{text}, and {} more were dealt with", n - 1),
        })
    }

    /// What keeps you from logging out, if a file does.
    pub fn unfinished(&self) -> Option<String> {
        let Some(parcel) = self.parcels.busy() else {
            return self.unsaved_yet().or_else(|| self.trash.unfinished());
        };
        let to = match &parcel.work.as_ref()?.job {
            Job::Move(dir) | Job::Copy(dir) => pretty(dir),
            Job::Trash => "the trash".into(),
        };
        Some(format!("{} is still on its way to {to}", parcel.name))
    }

    /// You do not have this file with you any more.
    fn forget_file(&mut self, id: u32) {
        self.parcels.all.retain(|parcel| parcel.id != id);
        self.lose(Item::File(id));
        self.stale = true;
    }

    /// After one drop, the next file comes to your hands.
    fn take_next_file(&mut self) {
        if self.outside() || self.hands_full() {
            return;
        }
        let idle = |item: &Item| match item {
            Item::File(id) => self.parcels.get(*id).is_some_and(|p| p.work.is_none()),
            _ => false,
        };
        if let Some(next) = self.belongings().into_iter().find(idle) {
            self.take(next);
        }
    }

    /// Where there is no can, it goes out of sight.
    fn trash_goal(&self) -> Goal {
        let can = self.room.trash();
        can.map_or(Goal::Away, |can| Goal::Into(can.top() - Vec3::Y * 0.27))
    }

    /// Open the drawer for something, and say where that goes.
    pub fn drop_in_drawer(&mut self) -> Goal {
        self.parcels.dropped = Some(0.0);
        self.drawer_goal()
    }

    fn drawer_goal(&self) -> Goal {
        let Some(front) = self.room.cabinet_front() else {
            return Goal::Away;
        };
        let mut into = front.centre + front.normal() * REACH * 0.55;
        into.y = TOP_DRAWER;
        Goal::Into(into)
    }

    /// See a file go back where it was before it was trashed: into the cabinet, if
    /// that is this one's.
    pub fn fly_home(&mut self, name: String, dir: &Path, file: bool) {
        let (goal, wait) = if file && self.room.id.is(dir) {
            self.parcels.dropped = Some(0.0);
            (self.drawer_goal(), READY)
        } else {
            (Goal::Away, 0.0)
        };
        let mut from = spread(&self.camera, self.view_size());
        from.across *= 0.4;
        from.down = from.down.normalize() * from.across.length() * FOLDER.y / FOLDER.x;
        let face = Face::Folder {
            name,
            from: pretty(dir),
            look: Look::Plain,
            copy: false,
            percent: None,
        };
        let toss = Toss::new(from, goal, &self.camera, wait);
        self.parcels.tosses.push((toss, face, None));
    }

    /// See it go, if it was in your hands. The file itself is dealt with
    /// elsewhere.
    fn toss(&mut self, id: u32, goal: Goal, wait: f32) -> bool {
        let seen = self.hands.shown() == Item::File(id) && !self.outside();
        let Some(face) = self.file_face(id).filter(|_| seen) else {
            return false;
        };
        let from = self.arms.hold(&self.camera, FOLDER);
        let toss = Toss::new(from, goal, &self.camera, wait);
        self.parcels.tosses.push((toss, face, None));
        true
    }

    /// The crumpling while it flies, and the can as it lands.
    fn toss_in_trash(&mut self, id: u32) {
        if self.toss(id, self.trash_goal(), 0.0) {
            self.sounds.play(Noise::Toss);
            if let Some((_, _, lands)) = self.parcels.tosses.last_mut() {
                *lands = Some(Noise::Bin);
            }
        }
    }

    /// Another room has another cabinet.
    pub fn leave_files(&mut self) {
        self.sounds.stop(Noise::Copy);
        self.parcels.drawer = false;
        self.parcels.open = None;
        self.parcels.tosses.clear();
        self.parcels.dropped = None;
        self.parcels.sweep = None;
    }

    /// Move all of that on by `dt` seconds.
    pub fn work_parcels(&mut self, dt: f32) {
        self.check_folder();
        let slow = |id| {
            let work = self.parcels.get(id).and_then(|p| p.work.as_ref());
            work.is_some_and(|work| ticks::since(work.since) > SLOW)
        };
        if self.walking() && self.file_in_hand().is_some_and(slow) {
            self.take_next_file();
        }
        let parcels = &mut self.parcels;
        if let Some(open) = &mut parcels.open {
            open.time += dt;
        }
        let mut landed = Vec::new();
        parcels.tosses.retain_mut(|(toss, _, lands)| {
            let flies = toss.advance(dt);
            if !flies {
                landed.extend(*lands);
            }
            flies
        });
        if let Some(time) = &mut parcels.dropped {
            *time += dt;
        }
        parcels.dropped.take_if(|time| drawer(*time).is_none());
        if let Some(time) = &mut parcels.sweep {
            *time += dt;
        }
        parcels.sweep.take_if(|time| *time > SWEEP);
        for noise in landed {
            if let Some(can) = self.room.trash() {
                self.hear(noise, can.top());
            }
        }
        self.hear_drawer();
    }

    /// The drawer opens for you, or for what you drop in.
    fn hear_drawer(&mut self) {
        let dropped = self.parcels.dropped.is_some_and(|time| time < SLIDE + STAY);
        let open = dropped || self.focus.on() == Some(&Subject::Cabinet);
        if std::mem::replace(&mut self.parcels.drawer, open) != open {
            let noise = if open {
                Noise::DrawerOpen
            } else {
                Noise::DrawerShut
            };
            if let Some(front) = self.room.cabinet_front() {
                self.hear(noise, front.centre);
            }
        }
    }

    /// Whether any of it moves, or fills up.
    pub fn handling_files(&self) -> bool {
        let parcels = &self.parcels;
        parcels
            .open
            .as_ref()
            .is_some_and(|open| open.time < OPENING)
            || !parcels.tosses.is_empty()
            || parcels.dropped.is_some()
            || parcels.sweep.is_some()
            || parcels.busy().is_some()
    }

    /// What a click would do with the file you hold.
    pub fn file_hint(&self, aimed: &Option<Aimed>) -> Option<String> {
        let here = self.room.id.dir();
        let Some(parcel) = self.file_in_hand().and_then(|id| self.parcels.get(id)) else {
            return match aimed {
                Some(Aimed::Trash) => Some(self.trash_hint()),
                Some(Aimed::Copier) => Some("Copier: bring a file to copy it".into()),
                _ => None,
            };
        };
        let name = &parcel.name;
        if let Some(work) = &parcel.work {
            let doing = match &work.job {
                Job::Move(dir) => format!("Moving {name} to {}", pretty(dir)),
                Job::Copy(dir) => format!("Copying {name} to {}", pretty(dir)),
                Job::Trash => return None,
            };
            // What is over at once needs no words.
            return (ticks::since(work.since) > SLOW)
                .then(|| format!("{doing}. Right-click to stop"));
        }
        Some(match aimed {
            Some(Aimed::Trash) if self.trash.burns() => ON_FIRE.into(),
            Some(Aimed::Cabinet) if parcel.copy => format!("Click to copy {name} here"),
            Some(Aimed::Cabinet) if Some(parcel.from()) == here => {
                format!("Click to return {name}")
            }
            Some(Aimed::Cabinet) => format!("Click to move {name} here"),
            Some(Aimed::Trash) if parcel.copy => format!("Click to discard the copy of {name}"),
            Some(Aimed::Trash) => {
                format!("Click to put {name} in the trash. E to pick up the can")
            }
            Some(Aimed::Copier) if !parcel.copy => format!("Click to copy {name}"),
            _ => return None,
        })
    }

    /// What you can do with the open folder.
    pub fn folder_hint(&self) -> Option<String> {
        let open = self.parcels.open.as_ref()?;
        let file = &open.file;
        let name = file.name.display();
        if let Some(parcel) = open.held.and_then(|id| self.parcels.get(id)) {
            let away = match parcel.copy {
                true => "discard the copy",
                false => "put it back",
            };
            return Some(match file.look {
                Look::Broken => format!("{name} leads nowhere. Right-click to {away}"),
                _ => format!("Click to open {name}, right-click to {away}"),
            });
        }
        Some(if file.look == Look::Broken {
            format!("{name} leads nowhere. Right-click to put it in your bag")
        } else {
            format!("Click to open {name}, right-click to put it in your bag")
        })
    }

    /// How far out the drawer is, for something to be dropped in.
    pub fn drawer_out(&self) -> Option<f32> {
        self.parcels.dropped.and_then(drawer)
    }

    pub fn parcel_contents(&self, contents: &mut Contents) {
        if let Item::File(id) = self.hands.shown()
            && !self.arms.away()
            && self.focus.on() != Some(&Subject::Folder)
            && let Some(face) = self.file_face(id)
        {
            let quad = self.arms.hold(&self.camera, FOLDER);
            contents.faces.push((quad, face));
        }
        for (toss, face, _) in &self.parcels.tosses {
            if toss.flying() {
                contents.faces.push((toss.quad(), face.clone()));
            }
        }
        if let (Some(time), Some(copier)) = (self.parcels.sweep, self.room.copier()) {
            folder::copier_light(&mut contents.props, &copier, time / SWEEP);
        }
        if let Some(open) = &self.parcels.open {
            let quad = self.spread_of(open);
            let quad = between(&open.card, &quad, (open.time / OPENING).min(1.0));
            let face = Face::Spread {
                name: open.file.name.display().to_string(),
                look: open.file.look,
                properties: open.properties.clone(),
            };
            contents.faces.push((quad, face));
        }
        self.press_contents(contents);
    }

    /// The outline around the trash can or the copier.
    pub fn machine_mark(&self, aimed: &Option<Aimed>) -> Option<defenestrate_world::room::Place> {
        let machine = match aimed {
            Some(Aimed::Trash) => self.room.trash()?,
            Some(Aimed::Copier) => self.room.copier()?,
            _ => return None,
        };
        // Close to it, so that it fits from the side too, and clear of the floor.
        let mut place = machine.front().raised(-0.03);
        place.size -= vec2(0.02, 0.1);
        place.centre.y += 0.04;
        Some(place)
    }
}
