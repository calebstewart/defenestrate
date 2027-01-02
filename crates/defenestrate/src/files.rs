//! Rooms as you move between them and as the disk changes under them.

use crate::{
    app::{Aimed, App, Subject},
    lift::look_in,
    sound::Noise,
    ticks,
    windows::Spot,
};
use defenestrate_world::{
    board::Board,
    room::{File, Look, Room},
    scan::{Listing, scan},
    travel::{self, Exit, Journey, Kind, Trip},
    workspace::RoomId,
};
use glam::Vec3;
use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
use smithay::reexports::calloop::{Interest, LoopHandle, Mode, PostAction, generic::Generic};
use std::{
    env, io,
    os::fd::{AsFd, OwnedFd},
    path::Path,
    process::Command,
    time::Duration,
};

/// Changes come in bursts; wait for the end of one before looking.
const SETTLE: Duration = Duration::from_millis(120);
const NOTICE: Duration = Duration::from_millis(2600);

/// Watches the directory you are in.
pub struct Watch {
    events: OwnedFd,
    /// The directory you are in and the one above it.
    current: Vec<i32>,
    timer: LoopHandle<'static, App>,
    pending: bool,
}

impl Watch {
    pub fn new(events: LoopHandle<'static, App>) -> io::Result<Watch> {
        let fd = inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC)?;
        let source = Generic::new(fd.try_clone()?, Interest::READ, Mode::Level);
        events
            .insert_source(source, |_, fd, app: &mut App| {
                // What happened matters less than that something did.
                let mut buffer = [0u8; 4096];
                while matches!(rustix::io::read(fd.as_fd(), &mut buffer), Ok(1..)) {}
                app.watch.soon();
                Ok(PostAction::Continue)
            })
            .map_err(|e| io::Error::other(e.to_string()))?;
        Ok(Watch {
            events: fd,
            current: Vec::new(),
            timer: events,
            pending: false,
        })
    }

    /// Watch this directory from now on, or none.
    fn follow(&mut self, path: Option<&Path>) {
        for old in self.current.drain(..) {
            // Fails if the directory is gone, which ends the watch anyway.
            let _ = inotify::remove_watch(&self.events, old);
        }
        let Some(path) = path else {
            return;
        };
        let changes = WatchFlags::CREATE
            | WatchFlags::DELETE
            | WatchFlags::MOVED_FROM
            | WatchFlags::MOVED_TO
            | WatchFlags::DELETE_SELF
            | WatchFlags::MOVE_SELF
            | WatchFlags::ONLYDIR;
        match inotify::add_watch(&self.events, path, changes) {
            Ok(watch) => self.current.push(watch),
            Err(error) => tracing::warn!("{} will not update: {error}", path.display()),
        }
        // A deleted directory says nothing itself while any program, such as a
        // terminal you left there, still stands in it.
        let above = path.parent();
        let above = above.and_then(|p| inotify::add_watch(&self.events, p, changes).ok());
        self.current.extend(above);
        // Catches what changed between reading the directory and now.
        self.soon();
    }

    /// Look at the directory again shortly.
    fn soon(&mut self) {
        if self.pending {
            return;
        }
        let set = ticks::after(&self.timer, SETTLE, |app| {
            app.watch.pending = false;
            app.refresh();
            None
        });
        self.pending = set.is_ok();
    }
}

/// A path as people write it.
pub fn pretty(path: &Path) -> String {
    match env::home_dir().and_then(|home| path.strip_prefix(home).ok().map(Path::to_owned)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// What a room is called in the middle of a sentence.
pub fn called(room: &RoomId) -> String {
    match room {
        RoomId::Dir(path) => pretty(path),
        RoomId::Workspace(workspace) => format!("workspace {}", workspace.number()),
        RoomId::Roof => "the roof".into(),
        RoomId::Servers => "the server room".into(),
    }
}

/// And on its own.
pub fn titled(room: &RoomId) -> String {
    match room {
        RoomId::Dir(path) => pretty(path),
        RoomId::Workspace(workspace) => format!("Workspace {}", workspace.number()),
        RoomId::Roof => "The roof".into(),
        RoomId::Servers => "Server room".into(),
    }
}

impl App {
    /// Say something at the bottom of the screen for a moment.
    pub fn notice(&mut self, text: impl Into<String>) {
        self.notice_for(text, NOTICE);
    }

    pub fn notice_for(&mut self, text: impl Into<String>, time: Duration) {
        self.notice = Some((text.into(), ticks::now() + time));
        self.stale = true;
    }

    /// Set off through a door, portal or lift, if it leads anywhere. You may
    /// have `walked` into it, or only clicked it.
    pub fn leave_by(&mut self, exit: &Exit, walked: bool) {
        if self.trip.is_some() {
            return;
        }
        if exit.kind == Kind::Servers {
            return self.go_to_servers(exit);
        }
        // None leads anywhere else.
        let Some(to) = exit.to.dir() else {
            return;
        };
        match exit.kind {
            Kind::Boarded => {
                self.hear(Noise::Refused, exit.place.centre);
                self.notice(format!("{} is missing", pretty(to)));
                return;
            }
            Kind::LiftDown => return self.step_in(walked),
            Kind::FrontDoor => return self.log_out(),
            Kind::WayOut => return self.way_out(&exit.place, to),
            Kind::Door | Kind::Portal | Kind::LiftUp | Kind::Servers => {}
        }
        let found = look_in(to).or_else(|(why, at)| {
            // There is no other way out of there.
            let stuck = self.room.id == RoomId::Servers;
            let Some(above) = stuck.then(|| nearest_above(to)).flatten() else {
                return Err((why, at));
            };
            if !to.exists() {
                let (old, new) = (to.to_owned().into(), above.path.clone().into());
                self.move_windows(&old, &new);
            }
            self.news = Some(why);
            Ok(above)
        });
        match found {
            Ok(listing) => {
                let room = Room::new(&listing);
                if exit.kind == Kind::LiftUp {
                    self.ride_up(room);
                } else {
                    let mut trip = Trip::new(&self.camera, &exit.place, room);
                    trip.shuts = exit.kind == Kind::Door;
                    self.sounds.play(if trip.shuts {
                        Noise::DoorOpen
                    } else {
                        Noise::Portal
                    });
                    self.trip = Some(Journey::Walk(trip));
                }
                self.stale = true;
            }
            Err((why, _)) => {
                self.hear(Noise::Refused, exit.place.centre);
                self.notice(why);
            }
        }
    }

    /// Something in the room makes this noise.
    pub fn hear(&self, noise: Noise, at: Vec3) {
        self.sounds.play_from(noise, self.camera.at.distance(at));
    }

    /// Be in `room`, having come from `from`.
    pub fn enter(&mut self, room: Room, from: &RoomId) -> anyhow::Result<()> {
        self.bring_along(&room.id);
        self.bring_cards(&room.id);
        self.flights.clear();
        self.leave_files();
        self.arrive_at_clock();
        self.arrive_at_antenna(&room);
        self.keepsakes.clear_tosses();
        let news = self.news.take();
        self.notice(news.unwrap_or_else(|| titled(&room.id)));
        // What came of the trash matters more than where you are, so it has the last word.
        self.leave_trash();
        self.matches.leave();
        self.leave_servers(&room.id);
        self.camera = travel::arrive(&room, from);
        self.watch.follow(room.id.dir());
        self.drawer = 0;
        let below = |from: &&Path| from.parent() == room.id.dir();
        let last = from.dir().filter(below).and_then(Path::file_name);
        self.board = Board::new(&room.stops, last);
        // Or backing out of a room would take you straight back in, be it by
        // the way you came or by the lift you came out of. If you are not
        // walking, there is nothing to stop.
        let by_lift = last.is_some() && room.lift.is_some();
        let back = if by_lift { &room.id } else { from };
        self.refused = self.held.walking().then(|| back.clone());
        self.furnish(room)?;
        self.watch_units();
        // There may have come more units while you were on your way.
        self.refit_hall()
    }

    pub fn furnish(&mut self, room: Room) -> anyhow::Result<()> {
        let gl = self.renderer.with_context(std::sync::Arc::clone)?;
        let light = self.light();
        self.scene.enter(&gl, &room, light);
        self.room = room;
        self.check_gate();
        self.tidy();
        self.stale = true;
        Ok(())
    }

    /// Bring the room in line with its directory.
    fn refresh(&mut self) {
        let Some(dir) = self.room.id.dir() else {
            return;
        };
        let result = match scan(dir) {
            Ok(listing) => {
                let room = Room::new(&listing);
                if room == self.room {
                    return;
                }
                self.board.follow(&self.room.stops, &room.stops);
                let result = self.furnish(room);
                if self.room.lift.is_none() && self.focus.on() == Some(&Subject::Board) {
                    self.release();
                }
                self.keep_snapped();
                result
            }
            Err(error) => {
                tracing::info!("{} went away: {error}", dir.display());
                self.evacuate()
            }
        };
        if let Err(error) = result {
            tracing::error!("could not redraw the room: {error}");
        }
    }

    /// This directory no longer exists. Go, windows and all, to the nearest
    /// one above it that does.
    fn evacuate(&mut self) -> anyhow::Result<()> {
        let old = self.room.id.clone();
        let Some(listing) = old.dir().and_then(nearest_above) else {
            return Ok(());
        };
        let new = RoomId::Dir(listing.path.clone());
        self.leave_ladder();
        if self.focus.on().is_some() {
            self.release();
        }
        self.move_windows(&old, &new);
        self.trip = None;
        self.gate.take_if(|gate| gate.room == old);
        self.enter(Room::new(&listing), &old)?;
        self.notice(format!("{} is gone", called(&old)));
        Ok(())
    }

    /// The windows of a room that is gone, and its cards, hang in another from now on.
    pub fn move_windows(&mut self, old: &RoomId, new: &RoomId) {
        for index in 0..self.windows.len() {
            if self.windows[index].room == *old {
                let slot = self.free_slot(new);
                let window = &mut self.windows[index];
                window.room = new.clone();
                if matches!(window.spot, Spot::Wall(_) | Spot::Display(_)) {
                    window.spot = Spot::Wall(slot);
                }
            }
        }
        self.evacuate_cards(old, new);
    }

    /// Slide the top drawer open and look in. With a file in your hands, drop
    /// that in instead.
    pub fn open_cabinet(&mut self) {
        if let Some(id) = self.keepsake_in_hand() {
            return self.save_keepsake(id);
        }
        if let Some(id) = self.file_in_hand() {
            return self.use_file(id, &Aimed::Cabinet);
        }
        if self.room.files.is_empty() {
            self.notice("No files here");
            return;
        }
        let Some(view) = self.room.at_cabinet() else {
            return;
        };
        self.focus.snap(Subject::Cabinet, &self.camera, view);
        self.cursor = glam::vec2(0.5, 0.5);
    }

    /// Open a file from the cabinet with whatever the system uses for it.
    pub fn open_file(&mut self, file: &File) {
        if file.look == Look::Broken {
            self.notice(format!("{} leads nowhere", file.name.display()));
            return;
        }
        let opener = self.opener.clone();
        if let Some((program, args)) = opener.split_first() {
            let mut command = Command::new(program);
            command.args(args).arg(&file.path);
            if self.ask_for(command, false) {
                self.notice(format!("Opening {}", file.name.display()));
            }
        }
        self.release();
    }

    /// Which room a process comes from: the one its window is in now, or that
    /// of whatever we started it from.
    pub fn room_of(&self, mut pid: u32) -> Option<RoomId> {
        // Terminals and scripts start programs of their own, so look upwards.
        for _ in 0..32 {
            // Several terminals can share one process, each in its own room.
            // Then its windows say nothing.
            let mut rooms = self.windows.iter().filter(|w| w.pid == Some(pid));
            if let Some(first) = rooms.next()
                && rooms.all(|w| w.room == first.room)
            {
                return Some(first.room.clone());
            }
            if let Some((_, room)) = self.children.iter().find(|(c, _)| c.id() == pid) {
                return Some(room.clone());
            }
            pid = parent_of(pid).filter(|parent| *parent > 1)?;
        }
        None
    }
}

/// What is in the nearest directory above this one that is still there.
pub fn nearest_above(dir: &Path) -> Option<Listing> {
    let above = dir.ancestors().skip(1);
    above.filter_map(|path| scan(path).ok()).next()
}

pub fn parent_of(pid: u32) -> Option<u32> {
    u32::try_from(stat(pid, 1)?).ok()
}

/// When a process started, in no particular unit.
pub fn start_of(pid: u32) -> Option<u64> {
    stat(pid, 19)
}

/// One of the numbers the kernel keeps on a process, counting from its state.
fn stat(pid: u32, which: usize) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name comes second, in brackets, and may itself hold brackets.
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(which)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use defenestrate_world::workspace::Workspace;

    #[test]
    fn finds_parents() {
        assert_eq!(
            parent_of(std::process::id()),
            Some(std::os::unix::process::parent_id())
        );
        assert_eq!(parent_of(u32::MAX), None);
    }

    #[test]
    fn a_workspace_goes_by_its_number() {
        let room = RoomId::Workspace(Workspace::numbered(2).unwrap());
        assert_eq!(called(&room), "workspace 2");
        assert_eq!(titled(&room), "Workspace 2");
    }
}
