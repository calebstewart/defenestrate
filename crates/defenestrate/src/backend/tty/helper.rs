//! A program that a session needs beside it, such as the portal. It runs for as long as we
//! do.

use anyhow::{Context, Result};
use rustix::{
    io::Errno,
    process::{Pid, WaitId, WaitIdOptions, waitid},
};
use std::{
    process::{Child, Command},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
};

/// How often it may end before we leave it at that.
const RETRIES: u32 = 4;

pub struct Helper {
    /// None once it should run no more.
    running: Arc<Mutex<Option<Child>>>,
}

impl Helper {
    /// It starts again if it crashes, as the bus could not do that.
    pub fn start(
        name: &'static str,
        command: impl Fn() -> Command + Send + 'static,
    ) -> Result<Helper> {
        let running = Arc::new(Mutex::new(None));
        let theirs = running.clone();
        let (tell, started) = mpsc::channel();
        // It ends with the thread that started it, so that one stays.
        thread::Builder::new()
            .name("helper".into())
            .spawn(move || {
                let first = command().spawn();
                let pid = first.as_ref().ok().map(|child| child.id());
                let began = first.map(|child| *lock(&theirs) = Some(child));
                // Nobody listens if we quit already.
                let _ = tell.send(began);
                if let Some(pid) = pid {
                    keep(name, &theirs, pid, command);
                }
            })?;
        started
            .recv()?
            .with_context(|| format!("starting {name}"))?;
        Ok(Helper { running })
    }
}

/// Start it again when it ends, but not for ever.
fn keep(name: &str, running: &Mutex<Option<Child>>, mut pid: u32, command: impl Fn() -> Command) {
    for left in (0..RETRIES).rev() {
        // Without the lock, as this lasts. It keeps its number until we take note below.
        let id = Pid::from_raw(pid as i32).map(WaitId::Pid);
        let over = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
        while let Some(Err(Errno::INTR)) = id.as_ref().map(|id| waitid(id.clone(), over)) {}
        let mut running = lock(running);
        let Some(child) = running.as_mut() else {
            // We did that.
            return;
        };
        let how = child.wait().map_or("unknown".into(), |how| how.to_string());
        if left == 0 {
            tracing::warn!("{name} ended again ({how}), so now we do without");
            return;
        }
        tracing::warn!("{name} ended ({how}), and starts again");
        match command().spawn() {
            Ok(child) => {
                pid = child.id();
                *running = Some(child);
            }
            Err(error) => return tracing::warn!("{name} does not start: {error}"),
        }
    }
}

fn lock(running: &Mutex<Option<Child>>) -> MutexGuard<'_, Option<Child>> {
    running.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Helper {
    fn drop(&mut self) {
        if let Some(mut child) = lock(&self.running).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        thread::sleep,
        time::{Duration, Instant},
    };

    const NAP: Duration = Duration::from_millis(20);

    #[test]
    fn it_starts_again_until_we_quit() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("log");
        let count = || fs::read_to_string(&log).map_or(0, |log| log.lines().count());
        let wait_for = |runs| {
            let end = Instant::now() + Duration::from_secs(20);
            while count() < runs && Instant::now() < end {
                sleep(NAP);
            }
            assert_eq!(count(), runs);
        };
        // The first one crashes, and the second stays.
        let script = format!(
            "echo >> '{0}'; [ $(wc -l < '{0}') = 1 ] || exec sleep 100",
            log.display()
        );
        let helper = Helper::start("a test", move || {
            let mut command = Command::new("sh");
            command.args(["-c", &script]);
            command
        });
        let helper = helper.unwrap();
        wait_for(2);
        drop(helper);
        sleep(NAP * 10);
        assert_eq!(count(), 2);
    }
}
