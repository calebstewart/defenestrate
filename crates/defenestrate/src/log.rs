//! What a session of its own leaves behind to read, as nobody sees a terminal
//! meanwhile: a log file for every run, with panics in it. And a watchdog, since a
//! session that hangs takes the keyboard with it.

use anyhow::{Context, Result};
use std::{
    backtrace::Backtrace,
    env,
    fs::{self, File, TryLockError},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

/// How many logs of earlier runs to keep.
const KEPT: usize = 9;
/// How many seconds nothing may move before we give up. Not too few, as a slow
/// network disk holds us up as well.
const PATIENCE: u32 = 20;
const SECOND: Duration = Duration::from_secs(1);

/// What everything written to standard output and error goes to by now, also by
/// apps and by the libraries that draw.
pub struct Log {
    path: PathBuf,
    /// Where it went before.
    terminal: File,
    /// Locked for as long as we run. Apps do not inherit this one.
    _claim: File,
}

fn name(run: usize) -> String {
    match run {
        0 => "session.log".into(),
        run => format!("session.{run}.log"),
    }
}

/// Begin a log in this directory, and move those of earlier runs along.
fn begin(dir: &Path) -> Result<(PathBuf, File)> {
    fs::create_dir_all(dir).with_context(|| format!("making {}", dir.display()))?;
    for run in (0..KEPT).rev() {
        // Most of the time there are not that many.
        let _ = fs::rename(dir.join(name(run)), dir.join(name(run + 1)));
    }
    let path = dir.join(name(0));
    let file = File::create(&path).with_context(|| format!("making {}", path.display()))?;
    Ok((path, file))
}

/// Where we keep what is not worth a setting.
pub fn state() -> Result<PathBuf> {
    let state = env::var_os("XDG_STATE_HOME").map(PathBuf::from);
    let state = state.filter(|state| state.is_absolute());
    let state = state.or_else(|| Some(env::home_dir()?.join(".local/state")));
    Ok(state.context("no home directory")?.join("defenestrate"))
}

/// Whether a session is running that still writes one of the logs.
pub fn live() -> bool {
    let Ok(dir) = state() else { return false };
    (0..=KEPT).any(|run| {
        let file = File::open(dir.join(name(run)));
        file.is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)))
    })
}

impl Log {
    pub fn keep() -> Result<Log> {
        let (path, file) = begin(&state()?)?;
        let claim = File::open(&path)?;
        if let Err(error) = claim.try_lock() {
            // It only serves to leave the log alone.
            eprintln!("locking the log: {error}");
        }
        let terminal = File::from(rustix::io::dup(rustix::stdio::stderr())?);
        rustix::stdio::dup2_stdout(&file)?;
        rustix::stdio::dup2_stderr(&file)?;
        let log = Log {
            path,
            terminal,
            _claim: claim,
        };
        let terminal = log.terminal.try_clone()?;
        std::panic::set_hook(Box::new(move |panic| {
            // In one piece, as other threads write too.
            eprint!("{panic}\n{}\n", Backtrace::force_capture());
            let _ = writeln!(&terminal, "{panic}");
        }));
        Ok(log)
    }

    /// Give up if [`Watchdog::fed`] is not called for too long. When we go, the
    /// system gives the keyboard and the screen back.
    pub fn watchdog(&self) -> Result<Watchdog> {
        self.watch_by(SECOND)
    }

    /// The same with seconds that are this long.
    pub(crate) fn watch_by(&self, second: Duration) -> Result<Watchdog> {
        let fed = Arc::new(AtomicU64::new(0));
        let dog = Watchdog(fed.clone());
        let mut terminal = self.terminal.try_clone()?;
        let watch = move || {
            let (mut last, mut hungry) = (0, 0);
            // Counted in naps, so that a suspended computer is no reason.
            while hungry < PATIENCE {
                thread::sleep(second);
                let now = fed.load(Ordering::Relaxed);
                hungry = if now == last { hungry + 1 } else { 0 };
                last = now;
            }
            let _ = writeln!(terminal, "Defenestrate hung, and was stopped");
            tracing::error!("nothing moved for {PATIENCE} seconds, giving up");
            // Not `exit`, which may wait for whatever hangs. This also leaves a
            // core dump that says where that was.
            std::process::abort()
        };
        thread::Builder::new()
            .name("watchdog".into())
            .spawn(watch)?;
        Ok(dog)
    }

    /// Say on the terminal how it went.
    pub fn close(mut self, result: &Result<()>) {
        if let Err(error) = result {
            tracing::error!("{error:?}");
            let _ = writeln!(self.terminal, "Error: {error:?}");
        } else {
            tracing::info!("the end");
        }
        let _ = writeln!(self.terminal, "The log is in {}", self.path.display());
    }
}

/// Bites if it is not fed.
pub struct Watchdog(Arc<AtomicU64>);

impl Watchdog {
    pub fn fed(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_state() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state/defenestrate");
        for run in 0..KEPT + 5 {
            let (path, mut file) = begin(&dir).unwrap();
            assert_eq!(path, dir.join("session.log"));
            write!(file, "{run}").unwrap();
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), KEPT + 1);
        let read = |run| fs::read_to_string(dir.join(name(run))).unwrap();
        assert_eq!(read(0), format!("{}", KEPT + 4));
        assert_eq!(read(KEPT), "4");
    }
}
