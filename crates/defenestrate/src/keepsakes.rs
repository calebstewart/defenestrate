//! Photos and tapes: in your bag, up in front of you, and on to a cabinet or out
//! of the window. They are nowhere on disk until you drop them into a cabinet,
//! and gone when you log out.

use crate::{
    app::{Aimed, App, Subject},
    disk::{Control, Link, Source, Trouble},
    files::pretty,
    launcher::Cargo,
    lens::Label,
    luggage::short,
    parcels::plain,
    render::{Contents, Kept, Print, lens as draw, png, rolodex::Face},
};
use defenestrate_world::{
    carry::{Build, Flight, Make},
    hands::{Item, between},
    lens::{PHOTO, TAPE, before_you},
    machines::{READY, Toss},
    room::Quad,
};
use glam::Vec2;
use jiff::ZonedDateTime;
use rustix::fs::{Access, access};
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

/// Seconds until a photo has come up, and when it starts to.
const DEVELOPING: f32 = 3.0;
const BLANK: f32 = 0.6;
/// How long the news of one stays.
const NEWS: Duration = Duration::from_secs(4);

struct Keepsake {
    id: u32,
    what: What,
    place: String,
    taken: ZonedDateTime,
    /// Seconds since it came out, or less than nothing until it does.
    age: f32,
    /// It is being saved, in this directory.
    work: Option<(PathBuf, Arc<Control>)>,
}

enum What {
    Photo {
        negative: Arc<Mutex<Negative>>,
        kept: Rc<Kept>,
    },
    Tape {
        file: Arc<File>,
        /// In seconds.
        length: f32,
        /// For the program that plays it.
        link: Option<Link>,
    },
}

/// The whole picture. It takes up less room as a PNG, and making one takes a
/// moment.
pub enum Negative {
    Raw { size: (u32, u32), rows: Vec<u8> },
    Png(Vec<u8>),
}

impl Negative {
    fn develop(&mut self) -> io::Result<&[u8]> {
        if let Negative::Raw { size: (w, h), rows } = self {
            *self = Negative::Png(png(*w, *h, rows).map_err(io::Error::other)?);
        }
        match self {
            Negative::Png(file) => Ok(file),
            Negative::Raw { .. } => Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

pub fn developed(negative: &Mutex<Negative>) -> io::Result<Vec<u8>> {
    let mut negative = negative.lock().unwrap_or_else(PoisonError::into_inner);
    negative.develop().map(<[u8]>::to_vec)
}

/// What one looks like, on its own.
#[derive(Clone)]
pub struct Sight {
    pub face: Face,
    /// The picture, and how far it has come up.
    picture: Option<(Rc<Kept>, f32)>,
}

impl Sight {
    pub fn show(&self, contents: &mut Contents, quad: Quad) {
        contents.faces.push((quad, self.face.clone()));
        contents.prints.extend(self.print(&quad));
    }

    /// The picture on it, if it lies like this.
    pub fn print(&self, quad: &Quad) -> Option<Print> {
        let (kept, shown) = self.picture.as_ref()?;
        Some(Print {
            quad: draw::fitted(&draw::on_photo(quad), kept.shape),
            texture: kept.texture,
            taken: kept.light,
            shown: *shown,
        })
    }
}

/// Minutes and seconds, as on a label.
fn length_of(seconds: f32) -> String {
    let all = seconds.round() as u64;
    format!("{}:{:02}", all / 60, all % 60)
}

impl Keepsake {
    fn noun(&self) -> &'static str {
        match self.what {
            What::Photo { .. } => "photo",
            What::Tape { .. } => "tape",
        }
    }

    /// At the start of a sentence.
    fn name(&self) -> String {
        match self.what {
            What::Photo { .. } => format!("Photo of {}", self.place),
            What::Tape { .. } => format!("Tape of {}", self.place),
        }
    }

    /// What its file is called.
    fn file_name(&self) -> String {
        let when = self.taken.strftime("%Y-%m-%d %H.%M.%S");
        match self.what {
            What::Photo { .. } => format!("Photo {when}.png"),
            What::Tape { .. } => format!("Tape {when}.mp4"),
        }
    }

    fn shape(&self) -> Vec2 {
        match self.what {
            What::Photo { .. } => PHOTO,
            What::Tape { .. } => TAPE,
        }
    }

    fn sight(&self) -> Sight {
        let place = self.place.clone();
        let date = self.taken.strftime("%b %-d %Y").to_string();
        match &self.what {
            What::Photo { kept, .. } => {
                let shown = ((self.age - BLANK) / DEVELOPING).clamp(0.0, 1.0);
                Sight {
                    face: Face::Photo { place, date },
                    picture: Some((kept.clone(), shown * shown * (3.0 - 2.0 * shown))),
                }
            }
            What::Tape { length, .. } => Sight {
                face: Face::Tape {
                    place,
                    date: self.taken.strftime("%b %-d %Y, %H:%M").to_string(),
                    length: length_of(*length),
                },
                picture: None,
            },
        }
    }
}

/// Why one was not saved, in words.
fn explain(what: &Keepsake, dir: &Path, trouble: &Trouble) -> String {
    let (noun, there) = (what.noun(), pretty(dir));
    match trouble {
        Trouble::Stopped => format!("Stopped. The {noun} is still with you"),
        Trouble::Taken => format!("{there} is full of {noun}s by that name"),
        Trouble::Unsafe => format!("The disk of {there} cannot promise not to overwrite files"),
        Trouble::Io(error) => match error.kind() {
            io::ErrorKind::PermissionDenied if access(dir, Access::WRITE_OK).is_err() => {
                format!("You may not put files in {there}")
            }
            io::ErrorKind::ReadOnlyFilesystem => {
                format!("Nothing can be written there: the {noun} stays with you")
            }
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
                format!("There is no room left for the {noun} in {there}")
            }
            io::ErrorKind::NotFound if !dir.exists() => format!("{there} is gone"),
            _ => format!("The {noun} stays with you: {}", plain(error)),
        },
        _ => format!("The {noun} stays with you"),
    }
}

#[derive(Default)]
pub struct Keepsakes {
    all: Vec<Keepsake>,
    next: u32,
    /// On their way into a drawer.
    tosses: Vec<(Toss, Sight)>,
}

impl Keepsakes {
    fn get(&self, id: u32) -> Option<&Keepsake> {
        self.all.iter().find(|what| what.id == id)
    }

    fn get_mut(&mut self, id: u32) -> Option<&mut Keepsake> {
        self.all.iter_mut().find(|what| what.id == id)
    }

    /// Those that are out of the camera.
    pub fn ids(&self) -> impl Iterator<Item = u32> {
        let out = self.all.iter().filter(|what| what.age >= 0.0);
        out.map(|what| what.id)
    }

    pub fn shape(&self, id: u32) -> Vec2 {
        self.get(id).map_or(PHOTO, Keepsake::shape)
    }

    pub fn sight(&self, id: u32) -> Option<Sight> {
        self.get(id).map(Keepsake::sight)
    }

    pub fn clear_tosses(&mut self) {
        self.tosses.clear();
    }

    /// What would be lost if you left now, in words, with so many tapes that are
    /// not done yet.
    fn unsaved(&self, running: usize) -> Option<String> {
        let tapes = self.all.iter().filter(|w| w.noun() == "tape").count();
        let photos = self.all.len() - tapes;
        let tapes = tapes + running;
        let count = |n: usize, noun: &str| match n {
            0 => None,
            1 => Some(format!("a {noun}")),
            n => Some(format!("{n} {noun}s")),
        };
        let parts = [count(photos, "photo"), count(tapes, "tape")];
        let words = parts.into_iter().flatten().collect::<Vec<_>>();
        let verb = if photos + tapes == 1 { "is" } else { "are" };
        (!words.is_empty()).then(|| format!("{} {verb} not saved", words.join(" and ")))
    }
}

/// Coming by them.
impl App {
    /// What would be lost if you left now, in words.
    pub fn unsaved(&self) -> Option<String> {
        self.keepsakes.unsaved(self.optics.unsaved())
    }

    /// What a photo of here says.
    pub fn place_name(&self) -> String {
        short(&self.room.id)
    }

    /// A photo comes out of the camera in so many seconds. The rows are from the
    /// bottom.
    pub fn keep_photo(&mut self, size: (u32, u32), rows: Vec<u8>, kept: Kept, wait: f32) {
        let negative = Arc::new(Mutex::new(Negative::Raw { size, rows }));
        let ours = negative.clone();
        let thread = thread::Builder::new().name("developing".into());
        let _ = thread.spawn(move || {
            let _ = rustix::process::nice(5);
            if let Err(error) = developed(&ours) {
                tracing::warn!("a photo did not come out: {error}");
            }
        });
        let what = What::Photo {
            negative,
            kept: Rc::new(kept),
        };
        let place = self.place_name();
        self.keep(what, place, ZonedDateTime::now(), -wait);
    }

    /// A tape is wound up, and if it stopped by itself it says why.
    pub fn keep_tape(&mut self, file: Arc<File>, length: f32, label: Label, why: Option<&str>) {
        let what = What::Tape {
            file,
            length,
            link: None,
        };
        let id = self.keep(what, label.place, label.started, 0.0);
        self.falls_in(id, why);
    }

    fn keep(&mut self, what: What, place: String, taken: ZonedDateTime, age: f32) -> u32 {
        let id = self.keepsakes.next;
        self.keepsakes.next += 1;
        self.keepsakes.all.push(Keepsake {
            id,
            what,
            place,
            taken,
            age,
            work: None,
        });
        id
    }

    /// See it drop into your bag, and hear of it.
    fn falls_in(&mut self, id: u32, why: Option<&str>) {
        let Some(name) = self.keepsakes.get(id).map(Keepsake::name) else {
            return;
        };
        let item = Item::Keepsake(id);
        self.pack(item);
        if self.focus.on() == Some(&Subject::Bag) {
            self.drop_in(item);
        }
        let text = match why {
            Some(why) => format!("{why}. It is in your bag"),
            None => format!("{name} is in your bag"),
        };
        if self.outside() {
            self.tell(text);
        } else {
            self.notice_for(text, NEWS);
        }
    }
}

/// In your hands.
impl App {
    pub fn keepsake_in_hand(&self) -> Option<u32> {
        match self.hands.held() {
            Item::Keepsake(id) if self.keepsakes.get(id).is_some() => Some(id),
            _ => None,
        }
    }

    pub fn keepsake_name(&self, id: u32) -> Option<String> {
        self.keepsakes.get(id).map(Keepsake::name)
    }

    /// The one you hold up, once it is there.
    fn print(&self) -> Option<&Keepsake> {
        let up = self.at_print() && self.held_up() >= 1.0;
        self.keepsakes.get(self.keepsake_in_hand().filter(|_| up)?)
    }

    /// Where it is, for its buttons.
    pub fn print_quad(&self) -> Option<Quad> {
        let shape = self.print()?.shape();
        Some(before_you(&self.camera, self.view_size(), shape))
    }

    /// Whether it is this that would be pasted now. And whether it can be played.
    pub fn print_is(&self) -> Option<(bool, bool)> {
        Some(match &self.print()?.what {
            What::Photo { negative, .. } => (self.is_on_top(|on| on.is_photo(negative)), false),
            What::Tape { file, .. } => (self.is_on_top(|on| on.is_tape(file)), true),
        })
    }

    /// A second right click: a photo goes down again, and a tape plays.
    pub fn use_print(&mut self) {
        match self.keepsake_in_hand() {
            Some(id) if self.keepsakes.shape(id) == TAPE => {
                self.lower();
                self.play_tape(id);
            }
            _ => self.lower(),
        }
    }

    /// Something beneath it, or it goes down again.
    pub fn click_print(&mut self) {
        // Nor does the second half of a double click.
        if self.held_up() >= 1.0 && !self.press_beneath() {
            self.lower();
        }
    }

    pub fn copy_print(&mut self) {
        let Some(print) = self.print() else {
            return;
        };
        let (place, name) = (print.place.clone(), print.file_name());
        match &print.what {
            What::Photo { negative, .. } => self.copy_photo(negative.clone(), place),
            What::Tape { file, length, .. } => {
                let date = print.taken.strftime("%b %-d %Y, %H:%M").to_string();
                let label = [place, date, length_of(*length)];
                self.copy_tape(file.clone(), name, label);
            }
        }
    }

    pub fn print_hint(&self) -> Option<String> {
        let noun = self.print()?.noun();
        Some(match noun {
            "tape" => "Right-click to play the tape, Esc to lower it".into(),
            _ => format!("Click anywhere else to lower the {noun}"),
        })
    }

    fn play_tape(&mut self, id: u32) {
        let Some(Keepsake {
            what: What::Tape { file, link, .. },
            ..
        }) = self.keepsakes.get_mut(id)
        else {
            return;
        };
        if link.is_none() {
            match Link::new(file, "mp4") {
                Ok(new) => *link = Some(new),
                Err(error) => {
                    let text = format!("Nothing can play the tape: {}", plain(&error));
                    return self.notice(text);
                }
            }
        }
        let path = link.as_ref().map(|link| link.path.clone());
        if let (Some((program, args)), Some(path)) = (self.opener.clone().split_first(), path) {
            let mut command = Command::new(program);
            command.args(args).arg(path);
            if self.ask_for(command, false) {
                self.notice("Playing the tape");
            }
        }
    }

    /// Drop it into the cabinet of this room.
    pub fn save_keepsake(&mut self, id: u32) {
        let Some(dir) = self.room.id.dir().map(Path::to_owned) else {
            return;
        };
        let Some(what) = self.keepsakes.all.iter_mut().find(|what| what.id == id) else {
            return;
        };
        if what.work.is_some() {
            return self.notice("That is still on its way");
        }
        let source = match &what.what {
            What::Photo { negative, .. } => {
                let negative = negative.clone();
                Source::Bytes(Box::new(move || developed(&negative)))
            }
            What::Tape { file, .. } => Source::File(file.clone()),
        };
        let name = what.file_name().into();
        let control = self.parcels.save(id, source, dir.clone(), name);
        what.work = Some((dir, control));
        self.stale = true;
    }

    /// The worker is done with one, one way or the other.
    pub fn saved(&mut self, id: u32, result: Result<PathBuf, Trouble>) {
        self.stale = true;
        let Some(what) = self.keepsakes.get_mut(id) else {
            return;
        };
        let Some((dir, _)) = what.work.take() else {
            return;
        };
        let to = match result {
            Ok(to) => to,
            Err(trouble) => {
                let text = explain(what, &dir, &trouble);
                return self.tell(text);
            }
        };
        let held = self.keepsake_in_hand() == Some(id);
        let shown = self.hands.shown() == Item::Keepsake(id) && !self.outside();
        if shown
            && self.room.id.is(&dir)
            && let Some(sight) = self.keepsakes.sight(id)
        {
            let from = self.arms.hold(&self.camera, self.keepsakes.shape(id));
            let goal = self.drop_in_drawer();
            let toss = Toss::new(from, goal, &self.camera, READY);
            self.keepsakes.tosses.push((toss, sight));
        }
        self.forget_keepsake(id);
        if held && !self.outside() && !self.hands_full() {
            let idle = self.keepsakes.all.iter();
            let mut idle = idle.filter(|what| what.age >= 0.0 && what.work.is_none());
            if let Some(next) = idle.next().map(|what| what.id) {
                self.take(Item::Keepsake(next));
            }
        }
        let name = to.file_name().unwrap_or_default().display();
        self.tell(format!("{name} is in {} now", pretty(&dir)));
    }

    /// Out of the window with it, for good.
    pub fn throw_out_keepsake(&mut self, id: u32) {
        let Some(what) = self.keepsakes.get(id) else {
            return;
        };
        if what.work.is_some() {
            return self.notice("That is still on its way");
        }
        let from = self.arms.hold(&self.camera, what.shape());
        let build = Build {
            make: match what.what {
                What::Photo { .. } => Make::Paper,
                What::Tape { .. } => Make::Box,
            },
            edge: 0.0,
            depth: 0.0,
        };
        let flight = Flight::new(from, build, &self.room);
        self.flights.push((flight, Cargo::Keepsake(what.sight())));
        self.sounds.throw(0.0);
        self.forget_keepsake(id);
    }

    /// Something that only takes files.
    pub fn refuse_keepsake(&mut self, id: u32, at: &Aimed) {
        let Some(noun) = self.keepsakes.get(id).map(Keepsake::noun) else {
            return;
        };
        self.notice(match at {
            Aimed::Trash => format!("The {noun} is not a file yet. Throw it out of the window"),
            _ => format!("The {noun} is not a file yet. Put it in a cabinet first"),
        });
    }

    fn forget_keepsake(&mut self, id: u32) {
        self.keepsakes.all.retain(|what| what.id != id);
        self.lose(Item::Keepsake(id));
        self.stale = true;
    }

    /// What a click would do with the one you hold.
    pub fn keepsake_hint(&self, aimed: &Option<Aimed>) -> Option<String> {
        let what = self.keepsakes.get(self.keepsake_in_hand()?)?;
        let noun = what.noun();
        if what.work.is_some() {
            return Some(format!("Saving the {noun}"));
        }
        match aimed {
            Some(Aimed::Cabinet) => Some(format!("Click to save the {noun} here")),
            Some(Aimed::Outside) if self.room.is_roof() => {
                Some(format!("Click to throw the {noun} over the railing"))
            }
            Some(Aimed::Outside) => Some(format!("Click to throw the {noun} out")),
            _ => None,
        }
    }

    /// What keeps you from logging out, if one is being saved.
    pub fn unsaved_yet(&self) -> Option<String> {
        let mut all = self.keepsakes.all.iter();
        all.find_map(|what| {
            let (dir, _) = what.work.as_ref()?;
            Some(format!(
                "{} is still on its way to {}",
                what.name(),
                pretty(dir)
            ))
        })
    }

    /// Move them on by `dt` seconds.
    pub fn work_keepsakes(&mut self, dt: f32) {
        let mut out = Vec::new();
        for what in &mut self.keepsakes.all {
            let before = what.age;
            what.age += dt;
            if before < 0.0 && what.age >= 0.0 {
                out.push(what.id);
            }
        }
        for id in out {
            self.falls_in(id, None);
        }
        self.keepsakes
            .tosses
            .retain_mut(|(toss, _)| toss.advance(dt));
    }

    /// Whether any of them is about to look different.
    pub fn developing(&self) -> bool {
        let fresh = |what: &Keepsake| match what.what {
            What::Photo { .. } => what.age < BLANK + DEVELOPING,
            What::Tape { .. } => false,
        };
        self.keepsakes.all.iter().any(fresh) || !self.keepsakes.tosses.is_empty()
    }

    pub fn keepsake_contents(&self, contents: &mut Contents) {
        if let Item::Keepsake(id) = self.hands.shown()
            && !self.arms.away()
            && let Some(sight) = self.keepsakes.sight(id)
        {
            let shape = self.keepsakes.shape(id);
            let hand = self.arms.hold(&self.camera, shape);
            let up = before_you(&self.camera, self.view_size(), shape);
            sight.show(contents, between(&hand, &up, self.held_up()));
        }
        for (toss, sight) in &self.keepsakes.tosses {
            if toss.flying() {
                sight.show(contents, toss.quad());
            }
        }
    }
}
