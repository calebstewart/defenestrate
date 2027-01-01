//! The clock that the world goes by: how long ago something was, and what is to happen in
//! a moment. What time of the day it is belongs to `clock.rs`.
//!
//! Usually that is the computer's. A test can stop it, and then it only moves when told to.
//! So nobody has to wait for anything, and a busy computer changes nothing. A program that
//! is started has to be waited for, so that sets it going again.
//!
//! Whoever deals with other programs or with threads goes by the computer's clock whatever
//! happens here: sound, films, the sound server, X11, D-Bus and the devices of a session.

use crate::app::App;
use anyhow::{Result, anyhow};
use rustix::time::{ClockId, clock_gettime};
use smithay::reexports::calloop::{
    LoopHandle, RegistrationToken,
    timer::{TimeoutAction, Timer},
};
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

/// Something to do later. It says how long until it is to be done again, if at all.
type Task = Box<dyn FnMut(&mut App) -> Option<Duration>>;

/// A clock that was stopped.
struct Stopped {
    now: Instant,
    next: u64,
    tasks: Vec<(u64, Instant, Task)>,
}

impl Stopped {
    fn add(&mut self, time: Duration, task: Task) -> u64 {
        self.next += 1;
        self.tasks.push((self.next, self.now + time, task));
        self.next
    }
}

/// One that goes again.
#[derive(Default)]
struct Resumed {
    /// What it showed when, by the computer's.
    from: Option<(Instant, Instant)>,
    /// What became of the tasks it had.
    tasks: Vec<(u64, RegistrationToken)>,
}

thread_local! {
    /// Only for the thread that the world is on.
    static STOPPED: RefCell<Option<Stopped>> = const { RefCell::new(None) };
    static RESUMED: RefCell<Resumed> = RefCell::default();
    /// What `now` and `since_boot` were when it was stopped.
    static BOOT: Cell<Option<(Instant, Duration)>> = const { Cell::new(None) };
}

fn stopped<T>(with: impl FnOnce(&mut Stopped) -> T) -> Option<T> {
    STOPPED.with_borrow_mut(|stopped| stopped.as_mut().map(with))
}

#[expect(clippy::disallowed_methods, reason = "this is where it comes from")]
pub fn now() -> Instant {
    if let Some(now) = stopped(|clock| clock.now) {
        return now;
    }
    let real = Instant::now();
    let from = RESUMED.with_borrow(|resumed| resumed.from);
    from.map_or(real, |(shown, then)| shown + (real - then))
}

/// What time it is for what goes to threads of ours, such as the sounds and pictures for a
/// tape. That is the computer's, as they go by that, unless the world's stands still.
#[expect(clippy::disallowed_methods, reason = "this is where it comes from")]
pub fn stamp() -> Instant {
    stopped(|clock| clock.now).unwrap_or_else(Instant::now)
}

/// How long ago that was.
pub fn since(then: Instant) -> Duration {
    now().saturating_duration_since(then)
}

/// How long ago the computer started, suspended or not. An `Instant` stands still while it
/// sleeps, and nested in another desktop nobody tells us that it did.
pub fn since_boot() -> Duration {
    match BOOT.get() {
        // That of a stopped clock moves along with it, also once it goes again.
        Some((then, was)) => was + since(then),
        None => Duration::try_from(clock_gettime(ClockId::Boottime)).unwrap_or_default(),
    }
}

/// From now on time only passes with `pass`. Before there is a world, as that remembers
/// when it began.
pub fn stop() {
    let (now, boot) = (now(), since_boot());
    BOOT.set(Some((now, boot)));
    STOPPED.set(Some(Stopped {
        now,
        next: 0,
        tasks: Vec::new(),
    }));
}

/// Have a stopped clock go by itself again, from what it shows.
#[expect(clippy::disallowed_methods, reason = "this is where it comes from")]
pub fn resume(events: &LoopHandle<'static, App>) {
    let Some(clock) = STOPPED.take() else {
        return;
    };
    RESUMED.with_borrow_mut(|resumed| resumed.from = Some((clock.now, Instant::now())));
    for (id, at, task) in clock.tasks {
        match ring_after(events, at.saturating_duration_since(clock.now), task) {
            Ok(token) => RESUMED.with_borrow_mut(|resumed| resumed.tasks.push((id, token))),
            Err(error) => tracing::warn!("something will not happen: {error}"),
        }
    }
}

pub fn is_stopped() -> bool {
    stopped(|_| ()).is_some()
}

/// Let this much time pass on a stopped clock.
pub fn pass(time: Duration) {
    stopped(|clock| clock.now += time);
}

/// Do what has come due on a stopped clock, in order.
pub fn ring(app: &mut App) {
    // What one of them sets does not ring before the next time.
    let until = stopped(|clock| clock.next).unwrap_or(0);
    loop {
        let due = stopped(|clock| {
            let tasks = clock.tasks.iter().enumerate();
            let due = tasks.filter(|(_, (id, at, _))| *id <= until && *at <= clock.now);
            let first = due.min_by_key(|(_, (id, at, _))| (*at, *id))?.0;
            Some(clock.tasks.remove(first))
        });
        let Some((id, at, mut task)) = due.flatten() else {
            return;
        };
        if let Some(time) = task(app) {
            stopped(|clock| clock.tasks.push((id, at + time, task)));
        }
    }
}

/// Something that is to happen later.
#[derive(Debug)]
pub enum Alarm {
    Real(RegistrationToken),
    Stopped(u64),
}

/// Do this after so much time.
pub fn after(
    events: &LoopHandle<'static, App>,
    time: Duration,
    task: impl FnMut(&mut App) -> Option<Duration> + 'static,
) -> Result<Alarm> {
    let mut task = Some(Box::new(task) as Task);
    let id = stopped(|clock| clock.add(time, task.take().expect("not yet given away")));
    match task {
        None => Ok(Alarm::Stopped(id.expect("it is stopped"))),
        Some(task) => ring_after(events, time, task).map(Alarm::Real),
    }
}

#[expect(clippy::disallowed_methods, reason = "this is where it comes from")]
fn ring_after(
    events: &LoopHandle<'static, App>,
    time: Duration,
    mut task: Task,
) -> Result<RegistrationToken> {
    events
        .insert_source(Timer::from_duration(time), move |_, _, app| {
            task(app).map_or(TimeoutAction::Drop, TimeoutAction::ToDuration)
        })
        .map_err(|e| anyhow!("event loop: {}", e.error))
}

/// For what only stands in for something slow: do this after so much time, on whatever
/// thread.
pub fn pretend_to_take(time: Duration, task: impl FnOnce() + Send + 'static) {
    if !is_stopped() {
        std::thread::spawn(move || {
            std::thread::sleep(time);
            task();
        });
        return;
    }
    let mut task = Some(task);
    let done = move |_: &mut App| {
        if let Some(task) = task.take() {
            task();
        }
        None
    };
    stopped(|clock| clock.add(time, Box::new(done)));
}

/// It is not to happen after all. Not for one that is happening right now.
pub fn cancel(events: &LoopHandle<'static, App>, alarm: Alarm) {
    match alarm {
        Alarm::Real(token) => events.remove(token),
        Alarm::Stopped(id) => {
            stopped(|clock| clock.tasks.retain(|(other, ..)| *other != id));
            let token = RESUMED.with_borrow_mut(|resumed| {
                let at = resumed.tasks.iter().position(|(other, _)| *other == id)?;
                Some(resumed.tasks.swap_remove(at).1)
            });
            if let Some(token) = token {
                events.remove(token);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_moves_when_told_to() {
        let start = now();
        stop();
        let then = now();
        assert!(then >= start);
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(now(), then);
        let boot = since_boot();
        pass(Duration::from_secs(3600));
        assert_eq!(since_boot() - boot, Duration::from_secs(3600));
        assert_eq!(since(then), Duration::from_secs(3600));
        // What is yet to come was no time ago.
        assert_eq!(since(now() + Duration::from_secs(1)), Duration::ZERO);
        // Nobody else's has stopped.
        assert!(!std::thread::spawn(is_stopped).join().unwrap());
    }
}
