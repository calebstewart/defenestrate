//! The clipboard in your bag, which is the real one: whatever any app copies becomes a page
//! on it, and what you hold can be put on it too. The page on top is what gets pasted. How
//! copies come in and go out is in `wayland/selection.rs`.
//!
//! For as long as an app has what it copied, it is the app that answers whoever pastes it.
//! Once it does not, the page stands in. All of it is in memory, and gone when you log out.
//!
//! What a password manager says is secret is never read, and gets no page.

pub mod history;
pub mod presses;

use crate::{
    app::{App, Id, Subject},
    disk::{Names, Seen},
    keepsakes::Negative,
    launcher,
    render::{
        Contents, Sign,
        clipboard::{self as draw, Flag, MORE, Page as Sheet, Scan, Shows},
        rolodex::Face,
        text::Text,
    },
    sound::Noise,
    wayland::selection::{Nobody, PATIENCE},
};
use anyhow::{Result, anyhow};
use defenestrate_world::{
    clerk::plain,
    clipboard::{FLAGS, Pose, Spot, TURN, flagged},
    hands::Item,
    room::Quad,
};
use glam::{Vec3, vec2};
use history::{Checked, Copied, History, check};
use smithay::reexports::calloop::{
    LoopHandle,
    channel::{self, Sender},
    ping::{Ping, make_ping},
};
use std::{
    fs::File,
    os::fd::OwnedFd,
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

const KEY_ESC: u32 = 1;
const KEY_ENTER: u32 = 28;
const KEY_G: u32 = 34;
const KEY_KEYPAD_ENTER: u32 = 96;
const KEY_HOME: u32 = 102;
const KEY_UP: u32 = 103;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_END: u32 = 107;
const KEY_DOWN: u32 = 108;
const KEY_DELETE: u32 = 111;

/// Seconds to hold it up, and to lower it.
const RAISE: f32 = 0.22;
/// Who copied what you held.
const YOU: &str = "your hands";

/// An app has the last copy, and answers for it.
pub struct Live {
    /// Its page, if it has one.
    pub page: Option<u32>,
    /// What you typed in then.
    pub window: Option<Id>,
    /// The types it has of something that it copied while you were out.
    pub unread: Option<Vec<String>>,
    /// The types it has of a picture, for if there is nothing in the text.
    pub pictures: Vec<String>,
}

/// What a thread of ours has to say.
pub enum News {
    /// What an app copied has been read, if this is still the last copy.
    Read {
        copy: u64,
        what: Copied,
        from: String,
        at: String,
    },
    /// A photo can be seen on its page now, and is so many bytes large.
    Scanned(u32, Option<Scan>, usize),
    /// A tape has a name.
    Named(Arc<File>, std::io::Result<Copied>),
    /// The files on it were looked at.
    Checked(Checked),
}

/// A page on its way over the clip, or back.
struct Turn {
    moving: Option<u32>,
    under: Option<u32>,
    back: bool,
    time: f32,
}

pub struct Clipboard {
    pub history: History,
    /// Over the pages is something secret, in an envelope.
    pub secret: bool,
    pub live: Option<Live>,
    /// The number of the last copy that an app made.
    pub copies: u64,
    /// Whoever reads the last one stops once this is gone.
    pub wanted: Option<OwnedFd>,
    /// How long an app may take to say something.
    pub patience: Duration,
    pub nobody: Option<Nobody>,
    /// An app has gone, which may have had the last copy.
    pub gone: Ping,
    pub news: Sender<News>,
    /// How many threads work on what you put on it yourself.
    working: usize,
    /// The tapes that are about to get a name.
    naming: Vec<Arc<File>>,
    /// Somebody looks at the files, and has to do so again after that.
    checking: bool,
    again: bool,
    /// Where tapes get a name.
    names: Option<Arc<Names>>,
    /// The page you look at while you hold it up. None is the envelope, or an empty board.
    looking: Option<u32>,
    up: f32,
    turn: Option<Turn>,
}

impl Clipboard {
    pub fn new(events: &LoopHandle<'static, App>) -> Result<Clipboard> {
        let (news, heard) = channel::channel();
        events
            .insert_source(heard, |event, _, app| {
                if let channel::Event::Msg(news) = event {
                    app.hear_of_copy(news);
                }
            })
            .map_err(|e| anyhow!("event loop: {e}"))?;
        let (gone, left) = make_ping()?;
        events
            .insert_source(left, |_, _, app| app.look_after_copy())
            .map_err(|e| anyhow!("event loop: {e}"))?;
        Ok(Clipboard {
            history: History::default(),
            secret: false,
            live: None,
            copies: 0,
            wanted: None,
            patience: PATIENCE,
            nobody: None,
            gone,
            news,
            working: 0,
            naming: Vec::new(),
            checking: false,
            again: false,
            names: None,
            looking: None,
            up: 0.0,
            turn: None,
        })
    }

    /// Whether threads of ours are at work that wait for nobody else.
    pub fn working(&self) -> bool {
        self.working > 0
    }

    /// Nobody needs what is being read now.
    pub fn stop_reading(&mut self) {
        self.copies += 1;
        self.wanted = None;
    }

    /// What is on top, unless that is an envelope.
    fn top(&self) -> Option<u32> {
        let first = self.history.pages.first().map(|page| page.id);
        first.filter(|_| !self.secret)
    }

    /// The page that is pasted now. None while an app has something that is on none yet.
    fn pasted(&self) -> Option<u32> {
        let live = self.live.as_ref();
        self.top()
            .filter(|top| live.is_none_or(|live| live.page == Some(*top)))
    }
}

/// What gets on it.
impl App {
    /// The name of the app that you type in.
    pub fn who_copies(&mut self) -> String {
        self.find_rolodex();
        let app = self.focused().and_then(|window| {
            let id = launcher::app_id(window);
            let named = id.as_deref().and_then(|id| self.app_named(id));
            named.or(id).or_else(|| window.own_title())
        });
        app.map(|app| plain(&app, 30))
            .filter(|app| !app.trim().is_empty())
            .unwrap_or_else(|| "a program".into())
    }

    fn hear_of_copy(&mut self, news: News) {
        self.stale = true;
        match news {
            // Something else was copied while this was on its way.
            News::Read { copy, .. } if copy != self.clipboard.copies => {}
            News::Read {
                what: Copied::Nothing,
                from,
                at,
                ..
            } => self.read_rest(from, at),
            News::Read { what, from, at, .. } => {
                self.add_page(what, &from, &at);
            }
            News::Scanned(page, scan, size) => {
                self.clipboard.working -= 1;
                self.clipboard.history.scanned(page, scan, size);
                self.keep_looking();
            }
            News::Named(tape, named) => {
                self.clipboard.working -= 1;
                self.clipboard.naming.retain(|own| !Arc::ptr_eq(own, &tape));
                match named {
                    Ok(what) => self.copy_from_hands(what),
                    Err(error) => self.tell(format!(
                        "The tape cannot be put on the clipboard: {}",
                        crate::parcels::plain(&error)
                    )),
                }
            }
            News::Checked(files) => {
                self.clipboard.working -= 1;
                self.clipboard.checking = false;
                let before = self.is_on_top(Copied::is_gone);
                self.clipboard.history.checked(files);
                let after = self.is_on_top(Copied::is_gone);
                if before != after && self.clipboard.live.is_none() {
                    self.serve();
                }
                if std::mem::take(&mut self.clipboard.again) {
                    self.look_after_files();
                }
            }
        }
    }

    /// A new page, or an old one with the same on it, comes on top.
    pub fn add_page(&mut self, what: Copied, from: &str, at: &str) -> u32 {
        let was_on_top =
            self.clipboard.looking.is_none() || self.clipboard.looking == self.clipboard.top();
        let id = self.clipboard.history.add(what, from, at);
        self.clipboard.secret = false;
        if let Some(live) = &mut self.clipboard.live {
            live.page = Some(id);
        } else {
            self.serve();
        }
        if was_on_top {
            self.clipboard.looking = Some(id);
            self.clipboard.turn = None;
        }
        self.keep_looking();
        if !self.outside() {
            self.sounds.play(Noise::FolderFlick);
        }
        self.stale = true;
        id
    }

    /// You look at a page that is there.
    fn keep_looking(&mut self) {
        let clipboard = &mut self.clipboard;
        let there = |id: Option<u32>| id.is_some_and(|id| clipboard.history.get(id).is_some());
        if clipboard.looking.is_some() && !there(clipboard.looking) {
            clipboard.looking = clipboard.top();
        }
        if clipboard.looking.is_none() && !clipboard.secret {
            clipboard.looking = clipboard.top();
        }
        clipboard.turn.take_if(|turn| {
            turn.moving.is_some() && !there(turn.moving)
                || turn.under.is_some() && !there(turn.under)
        });
    }

    /// Nothing is in an envelope any more, or something is.
    pub fn seal(&mut self, secret: bool) {
        let before = std::mem::replace(&mut self.clipboard.secret, secret);
        if secret {
            self.clipboard.looking = None;
            self.clipboard.turn = None;
            if !self.outside() {
                self.sounds.play(Noise::FolderFlick);
            }
        } else if before {
            self.keep_looking();
        }
        self.stale = true;
    }

    /// The app that had the last copy does not have it any more.
    pub fn take_over(&mut self) {
        if let Some(Live { page, .. }) = self.clipboard.live.take() {
            self.clipboard.history.forget_what_only_an_app_had(page);
        }
        self.seal(false);
        self.keep_looking();
        self.serve();
    }

    /// Something that you hold, or held.
    fn copy_from_hands(&mut self, what: Copied) {
        self.clipboard.stop_reading();
        if let Some(Live { page, .. }) = self.clipboard.live.take() {
            self.clipboard.history.forget_what_only_an_app_had(page);
        }
        let at = self.clock.written("%-H:%M");
        let photo = match &what {
            Copied::Photo { negative, .. } => Some(negative.clone()),
            _ => None,
        };
        let id = self.add_page(what, YOU, &at);
        let Some(negative) = photo.filter(|_| self.clipboard.history.unseen(id)) else {
            return;
        };
        let news = self.clipboard.news.clone();
        self.clipboard.working += 1;
        self.in_the_background(move || {
            let file = crate::keepsakes::developed(&negative).ok().map(Arc::new);
            let size = file.as_ref().map_or(0, |file| file.len());
            let scan = file.as_ref().and_then(Scan::read);
            let _ = news.send(News::Scanned(id, scan, size));
        });
    }

    /// What takes too long to wait for. False if nobody does it.
    fn in_the_background(&mut self, work: impl FnOnce() + Send + 'static) -> bool {
        let thread = thread::Builder::new().name("clipboard".into());
        if let Err(error) = thread.spawn(work) {
            // It was dropped, and will say nothing.
            self.clipboard.working -= 1;
            tracing::warn!("the clipboard misses something: {error}");
            return false;
        }
        true
    }

    pub fn copy_file(&mut self, file: Seen) {
        self.copy_from_hands(Copied::files(vec![file]));
    }

    pub fn copy_photo(&mut self, negative: Arc<Mutex<Negative>>, place: String) {
        self.copy_from_hands(Copied::Photo {
            negative,
            place,
            scan: None,
            size: 0,
        });
    }

    /// Nothing could paste a tape that has no name, so it gets one first.
    pub fn copy_tape(&mut self, file: Arc<File>, name: String, label: [String; 3]) {
        let (naming, tape) = (&mut self.clipboard.naming, file.clone());
        if naming.iter().any(|own| Arc::ptr_eq(own, &tape)) {
            return;
        }
        naming.push(tape.clone());
        self.clipboard.working += 1;
        let names = match &self.clipboard.names {
            Some(names) => names.clone(),
            None => match Names::new().map(Arc::new) {
                Ok(names) => self.clipboard.names.insert(names).clone(),
                Err(error) => return self.hear_of_copy(News::Named(tape, Err(error))),
            },
        };
        let news = self.clipboard.news.clone();
        let own = tape.clone();
        let begun = self.in_the_background(move || {
            let named = names.name(&file, &name).map(|named| Copied::Tape {
                file,
                seen: Seen::look(&named.path),
                gone: false,
                _named: named,
                label,
            });
            let _ = news.send(News::Named(own, named));
        });
        if !begun {
            self.clipboard.naming.retain(|own| !Arc::ptr_eq(own, &tape));
        }
    }

    /// Whether this is what would be pasted now.
    pub fn is_on_top(&self, is: impl FnOnce(&Copied) -> bool) -> bool {
        let clipboard = &self.clipboard;
        let page = clipboard.pasted().and_then(|id| clipboard.history.get(id));
        page.is_some_and(|page| is(&page.what))
    }

    /// You dropped a file somewhere else, so that is where it is pasted from.
    pub fn follow_file(&mut self, from: &Seen, to: &Path) {
        if self.clipboard.history.follow(from, to) {
            self.stale = true;
            // It may have seemed gone on its way.
            if self.clipboard.live.is_none() {
                self.serve();
            }
        }
    }

    /// See whether the files on it are where they were. A disk may take long to say so, and
    /// nobody waits for that.
    pub fn look_after_files(&mut self) {
        if self.clipboard.checking {
            self.clipboard.again = true;
            return;
        }
        let files = self.clipboard.history.files();
        if files.is_empty() {
            return;
        }
        let news = self.clipboard.news.clone();
        self.clipboard.working += 1;
        self.clipboard.checking = self.in_the_background(move || {
            let _ = news.send(News::Checked(check(files)));
        });
    }
}

/// Held up in front of you.
impl App {
    pub fn at_clipboard(&self) -> bool {
        self.focus.on() == Some(&Subject::Clipboard)
    }

    pub fn open_clipboard(&mut self) {
        self.clipboard.looking = self.clipboard.top();
        self.clipboard.turn = None;
        self.look_after_copy();
        self.look_after_files();
        self.focus.stand(Subject::Clipboard);
        self.cursor = vec2(0.5, 0.5);
        self.notice = None;
        self.stale = true;
    }

    pub fn lower_clipboard(&mut self) {
        if self.at_clipboard() {
            self.release();
        }
    }

    /// Nobody outside sees it.
    pub fn put_clipboard_away(&mut self) {
        if self.at_clipboard() {
            self.focus.release(&self.camera);
        }
        self.clipboard.up = 0.0;
        self.clipboard.turn = None;
    }

    fn clipboard_pose(&self) -> Pose {
        let view = self.view_size();
        self.arms
            .hold_clipboard(&self.camera, self.clipboard.up, view)
    }

    /// Where among the pages the one you look at is.
    fn place_of_page(&self) -> Option<usize> {
        let looking = self.clipboard.looking?;
        let mut pages = self.clipboard.history.pages.iter();
        pages.position(|page| page.id == looking)
    }

    fn flags(&self) -> std::ops::Range<usize> {
        let count = self.clipboard.history.pages.len();
        flagged(self.place_of_page().unwrap_or(0), count)
    }

    /// What of it the mouse is on.
    fn on_clipboard(&self) -> Option<Spot> {
        let flags = self.flags();
        let wide = self.place_of_page().map(|at| at - flags.start);
        let way = self.camera.through(self.cursor, self.view_size());
        let pose = self.clipboard_pose();
        pose.pointed(self.camera.at, way, flags.len(), wide)
    }

    pub fn click_clipboard(&mut self) {
        // Nor does the second half of a double click.
        if self.clipboard.up < 1.0 {
            return;
        }
        match self.on_clipboard() {
            Some(Spot::Page) => self.pick_page(),
            Some(Spot::Flag(row)) => self.flip_to(self.flags().start + row),
            Some(Spot::Board) => {}
            None => self.lower_clipboard(),
        }
    }

    pub fn clipboard_key(&mut self, code: u32) {
        let last = self.clipboard.history.pages.len().saturating_sub(1);
        match code {
            KEY_ESC | KEY_G => self.lower_clipboard(),
            _ if self.clipboard.up < 1.0 => {}
            KEY_ENTER | KEY_KEYPAD_ENTER => self.pick_page(),
            KEY_DOWN | KEY_RIGHT => self.flip_by(1),
            KEY_UP | KEY_LEFT => self.flip_by(-1),
            KEY_HOME => self.flip_to(0),
            KEY_END => self.flip_to(last),
            KEY_DELETE => self.tear_off(),
            _ => {}
        }
    }

    pub fn clipboard_wheel(&mut self, y: f64) {
        let by = self.hands.turn(y);
        if by != 0 && self.clipboard.up >= 1.0 {
            self.flip_by(by);
        }
    }

    fn flip_by(&mut self, by: isize) {
        let to = match self.place_of_page() {
            Some(at) => at.checked_add_signed(by),
            // Away from the envelope, but not back to it.
            None => (by > 0).then_some(0),
        };
        if let Some(to) = to {
            self.flip_to(to);
        }
    }

    fn flip_to(&mut self, to: usize) {
        let from = self.place_of_page();
        let Some(page) = self.clipboard.history.pages.get(to).map(|page| page.id) else {
            return;
        };
        let under = self.clipboard.looking;
        if under == Some(page) {
            return;
        }
        let back = from.is_some_and(|from| to < from);
        self.clipboard.turn = Some(if back {
            Turn {
                moving: Some(page),
                under,
                back,
                time: 0.0,
            }
        } else {
            Turn {
                moving: under,
                under: Some(page),
                back,
                time: 0.0,
            }
        });
        self.clipboard.looking = Some(page);
        self.look_after_files();
        self.sounds.play(Noise::FolderFlick);
        self.notice = None;
        self.stale = true;
    }

    /// Paste the page you look at from now on.
    fn pick_page(&mut self) {
        let Some(id) = self.clipboard.looking else {
            return self.lower_clipboard();
        };
        let page = self.clipboard.history.get(id);
        if page.is_some_and(|page| page.what.is_gone()) {
            self.sounds.play(Noise::Refused);
            return self.notice("There is nothing left of that to paste");
        }
        if self.clipboard.pasted() != Some(id) {
            self.clipboard.stop_reading();
            self.clipboard.history.raise(id);
            self.clipboard.secret = false;
            if let Some(Live { page, .. }) = self.clipboard.live.take() {
                self.clipboard.history.forget_what_only_an_app_had(page);
            }
            self.serve();
        }
        self.sounds.play(Noise::Card);
        self.lower_clipboard();
    }

    fn tear_off(&mut self) {
        let Some((at, id)) = self.place_of_page().zip(self.clipboard.looking) else {
            return;
        };
        let pasted = self.clipboard.pasted() == Some(id);
        self.clipboard.history.tear(id);
        self.sounds.play(Noise::Crumple);
        if pasted {
            self.clipboard.live = None;
            self.serve();
        }
        let pages = &self.clipboard.history.pages;
        let next = pages.get(at).or(pages.last());
        self.clipboard.looking = next.map(|page| page.id);
        self.clipboard.turn = None;
        self.stale = true;
    }

    /// Move it on by `dt` seconds.
    pub fn work_clipboard(&mut self, dt: f32) {
        // Whatever came to your hands meanwhile lowers it.
        if self.at_clipboard() && self.hands.held() != Item::Clipboard {
            self.release();
        }
        let up = self.at_clipboard() && self.hands.shown() == Item::Clipboard;
        let by = if up { dt } else { -dt } / RAISE;
        let clipboard = &mut self.clipboard;
        clipboard.up = (clipboard.up + by).clamp(0.0, 1.0);
        if !up && clipboard.up == 0.0 {
            clipboard.turn = None;
        }
        if let Some(turn) = &mut clipboard.turn {
            turn.time += dt;
        }
        clipboard.turn.take_if(|turn| turn.time >= TURN);
    }

    pub fn clipboard_moving(&self) -> bool {
        let up = self.at_clipboard() && self.hands.shown() == Item::Clipboard;
        self.clipboard.turn.is_some() || self.clipboard.up != up as u8 as f32
    }

    pub fn clipboard_caption(&self) -> Option<String> {
        if let Some((news, _)) = &self.notice {
            return Some(news.clone());
        }
        let clipboard = &self.clipboard;
        Some(match clipboard.looking {
            None if clipboard.secret => "Only its app knows this. It gets no page".into(),
            None => "Copy something in any app, and it is here".into(),
            Some(id) if clipboard.pasted() == Some(id) => {
                "This is what you paste. Delete tears it off".into()
            }
            Some(_) => "Click the page to paste it next. Delete tears it off".into(),
        })
    }

    /// What is on this page, or on the envelope's.
    fn clipboard_sheet(&self, page: Option<u32>) -> Face {
        let page = page.and_then(|id| self.clipboard.history.get(id));
        let sheet = match page {
            Some(page) => page.sheet().clone(),
            None => Sheet {
                shows: if self.clipboard.secret {
                    Shows::Secret
                } else {
                    Shows::Nothing
                },
                foot: String::new(),
            },
        };
        Face::Copied(Box::new(sheet))
    }

    pub fn clipboard_contents(&self, contents: &mut Contents) {
        if self.hands.shown() != Item::Clipboard || self.arms.away() {
            return;
        }
        let pose = self.clipboard_pose();
        let clipboard = &self.clipboard;
        if clipboard.up == 0.0 {
            draw::board(&mut contents.props, &pose, false);
            let face = self.clipboard_sheet(clipboard.top());
            return contents.faces.push((pose.page(), face));
        }
        let first = clipboard.history.pages.first().map(|page| page.id);
        let over = clipboard.looking != first || (clipboard.secret && first.is_some());
        let over = over && clipboard.looking.is_some();
        draw::board(&mut contents.props, &pose, over);
        match &clipboard.turn {
            Some(turn) => {
                let t = turn.time / TURN;
                let (quad, back) = pose.turning(if turn.back { 1.0 - t } else { t });
                contents
                    .faces
                    .push((pose.page(), self.clipboard_sheet(turn.under)));
                if back {
                    draw::back(&mut contents.props, &quad);
                } else {
                    contents
                        .faces
                        .push((quad, self.clipboard_sheet(turn.moving)));
                }
            }
            None => {
                let face = self.clipboard_sheet(clipboard.looking);
                contents.faces.push((pose.page(), face));
            }
        }
        if clipboard.up >= 1.0 && self.at_clipboard() {
            self.flag_contents(contents, &pose);
        }
    }

    fn flag_contents(&self, contents: &mut Contents, pose: &Pose) {
        let on = self.on_clipboard();
        if on == Some(Spot::Page) && self.clipboard.looking.is_some() {
            draw::around(&mut contents.props, pose);
        }
        let flags = self.flags();
        let pages = &self.clipboard.history.pages;
        for (row, page) in pages[flags.clone()].iter().enumerate() {
            let now = self.clipboard.looking == Some(page.id);
            let (says, kind) = page.what.flag();
            let flag = Flag {
                says,
                kind,
                now,
                hot: on == Some(Spot::Flag(row)),
            };
            contents.faces.push((pose.flag(row, now), Face::Flag(flag)));
        }
        let more = pages.len() - flags.len();
        if more > 0 {
            let place = pose.flag(FLAGS, false);
            let unit = place.across / 700.0;
            let text = Text::line(format!("{more} more"), 48, 560);
            contents.signs.push(Sign {
                text,
                centre: place.centre + place.across * 0.06,
                before: 0.5,
                right: unit,
                down: place.down.normalize_or(Vec3::NEG_Y) * unit.length(),
                paper: MORE[0],
                ink: MORE[1],
                marker: MORE[0],
            });
        }
    }

    /// The clipboard as it lies in the bag.
    pub fn lying_clipboard(&self, contents: &mut Contents, quad: &Quad) {
        let pose = Pose::on(quad);
        draw::board(&mut contents.props, &pose, false);
        let face = self.clipboard_sheet(self.clipboard.top());
        contents.faces.push((pose.page(), face));
    }
}

#[cfg(test)]
impl App {
    /// Where on the picture, from 0 to 1, this spot of it is while you hold it up.
    pub fn at_spot(&self, spot: Spot) -> glam::Vec2 {
        let pose = self.clipboard_pose();
        let at = match spot {
            Spot::Page => pose.page().centre,
            Spot::Flag(row) => {
                let quad = pose.flag(row, false);
                quad.centre + quad.across * 0.3
            }
            Spot::Board => pose.point(vec2(15.0, 400.0), 0.0),
        };
        self.seen_at(at)
    }

    pub fn clipboard_up(&self) -> bool {
        self.at_clipboard() && !self.clipboard_moving()
    }

    /// What is on each page, as its flag says it.
    pub fn page_names(&self) -> Vec<String> {
        let pages = self.clipboard.history.pages.iter();
        pages.map(|page| page.what.flag().0).collect()
    }
}
