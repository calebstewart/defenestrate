//! The clock that the world goes by: how long ago something was, and what is to happen in
//! a moment. What time of the day it is belongs to `clock.rs`.
//!
//! Usually that is the computer's. A test can stop it, and then it only moves when told to.
//! So nobody has to wait for anything, and a busy computer changes nothing.
//!
//! Whoever deals with other programs or with threads goes by the computer's clock whatever
//! happens here: sound, films, the sound server, X11, D-Bus and the session.

use crate::app::App;
use anyhow::{Result, anyhow};
use smithay::reexports::calloop::{
    LoopHandle, RegistrationToken,
    timer::{TimeoutAction, Timer},
};
use std::{
    cell::RefCell,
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

thread_local! {
    /// Only for the thread that the world is on.
    static STOPPED: RefCell<Option<Stopped>> = const { RefCell::new(None) };
}

fn stopped<T>(with: impl FnOnce(&mut Stopped) -> T) -> Option<T> {
    STOPPED.with_borrow_mut(|stopped| stopped.as_mut().map(with))
}

#[expect(clippy::disallowed_methods, reason = "this is where it comes from")]
pub fn now() -> Instant {
    stopped(|clock| clock.now).unwrap_or_else(Instant::now)
}

/// How long ago that was.
pub fn since(then: Instant) -> Duration {
    now().saturating_duration_since(then)
}

/// From now on time only passes with `pass`. Before there is a world, as that remembers
/// when it began.
pub fn stop() {
    let now = now();
    STOPPED.set(Some(Stopped {
        now,
        next: 0,
        tasks: Vec::new(),
    }));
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
            let due = tasks.filter(|(_, (id, at, _))| *id < until && *at <= clock.now);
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
#[expect(clippy::disallowed_methods, reason = "this is where it comes from")]
pub fn after(
    events: &LoopHandle<'static, App>,
    time: Duration,
    mut task: impl FnMut(&mut App) -> Option<Duration> + 'static,
) -> Result<Alarm> {
    if is_stopped() {
        let id = stopped(|clock| {
            let id = clock.next;
            clock.next += 1;
            clock.tasks.push((id, clock.now + time, Box::new(task)));
            id
        });
        return Ok(Alarm::Stopped(id.expect("it is stopped")));
    }
    events
        .insert_source(Timer::from_duration(time), move |_, _, app| {
            task(app).map_or(TimeoutAction::Drop, TimeoutAction::ToDuration)
        })
        .map(Alarm::Real)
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
    stopped(|clock| {
        let done = Box::new(move |_: &mut App| {
            if let Some(task) = task.take() {
                task();
            }
            None
        });
        clock.tasks.push((clock.next, clock.now + time, done));
        clock.next += 1;
    });
}

/// It is not to happen after all. Not for one that is happening right now.
pub fn cancel(events: &LoopHandle<'static, App>, alarm: Alarm) {
    match alarm {
        Alarm::Real(token) => events.remove(token),
        Alarm::Stopped(id) => {
            stopped(|clock| clock.tasks.retain(|(other, ..)| *other != id));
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
        pass(Duration::from_secs(3600));
        assert_eq!(since(then), Duration::from_secs(3600));
        // What is yet to come was no time ago.
        assert_eq!(since(now() + Duration::from_secs(1)), Duration::ZERO);
        // Nobody else's has stopped.
        assert!(!std::thread::spawn(is_stopped).join().unwrap());
    }
}
