//! Who plays the apps: little ones, in our own process. They hear what the world says
//! whenever it has said something, and the world what they say, until nobody says any more.
//! So every picture is the same each time, however busy the computer is.

use super::wait_for;
use crate::{
    app::App,
    little_app::{Closing, LittleApp, Setup},
    ticks, wayland,
};
use anyhow::{Result, ensure};
use smithay::reexports::calloop::EventLoop;
use std::{
    cell::RefCell,
    fs::File,
    os::unix::{fs::FileExt, net::UnixStream},
    process::Command,
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use wayland_client::Connection;

/// How long one hangs that comes to its senses.
const NAP: Duration = Duration::from_secs(5);

/// What an app is like.
#[derive(Debug, Clone, Copy, Default)]
pub struct Manner {
    pub closing: Closing,
    /// It draws as often as it is let.
    pub draws: bool,
    /// It notes down what it is told to be like.
    pub noted: bool,
}

#[derive(Default)]
pub struct Troupe {
    /// The programs that the world wanted to start, and nobody has played yet.
    pub asked: Rc<RefCell<Vec<Command>>>,
    /// What those that open from now on are like.
    pub manner: Manner,
    pub apps: Vec<Played>,
}

pub struct Played {
    /// None once it has quit.
    app: Option<LittleApp>,
    log: File,
    frames: Option<File>,
    orders: Option<File>,
    /// It hangs until then, or for good.
    hangs: Option<Option<Instant>>,
}

/// The app writes to the same open file, perhaps on a thread of its own right now. So this
/// leaves alone how far that has got.
fn lines(file: &File) -> Vec<String> {
    let mut all = vec![0; file.metadata().unwrap().len() as usize];
    file.read_exact_at(&mut all, 0).unwrap();
    let all = String::from_utf8(all).unwrap();
    all.lines().map(str::to_owned).collect()
}

impl Played {
    /// What happened to it, a line each.
    pub fn log(&self) -> Vec<String> {
        lines(&self.log)
    }

    /// The scales and sizes that it was told.
    pub fn orders(&self) -> Vec<String> {
        lines(self.orders.as_ref().expect("it does not note them"))
    }

    /// How often it was let draw.
    pub fn frames(&self) -> u64 {
        let frames = self.frames.as_ref().expect("it does not draw");
        frames.metadata().unwrap().len()
    }

    /// Have it do something by itself. See `LittleApp::cue`.
    pub fn cue(&mut self, what: &str) {
        let app = self.app.as_mut().expect("it has quit");
        assert_eq!(app.cue(what), "ok");
    }

    /// It is gone at once, as if something killed it.
    pub fn kill(&mut self) {
        self.app = None;
    }

    fn hangs(&mut self) -> bool {
        if let Some(Some(until)) = self.hangs
            && ticks::now() >= until
        {
            self.hangs = None;
        }
        self.hangs.is_some()
    }
}

impl Troupe {
    /// Everybody says what they have to say.
    pub fn play(&mut self, app: &mut App, events: &mut EventLoop<'static, App>) -> Result<()> {
        for _ in self.asked.take() {
            self.open(app, events);
        }
        for _ in 0..1000 {
            app.flush();
            let mut heard = 0;
            for played in &mut self.apps {
                if played.hangs() {
                    continue;
                }
                let Some(little) = &mut played.app else {
                    continue;
                };
                // If that hangs it, what it was about to answer is never sent.
                heard += little.hear(Duration::ZERO);
                played.hangs = little.stuck().map(|how| match how {
                    Closing::Naps => Some(ticks::now() + NAP),
                    _ => None,
                });
                if little.done() {
                    played.app = None;
                }
            }
            events.dispatch(Duration::ZERO, app)?;
            if heard == 0 {
                return Ok(());
            }
        }
        ensure!(false, "an app and the world keep talking");
        Ok(())
    }

    /// Open one, as if the world had started it.
    pub fn open(&mut self, app: &mut App, events: &mut EventLoop<'static, App>) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let state = Arc::new(wayland::ClientState::new(&app.clipboard.gone));
        app.display.insert_client(ours, state).unwrap();
        let log = tempfile::tempfile().unwrap();
        let frames = self.manner.draws.then(|| tempfile::tempfile().unwrap());
        let orders = self.manner.noted.then(|| tempfile::tempfile().unwrap());
        let setup = Setup {
            closing: self.manner.closing,
            frames: frames.as_ref().map(|frames| frames.try_clone().unwrap()),
            orders: orders.as_ref().map(|orders| orders.try_clone().unwrap()),
            ..Setup::default()
        };
        let writes = log.try_clone().unwrap();
        // It waits for answers, and only we can give them.
        let opening = thread::spawn(move || {
            let connection = Connection::from_socket(theirs).unwrap();
            LittleApp::open(connection, writes, setup)
        });
        wait_for("an app to open", || {
            app.flush();
            events.dispatch(Duration::from_millis(1), app).unwrap();
            opening.is_finished()
        });
        self.apps.push(Played {
            app: Some(opening.join().unwrap()),
            log,
            frames,
            orders,
            hangs: None,
        });
    }
}
