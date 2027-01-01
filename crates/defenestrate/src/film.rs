//! What the camcorder records. A thread puts the pictures and the sounds on the
//! tape by a clock of its own, and `ffmpeg` makes a video of them.
//!
//! The world only hands over copies of what it draws anyway, and never waits.
//! Where nothing moved, or a picture came too late, the last one is shown for
//! longer. So the tape is as long as the time it ran, whatever happens.
//!
//! What is on it when is up to the `Reeler`. In a test there is no `ffmpeg`, and the world
//! itself asks that, by its own clock.

#![expect(
    clippy::disallowed_methods,
    reason = "ffmpeg gets a tape by real time, as its sound comes"
)]

use crate::{
    render::reel::Still,
    sound::{Recorded, Soundtrack},
    ticks,
};
use anyhow::{Context, Result};
use rustix::{
    fs::fstatvfs,
    io::{FdFlags, fcntl_setfd},
};
use std::{
    borrow::Cow,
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

/// What makes a tape of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Tapes {
    /// A video.
    #[default]
    Ffmpeg,
    /// The pictures and the sounds as they are, see `Raw`.
    Raw,
}

/// A tape that runs. It stops when this is dropped, too.
pub struct Film {
    pub began: Instant,
    way: Way,
}

enum Way {
    /// On a thread, by the computer's clock.
    Thread {
        stills: SyncSender<Still>,
        ended: Arc<OnceLock<Instant>>,
    },
    /// Right here, whenever there is a picture for it.
    Raw(Option<Box<Raw>>),
}

impl Film {
    /// Record pictures of this size in this file. `tell` gets it back, perhaps on
    /// another thread.
    pub fn start(
        tapes: Tapes,
        file: File,
        size: (i32, i32),
        sounds: Recorded,
        tell: impl FnOnce(Take) + Send + 'static,
    ) -> Result<Film> {
        match tapes {
            Tapes::Ffmpeg => Film::with("ffmpeg", file, size, sounds, ROOM, tell),
            Tapes::Raw => {
                let began = ticks::now();
                let raw = Raw::new(file, Reeler::new(began, size, sounds), Box::new(tell))?;
                let way = Way::Raw(Some(Box::new(raw)));
                Ok(Film { began, way })
            }
        }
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
        // All that it gets is stamped by the world's clock, which goes by itself by now. The
        // thread has none of its own, so it goes on from here.
        let (began, then) = (ticks::now(), Instant::now());
        let now = move || began + then.elapsed();
        let ended = Arc::new(OnceLock::new());
        let end = ended.clone();
        thread::Builder::new().name("film".into()).spawn(move || {
            let file = Arc::new(file);
            let reeler = Reeler::new(began, size, sounds);
            let (ticks, trouble) = match run(program, &file, reeler, (&now, &end), coming, room) {
                Ok(done) => done,
                Err(error) => {
                    tracing::warn!("the camcorder: {error:#}");
                    (0, Some(Trouble::Broken))
                }
            };
            tell(Take::new(file, ticks, trouble));
        })?;
        Ok(Film {
            began,
            way: Way::Thread { stills, ended },
        })
    }

    /// A picture for it. If it cannot keep up, it does without this one.
    pub fn show(&mut self, still: Still) {
        match &mut self.way {
            Way::Thread { stills, .. } => {
                let _ = stills.try_send(still);
            }
            Way::Raw(raw) => {
                if let Some(raw) = raw {
                    raw.reeler.waiting.push_back(still);
                    raw.wind(ticks::now().checked_sub(BEHIND));
                }
            }
        }
    }

    /// What comes later than now is not on the tape.
    pub fn stop(mut self) {
        match &mut self.way {
            Way::Thread { ended, .. } => {
                let _ = ended.set(ticks::now());
            }
            Way::Raw(raw) => {
                if let Some(raw) = raw.take() {
                    raw.finish(ticks::now());
                }
            }
        }
    }
}

impl Take {
    fn new(file: Arc<File>, ticks: u32, trouble: Option<Trouble>) -> Take {
        let empty = ticks == 0 || file.metadata().is_ok_and(|data| data.len() == 0);
        Take {
            file,
            length: (!empty).then_some(ticks as f32 / PACE as f32),
            trouble,
        }
    }
}

/// Knows what is on the tape when: which picture, and how it sounds. What time it is you
/// have to say.
struct Reeler {
    began: Instant,
    size: (i32, i32),
    sounds: Soundtrack,
    /// Pictures that are yet to come, the oldest first.
    waiting: VecDeque<Still>,
    shown: Option<Vec<u8>>,
    /// How many have been on the tape.
    count: u32,
}

impl Reeler {
    fn new(began: Instant, size: (i32, i32), sounds: Recorded) -> Reeler {
        Reeler {
            began,
            size,
            sounds: Soundtrack::new(sounds),
            waiting: VecDeque::new(),
            shown: None,
            count: 0,
        }
    }

    /// When the next picture is shown.
    fn due(&self) -> Instant {
        self.began + Duration::from_secs(1) * self.count / PACE
    }

    /// Move on by one picture. Returns that if it is another one than before, and what
    /// there is to hear meanwhile.
    fn next(&mut self) -> (bool, Vec<u8>) {
        let now = self.due();
        let mut new = false;
        // The first one that comes is there from the start.
        while self.waiting.front().is_some_and(|(at, _)| *at <= now) || self.shown.is_none() {
            new = true;
            match self.waiting.pop_front() {
                Some((_, still)) => self.shown = Some(still),
                None => break,
            }
        }
        self.count += 1;
        let samples = (Soundtrack::RATE / PACE) as usize;
        (new, self.sounds.play(now, samples))
    }

    /// The one that `next` moved on to, or black if none ever came.
    fn picture(&self) -> Cow<'_, [u8]> {
        match &self.shown {
            Some(still) => still.into(),
            None => [0, 0, 0, 255]
                .repeat((self.size.0 * self.size.1) as usize)
                .into(),
        }
    }
}

/// Stands in for `ffmpeg` in a test. The file begins with the width and the height, each in
/// four bytes, the least first. For every picture there is a 1 and its pixels, or a 0 if it is
/// the one before, and then the samples of a thirtieth of a second.
struct Raw {
    file: Arc<File>,
    reeler: Reeler,
    tell: Box<dyn FnOnce(Take)>,
    broken: bool,
}

impl Raw {
    fn new(mut file: File, reeler: Reeler, tell: Box<dyn FnOnce(Take)>) -> Result<Raw> {
        for side in [reeler.size.0, reeler.size.1] {
            file.write_all(&side.to_le_bytes())?;
        }
        Ok(Raw {
            file: Arc::new(file),
            reeler,
            tell,
            broken: false,
        })
    }

    /// Write down all that is shown before then.
    fn wind(&mut self, until: Option<Instant>) {
        while until.is_some_and(|until| self.reeler.due() < until) && !self.broken {
            let (new, sounds) = self.reeler.next();
            let picture = self.reeler.picture();
            let picture = if new { &picture[..] } else { &[] };
            let mut file = &*self.file;
            let parts = [&[u8::from(new)], picture, &sounds];
            self.broken = parts.iter().any(|part| file.write_all(part).is_err());
        }
    }

    fn finish(mut self, end: Instant) {
        self.wind(Some(end));
        let trouble = self.broken.then_some(Trouble::Broken);
        (self.tell)(Take::new(self.file, self.reeler.count, trouble));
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
    mut reeler: Reeler,
    (clock, end): (&dyn Fn() -> Instant, &OnceLock<Instant>),
    coming: Receiver<Still>,
    room: u64,
) -> Result<(u32, Option<Trouble>)> {
    let mut encoder = Encoder::start(program, file, reeler.size)?;
    let mut trouble = None;
    let mut open = true;
    // A busy machine can take a while. The tape catches up afterwards.
    match coming.recv_timeout(FIRST) {
        Ok(still) => reeler.waiting.push_back(still),
        Err(RecvTimeoutError::Timeout) => {}
        Err(RecvTimeoutError::Disconnected) => open = false,
    }
    loop {
        let now = reeler.due();
        while open && reeler.waiting.len() < WAITING {
            let left = (now + BEHIND).saturating_duration_since(clock());
            match coming.recv_timeout(left) {
                Ok(still) => reeler.waiting.push_back(still),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => open = false,
            }
        }
        // Those that wait may be enough for longer than that.
        let left = (now + BEHIND).saturating_duration_since(clock());
        if open {
            thread::sleep(left);
        }
        let over = end.get().is_some_and(|end| now >= *end);
        if over || (!open && end.get().is_none()) {
            break;
        }
        let second = reeler.count.is_multiple_of(PACE);
        if second && fstatvfs(file).is_ok_and(|disk| disk.f_bavail * disk.f_frsize < room) {
            trouble = Some(Trouble::Full);
            break;
        }
        let (_, sounds) = reeler.next();
        let _ = encoder.sounds.send(sounds);
        if encoder.pictures.write_all(&reeler.picture()).is_err() {
            reeler.count -= 1;
            trouble = Some(Trouble::Broken);
            break;
        }
    }
    if !encoder.finish() {
        trouble = trouble.or(Some(Trouble::Broken));
    }
    Ok((reeler.count, trouble))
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
            .args([
                "-show_entries",
                "stream=codec_name,width,height,r_frame_rate,nb_read_packets",
            ])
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
        let (mut film, done) = start("ffmpeg", 0);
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
        let frames = (length * PACE as f32).round();
        let frames = format!("h264,{},{},{PACE}/1,{frames}", SIZE.0, SIZE.1);
        assert_eq!(streams[0], frames);
        assert!(streams[1].starts_with("aac,"), "{streams:?}");
    }

    #[test]
    fn a_late_first_picture_is_there_from_the_start() {
        if no_ffmpeg() {
            return;
        }
        let (mut film, done) = start("ffmpeg", 0);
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
        let (mut film, done) = start("true", 0);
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
            .args(["-v", "error", "-i", &link, "-ac", "1", "-f", "s16le"])
            .args(["-ar", &Soundtrack::RATE.to_string(), "-"])
            .output()
            .unwrap();
        let samples = out.stdout.as_chunks::<2>().0.iter();
        let samples: Vec<i32> = samples.map(|b| i16::from_le_bytes(*b).into()).collect();
        let first = samples.iter().position(|s| s.abs() > 600).unwrap();
        let at = first as f32 / Soundtrack::RATE as f32;
        assert!((0.25..0.5).contains(&at), "heard at {at} s");
    }

    /// Above, one is red and below it is blue, on the left and the right alike.
    #[test]
    fn a_tape_has_the_colours_and_is_the_right_way_up() {
        if no_ffmpeg() {
            return;
        }
        let (mut film, done) = start("ffmpeg", 0);
        let half = (SIZE.0 * SIZE.1 / 2) as usize;
        let rows = [[255, 0, 0, 255].repeat(half), [0, 0, 255, 255].repeat(half)];
        film.show((Instant::now(), rows.concat()));
        thread::sleep(Duration::from_millis(300));
        film.stop();
        let take = finished(&done);
        let link = format!("/proc/{}/fd/{}", std::process::id(), take.file.as_raw_fd());
        let out = Command::new("ffmpeg")
            .args(["-v", "error", "-i", &link, "-frames:v", "1"])
            .args(["-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
            .output()
            .unwrap();
        let at = |x: i32, y: i32| {
            let pixel = ((y * SIZE.0 + x) * 3) as usize;
            [0, 1, 2].map(|part| out.stdout[pixel + part])
        };
        for x in [4, SIZE.0 - 5] {
            let ([r, _, b], [r2, _, b2]) = (at(x, 4), at(x, SIZE.1 - 5));
            assert!(r > 200 && b < 50, "{r} red and {b} blue above");
            assert!(b2 > 200 && r2 < 50, "{r2} red and {b2} blue below");
        }
    }

    /// The same rules as for `ffmpeg`, without waiting for anything.
    #[test]
    fn a_reeler_shows_each_picture_from_when_it_was_seen() {
        let began = Instant::now();
        let mut reeler = Reeler::new(began, SIZE, sounds().record());
        let at = |ms| began + Duration::from_millis(ms);
        // The first is there from the start, and two at once are one.
        for (ms, grey) in [(50, 1), (201, 2), (210, 3), (400, 4)] {
            reeler.waiting.push_back((at(ms), still(grey).1));
        }
        let mut seen = Vec::new();
        while reeler.due() < at(500) {
            let (_, heard) = reeler.next();
            assert_eq!(heard.len(), (Soundtrack::RATE / PACE) as usize * 2);
            seen.push(reeler.picture()[0]);
        }
        assert_eq!(seen, [[1; 7].as_slice(), &[3; 5], &[4; 3]].concat());
    }

    #[test]
    fn a_tape_without_pictures_is_black() {
        let mut reeler = Reeler::new(Instant::now(), SIZE, sounds().record());
        assert!(reeler.next().0);
        assert_eq!(reeler.picture()[..4], [0, 0, 0, 255]);
    }

    /// A program that does not wait has the world's clock go by itself again.
    #[test]
    fn a_raw_tape_goes_on_when_the_clock_does() {
        ticks::stop();
        ticks::pass(Duration::from_secs(60));
        let file = tempfile::tempfile().unwrap();
        let (tell, done) = mpsc::channel();
        let tell = move |take| tell.send(take).unwrap();
        let film = Film::start(Tapes::Raw, file, SIZE, sounds().record(), tell).unwrap();
        ticks::pass(Duration::from_secs(1));
        let events = smithay::reexports::calloop::EventLoop::try_new().unwrap();
        ticks::resume(&events.handle());
        film.stop();
        let length = done
            .try_recv()
            .unwrap()
            .length
            .expect("there is nothing on it");
        assert!((1.0..20.0).contains(&length), "{length} s");
    }
}
