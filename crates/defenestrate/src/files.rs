//! Rooms as you move between them and as the disk changes under them.

use crate::{
    app::{Aimed, App, Subject},
    lift::look_in,
    sound::Noise,
    windows::Spot,
};
use defenestrate_world::{
    board::Board,
    camera::Camera,
    room::{File, Look, Room},
    scan::scan,
    travel::{self, Exit, Journey, Kind, Trip},
};
use glam::Vec3;
use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
use smithay::reexports::calloop::{
    Interest, LoopHandle, Mode, PostAction,
    generic::Generic,
    timer::{TimeoutAction, Timer},
};
use std::{
    env, io,
    os::fd::{AsFd, OwnedFd},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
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

    fn follow(&mut self, path: &Path) {
        for old in self.current.drain(..) {
            // Fails if the directory is gone, which ends the watch anyway.
            let _ = inotify::remove_watch(&self.events, old);
        }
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
        let timer = Timer::from_duration(SETTLE);
        let set = self.timer.insert_source(timer, |_, _, app| {
            app.watch.pending = false;
            app.refresh();
            TimeoutAction::Drop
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

impl App {
    /// Say something at the bottom of the screen for a moment.
    pub fn notice(&mut self, text: impl Into<String>) {
        self.notice_for(text, NOTICE);
    }

    pub fn notice_for(&mut self, text: impl Into<String>, time: Duration) {
        self.notice = Some((text.into(), Instant::now() + time));
        self.stale = true;
    }

    /// Set off through a door, portal or lift, if it leads anywhere. You may
    /// have `walked` into it, or only clicked it.
    pub fn leave_by(&mut self, exit: &Exit, walked: bool) {
        if self.trip.is_some() {
            return;
        }
        match exit.kind {
            Kind::Boarded => {
                self.hear(Noise::Refused, exit.place.centre);
                self.notice(format!("{} is missing", pretty(&exit.to)));
                return;
            }
            Kind::LiftDown => return self.step_in(walked),
            Kind::FrontDoor => return self.log_out(),
            Kind::Door | Kind::Portal | Kind::LiftUp => {}
        }
        match look_in(&exit.to) {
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
    pub fn enter(&mut self, room: Room, from: &Path) -> anyhow::Result<()> {
        self.bring_along(&room.path);
        self.bring_cards(&room.path);
        self.flights.clear();
        self.leave_files();
        self.leave_trash();
        self.camera = travel::arrive(&room, from);
        self.notice(pretty(&room.path));
        self.watch.follow(&room.path);
        self.drawer = 0;
        let last = from
            .file_name()
            .filter(|_| from.parent() == Some(&room.path));
        self.board = Board::new(&room.stops, last);
        // Or backing out of a room would take you straight back in, be it by
        // the way you came or by the lift you came out of. If you are not
        // walking, there is nothing to stop.
        let by_lift = last.is_some() && room.lift.is_some();
        let back = if by_lift { &room.path } else { from };
        self.refused = self.held.walking().then(|| back.to_owned());
        self.furnish(room)
    }

    fn furnish(&mut self, room: Room) -> anyhow::Result<()> {
        let gl = self.renderer.with_context(std::sync::Arc::clone)?;
        self.scene.enter(&gl, &room);
        self.room = room;
        self.check_gate();
        self.tidy();
        self.fit_all();
        self.stale = true;
        Ok(())
    }

    /// Bring the room in line with its directory.
    fn refresh(&mut self) {
        let result = match scan(&self.room.path) {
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
                tracing::info!("{} went away: {error}", self.room.path.display());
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
        let old = self.room.path.clone();
        let above = old.ancestors().skip(1);
        let Some(listing) = above.filter_map(|path| scan(path).ok()).next() else {
            return Ok(());
        };
        if self.focus.on().is_some() {
            self.release();
        }
        for index in 0..self.windows.len() {
            if self.windows[index].room == old {
                let slot = self.free_slot(&listing.path);
                let window = &mut self.windows[index];
                window.room = listing.path.clone();
                if matches!(window.spot, Spot::Wall(_)) {
                    window.spot = Spot::Wall(slot);
                }
            }
        }
        self.evacuate_cards(&old, &listing.path);
        self.trip = None;
        self.gate.take_if(|gate| gate.room == old);
        self.enter(Room::new(&listing), &old)?;
        self.notice(format!("{} is gone", pretty(&old)));
        Ok(())
    }

    /// Slide the top drawer open and look in. With a file in your hands, drop
    /// that in instead.
    pub fn open_cabinet(&mut self) {
        if let Some(id) = self.file_in_hand() {
            return self.use_file(id, &Aimed::Cabinet);
        }
        if self.room.files.is_empty() {
            self.notice("No files here");
            return;
        }
        let view: Camera = self.room.at_cabinet();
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
    pub fn room_of(&self, mut pid: u32) -> Option<PathBuf> {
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

    #[test]
    fn finds_parents() {
        assert_eq!(
            parent_of(std::process::id()),
            Some(std::os::unix::process::parent_id())
        );
        assert_eq!(parent_of(u32::MAX), None);
    }
}
