//! What the camcorder records. A thread puts the pictures and the sounds on the
//! tape by a clock of its own, and `ffmpeg` makes a video of them.
//!
//! The world only hands over copies of what it draws anyway, and never waits.
//! Where nothing moved, or a picture came too late, the last one is shown for
//! longer. So the tape is as long as the time it ran, whatever happens.

#![expect(
    clippy::disallowed_methods,
    reason = "a tape runs by real time, as its sound does"
)]

use crate::{
    render::reel::Still,
    sound::{Recorded, Soundtrack},
};
use anyhow::{Context, Result};
use rustix::{
    fs::fstatvfs,
    io::{FdFlags, fcntl_setfd},
};
use std::{
    collections::VecDeque,
    fs::File,
    io::{PipeReader, PipeWriter, Write},
    os::{
        fd::{AsRawFd, BorrowedFd},
        unix::process::CommandExt,
    },
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, OnceLock,
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

/// Pictures a second.
const PACE: u32 = 30;
/// How far behind the world it films, so that pictures have time to arrive.
const BEHIND: Duration = Duration::from_millis(150);
/// How long it waits for the first picture, before it makes do with black.
const FIRST: Duration = Duration::from_secs(2);
/// How many pictures can wait to be fetched, and to be shown.
const QUEUE: usize = 3;
const WAITING: usize = 6;
/// It stops when the disk has less room left than this.
const ROOM: u64 = 500 << 20;

/// Why it stopped by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// There is little room left on the disk.
    Full,
    /// Something is wrong with ffmpeg.
    Broken,
}

/// A tape that is done.
#[derive(Debug)]
pub struct Take {
    pub file: Arc<File>,
    /// How long it is, in seconds. None if there is nothing on it.
    pub length: Option<f32>,
    pub trouble: Option<Trouble>,
}

/// A tape that runs. It stops when this is dropped, too.
pub struct Film {
    stills: SyncSender<Still>,
    pub began: Instant,
    ended: Arc<OnceLock<Instant>>,
}

impl Film {
    /// Record pictures of this size in this file. `tell` gets it back, on
    /// another thread.
    pub fn start(
        file: File,
        size: (i32, i32),
        sounds: Recorded,
        tell: impl FnOnce(Take) + Send + 'static,
    ) -> Result<Film> {
        Film::with("ffmpeg", file, size, sounds, ROOM, tell)
    }

    fn with(
        program: &'static str,
        file: File,
        size: (i32, i32),
        sounds: Recorded,
        room: u64,
        tell: impl FnOnce(Take) + Send + 'static,
    ) -> Result<Film> {
        let (stills, coming) = mpsc::sync_channel(QUEUE);
        let (began, ended) = (Instant::now(), Arc::new(OnceLock::new()));
        let end = ended.clone();
        thread::Builder::new().name("film".into()).spawn(move || {
            let file = Arc::new(file);
            let clock = Clock { began, end };
            let (ticks, trouble) = match run(program, &file, size, clock, coming, sounds, room) {
                Ok(done) => done,
                Err(error) => {
                    tracing::warn!("the camcorder: {error:#}");
                    (0, Some(Trouble::Broken))
                }
            };
            let empty = ticks == 0 || file.metadata().is_ok_and(|data| data.len() == 0);
            tell(Take {
                file,
                length: (!empty).then_some(ticks as f32 / PACE as f32),
                trouble,
            });
        })?;
        Ok(Film {
            stills,
            began,
            ended,
        })
    }

    /// A picture for it. If it cannot keep up, it does without this one.
    pub fn show(&self, still: Still) {
        let _ = self.stills.try_send(still);
    }

    /// What comes later than now is not on the tape.
    pub fn stop(self) {
        let _ = self.ended.set(Instant::now());
    }
}

struct Clock {
    began: Instant,
    end: Arc<OnceLock<Instant>>,
}

impl Clock {
    /// When a picture is shown.
    fn tick(&self, n: u32) -> Instant {
        self.began + Duration::from_secs(1) * n / PACE
    }

    fn over(&self, at: Instant) -> bool {
        self.end.get().is_some_and(|end| at >= *end)
    }
}

/// The program that makes a video of it.
struct Encoder {
    child: Child,
    pictures: ChildStdin,
    sounds: mpsc::Sender<Vec<u8>>,
}

impl Encoder {
    fn start(program: &str, file: &File, (w, h): (i32, i32)) -> Result<Encoder> {
        let (heard, sounds) = std::io::pipe()?;
        let number = heard.as_raw_fd();
        let mut command = Command::new(program);
        command
            .args(["-v", "error", "-nostdin", "-f", "rawvideo"])
            .args(["-pix_fmt", "rgba", "-s", &format!("{w}x{h}")])
            .args(["-r", &PACE.to_string(), "-i", "pipe:0"])
            .args(["-f", "s16le", "-ac", "1"])
            .args(["-ar", &Soundtrack::RATE.to_string()])
            .args(["-i", &format!("pipe:{number}")])
            .args(["-map", "0:v", "-map", "1:a"])
            .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "20"])
            .args(["-pix_fmt", "yuv420p", "-g", "60"])
            .args(["-c:a", "aac", "-b:a", "128k"])
            // Readable up to wherever it ends.
            .args(["-movflags", "frag_keyframe+empty_moov"])
            .args(["-f", "mp4", "pipe:1"])
            .stdin(Stdio::piped())
            .stdout(file.try_clone()?);
        // SAFETY: only two system calls, on a pipe that is open until after this.
        unsafe {
            command.pre_exec(move || {
                let heard = BorrowedFd::borrow_raw(number);
                fcntl_setfd(heard, FdFlags::empty())?;
                // The world goes first.
                let _ = rustix::process::nice(5);
                Ok(())
            });
        }
        let mut child = command.spawn().context("starting ffmpeg")?;
        let pictures = child.stdin.take().context("no way to reach ffmpeg")?;
        Ok(Encoder {
            child,
            pictures,
            sounds: feed(heard, sounds)?,
        })
    }

    /// Wait until all of it is in the file. False if something went wrong.
    fn finish(mut self) -> bool {
        drop(self.pictures);
        drop(self.sounds);
        self.child.wait().is_ok_and(|status| status.success())
    }
}

/// The sounds have a thread of their own: ffmpeg reads whichever it likes first,
/// and nobody may wait for the other. Ours of the two ends that `_heard` is can
/// go once ffmpeg has its own.
fn feed(_heard: PipeReader, mut to: PipeWriter) -> Result<mpsc::Sender<Vec<u8>>> {
    let (sounds, coming) = mpsc::channel::<Vec<u8>>();
    thread::Builder::new()
        .name("film sound".into())
        .spawn(move || {
            for piece in coming {
                if to.write_all(&piece).is_err() {
                    return;
                }
            }
        })?;
    Ok(sounds)
}

/// Fill the tape. Says how many pictures are on it, and what stopped it if that
/// was not you.
fn run(
    program: &str,
    file: &File,
    size: (i32, i32),
    clock: Clock,
    coming: Receiver<Still>,
    sounds: Recorded,
    room: u64,
) -> Result<(u32, Option<Trouble>)> {
    let mut encoder = Encoder::start(program, file, size)?;
    let mut sounds = Soundtrack::new(sounds);
    let mut waiting: VecDeque<Still> = VecDeque::new();
    let mut shown: Option<Vec<u8>> = None;
    let samples = (Soundtrack::RATE / PACE) as usize;
    let mut trouble = None;
    let mut open = true;
    let mut n = 0;
    // A busy machine can take a while. The tape catches up afterwards.
    match coming.recv_timeout(FIRST) {
        Ok(still) => waiting.push_back(still),
        Err(RecvTimeoutError::Timeout) => {}
        Err(RecvTimeoutError::Disconnected) => open = false,
    }
    loop {
        let now = clock.tick(n);
        while open && waiting.len() < WAITING {
            let left = (now + BEHIND).saturating_duration_since(Instant::now());
            match coming.recv_timeout(left) {
                Ok(still) => waiting.push_back(still),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => open = false,
            }
        }
        // Those that wait may be enough for longer than that.
        let left = (now + BEHIND).saturating_duration_since(Instant::now());
        if open {
            thread::sleep(left);
        }
        if clock.over(now) || (!open && clock.end.get().is_none()) {
            break;
        }
        if n % PACE == 0 && fstatvfs(file).is_ok_and(|disk| disk.f_bavail * disk.f_frsize < room) {
            trouble = Some(Trouble::Full);
            break;
        }
        // The first one that comes is there from the start.
        while waiting.front().is_some_and(|(at, _)| *at <= now) || shown.is_none() {
            match waiting.pop_front() {
                Some((_, still)) => shown = Some(still),
                None => break,
            }
        }
        let _ = encoder.sounds.send(sounds.play(now, samples));
        let blank;
        let picture = match &shown {
            Some(still) => still,
            None => {
                blank = [0, 0, 0, 255].repeat((size.0 * size.1) as usize);
                &blank
            }
        };
        if encoder.pictures.write_all(picture).is_err() {
            trouble = Some(Trouble::Broken);
            break;
        }
        n += 1;
    }
    if !encoder.finish() {
        trouble = trouble.or(Some(Trouble::Broken));
    }
    Ok((n, trouble))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::{Noise, Sounds};
    use std::io::Read;

    const SIZE: (i32, i32) = (64, 48);

    /// Whether there is an ffmpeg to try it with. The sandbox must have one.
    fn no_ffmpeg() -> bool {
        let there = |name| Command::new(name).arg("-version").output().is_ok();
        let there = there("ffmpeg") && there("ffprobe");
        let must = std::env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_some();
        assert!(there || !must, "no ffmpeg");
        !there
    }

    fn sounds() -> Sounds {
        Sounds::new(false, true, None).unwrap()
    }

    fn start(program: &'static str, room: u64) -> (Film, Receiver<Take>) {
        let (tell, done) = mpsc::channel();
        let file = tempfile::tempfile().unwrap();
        let recorded = sounds().record();
        let film = Film::with(program, file, SIZE, recorded, room, move |take| {
            let _ = tell.send(take);
        });
        (film.unwrap(), done)
    }

    fn still(grey: u8) -> Still {
        let count = (SIZE.0 * SIZE.1) as usize;
        (Instant::now(), [grey, grey, grey, 255].repeat(count))
    }

    fn finished(done: &Receiver<Take>) -> Take {
        done.recv_timeout(Duration::from_secs(20)).unwrap()
    }

    /// What ffprobe says of the streams: kind, and seconds.
    fn probe(take: &Take) -> Vec<String> {
        let mut bytes = Vec::new();
        let mut again = File::open(format!("/proc/self/fd/{}", take.file.as_raw_fd())).unwrap();
        again.read_to_end(&mut bytes).unwrap();
        let file = tempfile::NamedTempFile::with_suffix(".mp4").unwrap();
        std::fs::write(file.path(), bytes).unwrap();
        let out = Command::new("ffprobe")
            .args(["-v", "error", "-count_packets", "-of", "csv=p=0"])
            .args(["-show_entries", "stream=codec_name,nb_read_packets"])
            .arg(file.path())
            .output()
            .unwrap();
        let out = String::from_utf8(out.stdout).unwrap();
        out.lines().map(str::to_owned).collect()
    }

    #[test]
    fn a_tape_is_as_long_as_it_ran() {
        if no_ffmpeg() {
            return;
        }
        let (film, done) = start("ffmpeg", 0);
        let began = film.began;
        // Only two pictures: the world stood still.
        film.show(still(200));
        thread::sleep(Duration::from_millis(700));
        film.show(still(20));
        thread::sleep(Duration::from_millis(500));
        let ran = began.elapsed().as_secs_f32();
        film.stop();
        let take = finished(&done);
        assert_eq!(take.trouble, None);
        let length = take.length.unwrap();
        assert!((length - ran).abs() < 0.1, "{length} of {ran} s");
        let streams = probe(&take);
        let frames = format!("h264,{}", (length * PACE as f32).round());
        assert_eq!(streams[0], frames);
        assert!(streams[1].starts_with("aac,"), "{streams:?}");
    }

    #[test]
    fn a_late_first_picture_is_there_from_the_start() {
        if no_ffmpeg() {
            return;
        }
        let (film, done) = start("ffmpeg", 0);
        let began = film.began;
        thread::sleep(Duration::from_millis(500));
        film.show(still(200));
        thread::sleep(Duration::from_millis(300));
        let ran = began.elapsed().as_secs_f32();
        film.stop();
        let take = finished(&done);
        let link = format!("/proc/{}/fd/{}", std::process::id(), take.file.as_raw_fd());
        let out = Command::new("ffmpeg")
            .args(["-v", "error", "-i", &link, "-pix_fmt", "gray"])
            .args(["-f", "rawvideo", "-"])
            .output()
            .unwrap();
        let frames: Vec<_> = out.stdout.chunks((SIZE.0 * SIZE.1) as usize).collect();
        let length = frames.len() as f32 / PACE as f32;
        assert!((length - ran).abs() < 0.1, "{length} of {ran} s");
        let dark = frames.iter().position(|frame| frame[0] < 150);
        assert_eq!(dark, None, "of {}", frames.len());
    }

    #[test]
    fn nobody_waits_for_a_slow_tape() {
        // It reads nothing at all.
        let (film, done) = start("true", 0);
        let start = Instant::now();
        for _ in 0..500 {
            film.show(still(0));
        }
        assert!(start.elapsed() < Duration::from_secs(1));
        drop(film);
        assert_eq!(finished(&done).length, None);
    }

    #[test]
    fn a_full_disk_stops_it() {
        let (_film, done) = start("cat", u64::MAX);
        let take = finished(&done);
        assert_eq!(take.length, None);
        assert_eq!(take.trouble, Some(Trouble::Full));
    }

    #[test]
    fn no_ffmpeg_is_no_tape() {
        let (_film, done) = start("no-such-program", 0);
        let take = finished(&done);
        assert_eq!((take.length, take.trouble), (None, Some(Trouble::Broken)));
    }

    #[test]
    fn it_has_the_sounds_of_the_world() {
        if no_ffmpeg() {
            return;
        }
        let (tell, done) = mpsc::channel();
        let sounds = sounds();
        let file = tempfile::tempfile().unwrap();
        let film = Film::with("ffmpeg", file, SIZE, sounds.record(), 0, move |take| {
            let _ = tell.send(take);
        });
        let film = film.unwrap();
        thread::sleep(Duration::from_millis(300));
        sounds.play(Noise::Hop);
        thread::sleep(Duration::from_millis(500));
        film.stop();
        let take = finished(&done);
        let link = format!("/proc/{}/fd/{}", std::process::id(), take.file.as_raw_fd());
        let out = Command::new("ffmpeg")
            .args(["-v", "error", "-i", &link, "-ac", "1", "-f", "s16le", "-"])
            .output()
            .unwrap();
        let samples = out.stdout.as_chunks::<2>().0.iter();
        let samples: Vec<i32> = samples.map(|b| i16::from_le_bytes(*b).into()).collect();
        let first = samples.iter().position(|s| s.abs() > 600).unwrap();
        let at = first as f32 / Soundtrack::RATE as f32;
        assert!((0.25..0.5).contains(&at), "heard at {at} s");
    }
}
