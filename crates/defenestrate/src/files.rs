//! Rooms as you move between them and as the disk changes under them.

use crate::app::{App, Subject};
use defenestrate_world::{
    camera::Camera,
    room::{FileLook, Room},
    scan::scan,
    travel::{self, Exit, Trip},
};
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
        self.notice = Some((text.into(), Instant::now() + NOTICE));
        self.stale = true;
    }

    /// Set off through a door or portal, if it leads anywhere.
    pub fn leave_by(&mut self, exit: &Exit) {
        if self.trip.is_some() {
            return;
        }
        if exit.broken {
            self.notice(format!("{} is missing", pretty(&exit.to)));
            return;
        }
        match scan(&exit.to) {
            Ok(listing) => {
                let room = Room::new(&listing);
                self.trip = Some(Trip::new(&self.camera, &exit.place, room));
                self.stale = true;
            }
            Err(error) => {
                let why = match error.kind() {
                    io::ErrorKind::PermissionDenied => "locked".to_owned(),
                    io::ErrorKind::NotFound => "gone".to_owned(),
                    _ => format!("closed: {error}"),
                };
                self.notice(format!("{} is {why}", pretty(&exit.to)));
            }
        }
    }

    /// Be in `room`, having come from `from`.
    pub fn enter(&mut self, room: Room, from: &Path) -> anyhow::Result<()> {
        self.camera = travel::arrive(&room, from);
        self.notice(pretty(&room.path));
        self.watch.follow(&room.path);
        self.drawer = 0;
        // Or backing out of a room would take you straight back in.
        self.refused = Some(from.to_owned());
        self.furnish(room)
    }

    fn furnish(&mut self, room: Room) -> anyhow::Result<()> {
        let gl = self.renderer.with_context(std::sync::Arc::clone)?;
        self.scene.enter(&gl, &room);
        self.room = room;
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
                // Hallways grow at the far end: stay as far from the entrance.
                self.camera.at.z += (room.size.y - self.room.size.y) / 2.0;
                let result = self.furnish(room);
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
                self.windows[index].room = listing.path.clone();
                self.windows[index].slot = slot;
            }
        }
        self.trip = None;
        self.enter(Room::new(&listing), &old)?;
        self.notice(format!("{} is gone", pretty(&old)));
        Ok(())
    }

    /// Slide the top drawer open and look in.
    pub fn open_cabinet(&mut self) {
        if self.room.files.is_empty() {
            self.notice("No files here");
            return;
        }
        let view: Camera = self.room.at_cabinet();
        self.focus.snap(Subject::Cabinet, &self.camera, view);
        self.cursor = glam::vec2(0.5, 0.5);
    }

    /// Open a file from the cabinet with whatever the system uses for it.
    pub fn open_file(&mut self, index: usize) {
        let Some(file) = self.room.files.get(index).cloned() else {
            return;
        };
        if file.look == FileLook::Broken {
            self.notice(format!("{} leads nowhere", file.name.display()));
            return;
        }
        let opener = self.opener.clone();
        if let Some((program, args)) = opener.split_first() {
            let mut command = Command::new(program);
            command.args(args).arg(&file.path);
            if self.launch(command) {
                self.notice(format!("Opening {}", file.name.display()));
            }
        }
        self.release();
    }

    /// Which room a process belongs in: that of whatever we started it from.
    pub fn room_of(&self, pid: i32) -> PathBuf {
        let mut pid = u32::try_from(pid).unwrap_or(0);
        // Terminals and scripts start programs of their own, so look upwards.
        for _ in 0..32 {
            if let Some((_, room)) = self.children.iter().find(|(c, _)| c.id() == pid) {
                return room.clone();
            }
            match parent_of(pid) {
                Some(parent) if parent > 1 => pid = parent,
                _ => break,
            }
        }
        self.room.path.clone()
    }
}

fn parent_of(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name comes second, in brackets, and may itself hold brackets.
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(1)?.parse().ok()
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
