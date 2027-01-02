//! What the world sounds like, played on the desktop outside.
//!
//! The world only drops a note in a queue. A thread of our own mixes, and
//! another talks to the sound server, which may be slow or not there at all.

#![expect(clippy::disallowed_methods, reason = "the sound server has real time")]

use crate::{pulse::cookie, ticks};
use anyhow::{Context as _, Result};
use defenestrate_world::matches;
use lewton::inside_ogg::OggStreamReader;
use pulseaudio::{AsPlaybackSource, Client, PlaybackStream, protocol};
use std::{
    cell::{Cell, RefCell},
    fs::File,
    io::{Cursor, Write},
    os::unix::net::UnixStream,
    path::Path,
    pin::pin,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, mpsc},
    task::{Context, Waker},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const RATE: u32 = 48_000;
/// Any number but 0.
const SEED: u32 = 0x2545_f491;

/// Halfway between the notes such beepers had.
const PITCH: u32 = 2700;
/// Three of them, this long and this far apart, in milliseconds.
const BEEPS: u32 = 3;
const BEEP: u32 = 80;
const APART: u32 = 160;
/// Quiet enough to miss if you like.
const LOUD: f32 = 0.06;

/// The smoke alarm chirps higher than that, and is as quiet. Nobody has to sit up: you
/// did it yourself.
const SHRILL: u32 = 3100;

/// How many of a hundred things that fly out of a window hit somebody, and how long
/// everybody keeps clear after that, unless you choose how many.
const HITS: u8 = 20;
const CLEAR: Duration = Duration::from_secs(20);
/// Nobody is hit while the last one may still be yelling.
const YELLING: Duration = Duration::from_secs(6);

/// How many sounds there can be at once.
const VOICES: usize = 24;
/// The same sound twice within this many seconds is one.
const ECHO: f32 = 0.03;
/// Nothing gets louder than this, however much there is at once.
const CEILING: f32 = 0.7;
/// Seconds until it is as loud again after that.
const RECOVERY: f32 = 0.15;
/// Seconds for a loop to come up, for a sound to go when it is told to, and
/// for all of them to go when you lock.
const RISE: f32 = 0.12;
const FADE: f32 = 0.2;
const HUSH: f32 = 0.05;
/// How much of its hiss a radio loses as it comes in clearly.
const CLEARS: f32 = 0.85;

/// Up to here you hear all of it, half at the next, and a quarter at twice that.
const NEAR: f32 = 1.5;
const HALF: f32 = 4.0;

/// How many notes can wait.
const QUEUE: usize = 256;
/// A sound that is later than this is left out.
const LATE: Duration = Duration::from_millis(300);
/// How much of it the server has in advance, in milliseconds.
const AHEAD: u32 = 40;
/// How long it is quiet before the stream is paused.
const REST: Duration = Duration::from_secs(2);
/// The sound server may never answer, or stop asking for more.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long to leave it alone after that.
const RETRY: Duration = Duration::from_secs(10);

/// All sounds: what they are called in a log, and their recordings, which take
/// turns if there are several.
macro_rules! noises {
    ($($noise:ident $name:literal [$($file:literal),*],)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Noise {
            $($noise,)*
        }

        impl Noise {
            #[cfg(test)]
            const ALL: &[Noise] = &[$(Noise::$noise,)*];

            fn name(self) -> &'static str {
                match self {
                    $(Noise::$noise => $name,)*
                }
            }
        }

        /// In the order of `Noise`.
        const RECORDINGS: &[&[(&str, &[u8])]] = &[$(&[$((
            $file,
            include_bytes!(concat!("../assets/sounds/", $file, ".ogg")),
        ),)*],)*];
    };
}

noises! {
    // These are made below.
    Beep "beep" [],
    SmokeAlarm "smoke-alarm" [],
    Chirp "chirp" [],
    Step "step" ["step-1", "step-2", "step-3", "step-4", "step-5"],
    Hop "hop" ["hop-1", "hop-2", "hop-3"],
    Land "land" ["land"],
    Jump "jump" ["jump"],
    Bed "bed" ["bed"],
    IntoBed "into-bed" ["into-bed"],
    Pour "pour" ["pour"],
    Snore "snore" ["snore-1", "snore-2"],
    Alarm "alarm" ["alarm"],
    Clunk "clunk" ["clunk"],
    Waking "waking" ["waking"],
    DoorOpen "door-open" ["door-open"],
    DoorShut "door-shut" ["door-shut"],
    Refused "refused" ["refused"],
    Portal "portal" ["portal"],
    LiftMotor "lift-motor" ["lift-motor"],
    LiftOpen "lift-open" ["lift-open"],
    DrawerOpen "drawer-open" ["drawer-open"],
    DrawerShut "drawer-shut" ["drawer-shut"],
    FolderOut "folder-out" ["folder-out"],
    FolderFlick "folder-flick" ["folder-flick"],
    FolderBack "folder-back" ["folder-back"],
    Copy "copy" ["copy"],
    Toss "toss" ["toss"],
    Bin "bin" ["bin"],
    Tip "tip" ["tip"],
    Can "can" ["can"],
    Shake "shake" ["shake"],
    Flatten "flatten" ["flatten"],
    Crumple "crumple" ["crumple"],
    Jiggle "jiggle" ["jiggle"],
    PickUp "pick-up" ["pick-up"],
    Hang "hang" ["hang"],
    Throw "throw" ["throw"],
    // The same, but it lands on somebody.
    Hit "hit" ["hit-1", "hit-2", "hit-3", "hit-4", "hit-5"],
    BagOpen "bag-open" ["bag-open"],
    BagIn "bag-in" ["bag-in"],
    BagJiggle "bag-jiggle" ["bag-jiggle"],
    Gun "gun" ["gun"],
    Gate "gate" ["gate"],
    Fizz "fizz" ["fizz"],
    Card "card" ["card-1", "card-2", "card-3", "card-4"],
    CardOut "card-out" ["card-out"],
    Button "button" ["button-1", "button-2", "button-3", "button-4"],
    RedCover "red-cover" ["red-cover"],
    RedPress "red-press" ["red-press"],
    Light "light" ["light-1", "light-2", "light-3"],
    KeyIn "key-in" ["key-in"],
    Bolt "bolt" ["bolt"],
    Rattle "rattle" ["rattle"],
    Shutter "shutter" ["shutter"],
    TapeStart "tape-start" ["tape-start"],
    TapeStop "tape-stop" ["tape-stop"],
    Matchbox "matchbox" ["matchbox"],
    Strike "strike" ["strike"],
    Puff "puff" ["puff"],
    Sizzle "sizzle" ["sizzle"],
    Burn "burn" ["burn"],
    Ladder "ladder" ["ladder"],
    Plug "plug" ["plug"],
    Tick "tick" ["tick"],
    Whirl "whirl" ["whirl"],
    Clatter "clatter" ["clatter"],
    Pen "pen" ["pen"],
    Stamp "stamp" ["stamp"],
    // Pam, who speaks up after the pen or the stamp. These begin with as much silence.
    Pam "pam" ["pam-1", "pam-2", "pam-3", "pam-4", "pam-5", "pam-6"],
    Hm "hm" ["hm-1", "hm-2", "hm-3"],
    OhDear "oh-dear" ["oh-dear"],
    Hatch "hatch" ["hatch"],
    LawnChair "lawn-chair" ["lawn-chair"],
    Squeak "squeak" ["squeak-1", "squeak-2", "squeak-3", "squeak-4"],
    Online "online" ["online"],
    Offline "offline" ["offline"],
    Snap "snap" ["snap"],
    Tag "tag" ["tag"],
    Lever "lever" ["lever"],
}

/// What goes on behind all that, wherever you are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Background {
    /// A slow piano.
    Indoors,
    /// Leaves and birds. They say nothing of the room.
    Porch,
    /// The same, once the birds are asleep.
    Night,
    /// The fans and the air conditioning of the server room.
    Servers,
}

impl Background {
    /// The one whose recordings it has.
    fn read_as(self) -> Background {
        match self {
            Background::Night => Background::Porch,
            own => own,
        }
    }

    fn has(self, part: &Loop) -> bool {
        part.part_of == self || (self == Background::Night && part.name == "leaves")
    }
}

/// A recording that ends where it begins.
struct Loop {
    name: &'static str,
    ogg: &'static [u8],
    /// The recordings are much louder than they are to be, or they would hiss.
    loud: f32,
    part_of: Background,
}

macro_rules! part {
    ($name:literal, $loud:literal, $part_of:ident) => {
        Loop {
            name: $name,
            ogg: include_bytes!(concat!("../assets/sounds/", $name, ".ogg")),
            loud: $loud,
            part_of: Background::$part_of,
        }
    };
}

/// Those that play together are not equally long, so that they meet differently
/// each time.
const LOOPS: [Loop; 7] = [
    part!("chords", 0.048, Indoors),
    part!("notes", 0.052, Indoors),
    part!("leaves", 0.136, Porch),
    part!("chirps", 0.109, Porch),
    part!("songs", 0.072, Porch),
    part!("fans", 0.065, Servers),
    part!("air", 0.017, Servers),
];

/// Their samples, once somebody wanted to hear them. They are long, so as small
/// as they come.
static UNROLLED: [OnceLock<Vec<i16>>; LOOPS.len()] = [const { OnceLock::new() }; LOOPS.len()];

/// What a radio plays, which loops too: a hiss, and the tone of somebody who sends. What it
/// is called, the recording, and how loud that is at most.
const RADIO: [(&str, &[u8], f32); 2] = [
    ("hiss", include_bytes!("../assets/sounds/hiss.ogg"), 0.07),
    ("tone", include_bytes!("../assets/sounds/tone.ogg"), 0.025),
];

static RECEIVED: [OnceLock<Vec<i16>>; RADIO.len()] = [const { OnceLock::new() }; RADIO.len()];

/// Read a recording that is to stay in memory.
fn read(name: &str, ogg: &[u8]) -> Vec<i16> {
    let all = decode(ogg).unwrap_or_else(|error| {
        tracing::warn!("no sound {name}: {error:#}");
        Vec::new()
    });
    let whole = |s: f32| (s * f32::from(i16::MAX)) as i16;
    all.into_iter().map(whole).collect()
}

/// The same as `unroll`, for the radio.
fn warm_up() {
    for ((name, ogg, _), samples) in RADIO.iter().zip(&RECEIVED) {
        samples.get_or_init(|| read(name, ogg));
    }
}

/// Read the recordings for this, unless that is done. It takes a moment.
fn unroll(background: Background) {
    let background = background.read_as();
    for (part, samples) in LOOPS.iter().zip(&UNROLLED) {
        if part.part_of == background {
            samples.get_or_init(|| read(part.name, part.ogg));
        }
    }
}

/// Whether all of this has been read.
fn unrolled(background: Background) -> bool {
    let background = background.read_as();
    let mut parts = LOOPS.iter().zip(&UNROLLED);
    parts.all(|(part, samples)| part.part_of != background || samples.get().is_some())
}

impl Noise {
    /// Whether it may be heard on the porch or in your sleep. All else is about
    /// the room.
    fn outside(self) -> bool {
        matches!(
            self,
            Noise::KeyIn
                | Noise::Bolt
                | Noise::Rattle
                | Noise::DoorOpen
                | Noise::Bed
                | Noise::IntoBed
                | Noise::Snore
                | Noise::Clunk
                | Noise::Alarm
                | Noise::Waking
                // You are asleep before you are down.
                | Noise::Clatter
        )
    }
}

/// How much is left of a sound from this many metres away.
pub fn loudness(distance: f32) -> f32 {
    if distance <= NEAR {
        1.0
    } else if distance < HALF {
        (NEAR / distance).powf(2.0_f32.ln() / (HALF / NEAR).ln())
    } else {
        0.5 * HALF / distance
    }
}

/// Whether what comes `at` this many seconds came in the last `dt` of `time`.
pub fn passed(time: f32, dt: f32, at: f32) -> bool {
    time >= at && time - dt < at
}

#[derive(Debug, Clone, Copy)]
enum Order {
    Play(Noise, f32),
    /// This recording of `Noise::Hit`, so that a tape has the same one.
    Hit(usize, f32),
    /// Pam says this recording of it, for the same reason.
    Say(Noise, usize),
    Start(Noise),
    Stop(Noise),
    Hush,
    /// Have this in the background, or nothing, within so many seconds.
    Surround(Option<Background>, f32),
    /// Have a radio play, this clearly from 0 to 1, or none.
    Tune(Option<f32>),
}

impl Order {
    /// Whether it says how things are from now on, which holds also if nobody hears it yet.
    fn lasts(self) -> bool {
        matches!(self, Order::Surround(..) | Order::Tune(_))
    }

    /// Have what it plays in memory, which takes a moment.
    fn prepare(self) {
        match self {
            Order::Surround(Some(background), _) => unroll(background),
            Order::Tune(Some(_)) => warm_up(),
            _ => {}
        }
    }
}

enum Message {
    Order(Order, Instant),
    /// There is a stream now, or not.
    Connected(Result<PlaybackStream>),
    /// The computer slept, and the server may have gone meanwhile.
    Slept,
}

/// Numbers that look like chance, and come again with the same seed.
struct Dice(u32);

impl Dice {
    /// Different each time, but headless always the same.
    fn new(headless: bool) -> Dice {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let seed = now.map_or(0, |now| now.subsec_nanos());
        Dice(if headless { SEED } else { (SEED ^ seed).max(1) })
    }

    fn roll(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    /// One of so many, but not the one from last time.
    fn other(&mut self, count: usize, last: usize) -> Option<usize> {
        match count {
            0 => None,
            1 => Some(0),
            _ if last < count => Some((last + 1 + self.roll() as usize % (count - 1)) % count),
            _ => Some(self.roll() as usize % count),
        }
    }
}

/// Who is below the window, and yells if something lands on them.
pub struct Yells {
    /// In percent.
    chance: u8,
    /// How long nobody is hit after somebody was.
    clear: Duration,
    dice: Dice,
    hit: Option<Instant>,
    last: usize,
}

impl Yells {
    /// With a chance that you chose, if any. Headless nobody is there unless you chose
    /// one, and it always goes the same way.
    pub fn new(chosen: Option<u8>, headless: bool) -> Yells {
        Yells {
            chance: chosen.unwrap_or(if headless { 0 } else { HITS }),
            clear: if chosen.is_some() { YELLING } else { CLEAR },
            dice: Dice::new(headless),
            hit: None,
            last: usize::MAX,
        }
    }

    /// Whether what flies out now hits somebody, and which recording that is.
    fn hit(&mut self, now: Instant) -> Option<usize> {
        let clear = self.hit.is_some_and(|hit| now - hit < self.clear);
        if clear || self.dice.roll() % 100 >= u32::from(self.chance) {
            return None;
        }
        let count = RECORDINGS[Noise::Hit as usize].len();
        self.last = self.dice.other(count, self.last)?;
        self.hit = Some(now);
        Some(self.last)
    }
}

/// What the world plays its sounds on.
pub struct Sounds {
    /// None if nobody is to hear them.
    queue: Option<mpsc::SyncSender<Message>>,
    /// Where to write down what plays, and since when.
    log: Option<(File, Instant)>,
    beeps: bool,
    /// Whether you are on the porch or asleep, where you hear nothing of the room.
    outside: Cell<bool>,
    motor: Cell<bool>,
    background: Cell<Option<Background>>,
    radio: Cell<Option<f32>>,
    /// The tape that runs hears all of it too, unless there is to be no sound.
    tape: RefCell<Option<mpsc::Sender<(Order, Instant)>>>,
    pub silent: bool,
    pub yells: RefCell<Yells>,
    /// What Pam says next, and which recording of each noise she said last.
    pam: RefCell<(Dice, Vec<usize>)>,
}

impl Sounds {
    pub fn new(heard: bool, beeps: bool, log: Option<&Path>) -> Result<Sounds> {
        let queue = if heard { start().ok() } else { None };
        let create =
            |path: &Path| File::create(path).with_context(|| format!("writing {}", path.display()));
        let log = log.map(create).transpose()?;
        Ok(Sounds {
            queue,
            log: log.map(|file| (file, ticks::now())),
            beeps,
            outside: Cell::new(false),
            motor: Cell::new(false),
            background: Cell::new(None),
            radio: Cell::new(None),
            tape: RefCell::new(None),
            silent: false,
            yells: RefCell::new(Yells::new(Some(0), true)),
            pam: RefCell::new((Dice::new(!heard), vec![usize::MAX; RECORDINGS.len()])),
        })
    }

    /// Something you do or hold yourself makes this noise.
    pub fn play(&self, noise: Noise) {
        self.play_from(noise, 0.0);
    }

    /// The same, this many metres away.
    pub fn play_from(&self, noise: Noise, distance: f32) {
        let muted = noise == Noise::Beep && !self.beeps;
        if muted || (self.outside.get() && !noise.outside()) {
            return;
        }
        let loud = loudness(distance);
        self.write(noise.name(), loud);
        self.send(Order::Play(noise, loud));
    }

    /// Something flies out of the window, from this many metres away, and may hit somebody.
    pub fn throw(&self, distance: f32) {
        if self.outside.get() {
            return;
        }
        let Some(which) = self.yells.borrow_mut().hit(ticks::now()) else {
            return self.play_from(Noise::Throw, distance);
        };
        let loud = loudness(distance);
        self.write(Noise::Hit.name(), loud);
        self.send(Order::Hit(which, loud));
    }

    /// Pam says this, and never the same way twice in a row.
    pub fn say(&self, noise: Noise) {
        if self.outside.get() {
            return;
        }
        let (dice, last) = &mut *self.pam.borrow_mut();
        let last = &mut last[noise as usize];
        let Some(which) = dice.other(RECORDINGS[noise as usize].len(), *last) else {
            return;
        };
        *last = which;
        self.write(noise.name(), 1.0);
        self.send(Order::Say(noise, which));
    }

    /// The lift's motor, which runs until it is told to stop.
    pub fn run_motor(&self, on: bool) {
        if self.outside.get() || self.motor.replace(on) == on {
            return;
        }
        let noise = Noise::LiftMotor;
        self.write(noise.name(), if on { 1.0 } else { 0.0 });
        self.send(if on {
            Order::Start(noise)
        } else {
            Order::Stop(noise)
        });
    }

    pub fn motor_runs(&self) -> bool {
        self.motor.get()
    }

    /// This one ends early.
    pub fn stop(&self, noise: Noise) {
        self.send(Order::Stop(noise));
    }

    /// You are out on the porch, or asleep: everything in the room falls silent, and stays
    /// so until you are back.
    pub fn hush(&self) {
        self.outside.set(true);
        self.motor.set(false);
        self.write("hush", 0.0);
        self.send(Order::Hush);
    }

    pub fn back_inside(&self) {
        self.outside.set(false);
    }

    /// The computer slept. Whatever stream there was may be dead, so the next
    /// noise asks for a new one at once.
    pub fn slept(&self) {
        if let Some(queue) = &self.queue {
            let _ = queue.try_send(Message::Slept);
        }
    }

    /// Have this in the background from now on, or nothing. It takes so many seconds to
    /// come and go. Asking for what there is already does nothing.
    pub fn surround(&self, background: Option<Background>, within: f32) {
        let before = self.background.get();
        if self.silent || before == background {
            return;
        }
        // Nobody asks again for what was lost, so this one waits for its turn.
        if !self.send(Order::Surround(background, within)) {
            return;
        }
        self.background.set(background);
        for (parts, loud) in [(before, 0.0), (background, 1.0)] {
            for part in LOOPS.iter().filter(|part| Some(part.part_of) == parts) {
                self.write(part.name, loud);
            }
        }
    }

    /// Have the radio play from now on, this clearly from 0 to 1, or not at all. Asking for
    /// what there is already does nothing.
    pub fn tune(&self, clear: Option<f32>) {
        // Finer than anybody hears, and few enough for the queue.
        let clear = clear.map(|clear| (clear.clamp(0.0, 1.0) * 50.0).round() / 50.0);
        let before = self.radio.get();
        if self.silent || before == clear || !self.send(Order::Tune(clear)) {
            return;
        }
        self.radio.set(clear);
        if before.is_some() != clear.is_some() {
            self.write("radio", if clear.is_some() { 1.0 } else { 0.0 });
        }
    }

    #[cfg(test)]
    pub fn tuned(&self) -> Option<f32> {
        self.radio.get()
    }

    #[cfg(test)]
    pub fn surrounded_by(&self) -> Option<Background> {
        self.background.get()
    }

    /// Have a tape hear everything from now on, until `stop_recording`.
    pub fn record(&self) -> Recorded {
        let (tape, notes) = mpsc::channel();
        if !self.silent {
            if self.motor.get() {
                let _ = tape.send((Order::Start(Noise::LiftMotor), ticks::now()));
            }
            let around = Order::Surround(self.background.get(), FADE);
            let _ = tape.send((around, ticks::now()));
            if let Some(clear) = self.radio.get() {
                let _ = tape.send((Order::Tune(Some(clear)), ticks::now()));
            }
            *self.tape.borrow_mut() = Some(tape);
        }
        Recorded(notes)
    }

    pub fn stop_recording(&self) {
        *self.tape.borrow_mut() = None;
    }

    /// Never waits. If the queue is full, nobody hears this one, and it is false.
    fn send(&self, order: Order) -> bool {
        let queued = match &self.queue {
            Some(queue) => queue
                .try_send(Message::Order(order, Instant::now()))
                .is_ok(),
            None => true,
        };
        // What lasts comes again if it was lost, and a tape needs it only once.
        if (queued || !order.lasts())
            && let Some(tape) = &*self.tape.borrow()
        {
            let _ = tape.send((order, ticks::now()));
        }
        queued
    }

    fn write(&self, name: &str, loud: f32) {
        if let Some((mut file, since)) = self.log.as_ref().map(|(file, since)| (file, since)) {
            let time = ticks::since(*since).as_secs_f32();
            if let Err(error) = writeln!(file, "{time:.3} {name:<12} {loud:.2}") {
                tracing::warn!("could not write down a sound: {error}");
            }
        }
    }
}

/// One moment of the beeps.
fn beep(at: u32) -> f32 {
    tone(at, PITCH, BEEPS, APART, BEEP)
}

/// One moment of so many chirps of the smoke alarm, as far apart as its light blinks.
fn chirp(at: u32, count: usize) -> f32 {
    let ms = |seconds: f32| (seconds * 1000.0) as u32;
    let (apart, long) = (ms(matches::APART), ms(matches::CHIRP));
    tone(at, SHRILL, count as u32, apart, long)
}

/// One moment of so many tones, this far apart and this long in milliseconds.
fn tone(at: u32, pitch: u32, count: u32, apart: u32, long: u32) -> f32 {
    let ms = at * 1000 / RATE;
    if ms >= count * apart || ms % apart >= long {
        return 0.0;
    }
    // Two overtones give it its edge. A plain square would hiss.
    let turn = std::f32::consts::TAU * (at * pitch % RATE) as f32 / RATE as f32;
    let wave = turn.sin() + (turn * 3.0).sin() / 3.0;
    // A short slope at both ends, or it clicks.
    let into = at % (apart * RATE / 1000);
    let left = long * RATE / 1000 - into;
    let slope = (into.min(left) as f32 / (RATE as f32 * 0.002)).min(1.0);
    wave * slope * LOUD
}

/// All samples of a recording.
fn decode(ogg: &[u8]) -> Result<Vec<f32>> {
    let mut reader = OggStreamReader::new(Cursor::new(ogg))?;
    let (rate, channels) = (
        reader.ident_hdr.audio_sample_rate,
        reader.ident_hdr.audio_channels,
    );
    anyhow::ensure!(
        (rate, channels) == (RATE, 1),
        "{channels} channels at {rate} Hz"
    );
    let mut all = Vec::new();
    while let Some(packet) = reader.read_dec_packet_generic::<Vec<Vec<f32>>>()? {
        all.extend(packet.into_iter().next().unwrap_or_default());
    }
    Ok(all)
}

/// Every recording, ready to play, in the order of `Noise`.
type Library = Vec<Vec<Vec<f32>>>;

fn library() -> Library {
    let mut all: Library = Vec::new();
    for files in RECORDINGS {
        let decoded = files.iter().filter_map(|(name, ogg)| {
            let result = decode(ogg);
            result
                .inspect_err(|error| tracing::warn!("no sound {name}: {error:#}"))
                .ok()
        });
        all.push(decoded.collect());
    }
    all[Noise::Beep as usize] = vec![(0..BEEPS * APART * RATE / 1000).map(beep).collect()];
    for (noise, count) in [(Noise::SmokeAlarm, matches::CHIRPS), (Noise::Chirp, 1)] {
        let long = count as f32 * matches::APART * RATE as f32;
        all[noise as usize] = vec![(0..long as u32).map(|at| chirp(at, count)).collect()];
    }
    all
}

/// One sound that plays.
struct Voice {
    noise: Noise,
    which: usize,
    at: usize,
    loud: f32,
    /// It starts over at its end, and has come up this far, from 0 to 1.
    loops: bool,
    risen: f32,
    /// It is going: how much is left, and how much less with every sample.
    going: Option<(f32, f32)>,
}

impl Voice {
    /// Whether it began so recently that the same again is its echo.
    fn fresh(&self) -> bool {
        (self.at as f32) < ECHO * RATE as f32
    }
}

/// How one of `LOOPS` is getting on.
#[derive(Clone, Copy, Default)]
struct Drone {
    at: usize,
    /// How far it has come up, from 0 to 1, and how much that changes with every
    /// sample until it is up or gone.
    risen: f32,
    by: f32,
}

impl Drone {
    /// Whether it plays, or is about to.
    fn runs(&self) -> bool {
        self.risen > 0.0 || self.by > 0.0
    }
}

/// The hiss and the tone of a radio.
#[derive(Default)]
struct Dial {
    at: [usize; RADIO.len()],
    /// How loud each is, from 0 to 1, and is to be.
    now: [f32; RADIO.len()],
    to: [f32; RADIO.len()],
}

impl Dial {
    fn tune(&mut self, clear: Option<f32>) {
        self.to = clear.map_or([0.0; 2], |clear| [1.0 - CLEARS * clear, clear]);
    }

    fn runs(&self) -> bool {
        [self.now, self.to] != [[0.0; 2]; 2]
    }

    /// The next moment of it.
    fn next(&mut self) -> f32 {
        if !self.runs() {
            return 0.0;
        }
        // Gone as fast as all else when you lock.
        let within = if self.to == [0.0; 2] { HUSH } else { RISE };
        let by = 1.0 / (within * RATE as f32);
        let mut sum = 0.0;
        for (i, (_, _, loud)) in RADIO.iter().enumerate() {
            let Some(samples) = RECEIVED[i].get().filter(|all| !all.is_empty()) else {
                // It is still being read. If it goes before that, it never was there.
                self.now[i] = 0.0;
                continue;
            };
            sum += f32::from(samples[self.at[i]]) / f32::from(i16::MAX) * loud * self.now[i];
            self.at[i] = (self.at[i] + 1) % samples.len();
            self.now[i] += (self.to[i] - self.now[i]).clamp(-by, by);
        }
        sum
    }
}

/// Adds up all that plays at once.
struct Mixer {
    library: Library,
    voices: Vec<Voice>,
    drones: [Drone; LOOPS.len()],
    radio: Dial,
    /// The recording of each noise that played last.
    last: Vec<usize>,
    dice: Dice,
    /// How much of it all gets through, less than 1 after too much at once.
    gain: f32,
    /// When the server last asked for more, and when there last was any.
    asked: Instant,
    heard: Instant,
}

impl Mixer {
    fn new(library: Library) -> Mixer {
        let now = Instant::now();
        Mixer {
            last: vec![usize::MAX; library.len()],
            library,
            voices: Vec::with_capacity(VOICES),
            drones: Default::default(),
            radio: Dial::default(),
            dice: Dice(SEED),
            gain: 1.0,
            asked: now,
            heard: now,
        }
    }

    /// One of its recordings, but not the one from last time.
    fn choose(&mut self, noise: Noise) -> Option<usize> {
        let count = self.library[noise as usize].len();
        let last = self.last[noise as usize];
        let which = self.dice.other(count, last)?;
        self.last[noise as usize] = which;
        Some(which)
    }

    fn play(&mut self, noise: Noise, loud: f32) {
        // What flies out along with something that hits somebody is part of that.
        let same = |v: &Voice| v.noise == noise || (v.noise, noise) == (Noise::Hit, Noise::Throw);
        let echo = |v: &Voice| same(v) && v.fresh();
        if self.voices.len() >= VOICES || self.voices.iter().any(echo) {
            return;
        }
        let Some(which) = self.choose(noise) else {
            return;
        };
        // No foot lands quite like the other.
        let loud = if noise == Noise::Step {
            loud * (0.8 + 0.2 * (self.dice.roll() % 100) as f32 / 100.0)
        } else {
            loud
        };
        self.begin(noise, which, loud);
    }

    /// Something hits somebody. A throw at the same moment becomes this one, as both
    /// begin with the same whoosh.
    fn hit(&mut self, which: usize, loud: f32) {
        let thrown = |v: &&mut Voice| v.noise == Noise::Throw && v.fresh();
        match self.voices.iter_mut().find(thrown) {
            Some(voice) if which < self.library[Noise::Hit as usize].len() => {
                (voice.noise, voice.which) = (Noise::Hit, which);
                voice.loud = voice.loud.max(loud);
            }
            _ => self.begin(Noise::Hit, which, loud),
        }
    }

    /// Pam has one voice: she does not say the same kind of thing over itself, and breaks off for
    /// another.
    fn say(&mut self, noise: Noise, which: usize) {
        let talks = |v: &Voice| v.noise == noise && v.going.is_none();
        if self.voices.iter().any(talks) {
            return;
        }
        for hers in [Noise::Pam, Noise::Hm, Noise::OhDear] {
            self.stop(Some(hers), HUSH);
        }
        self.begin(noise, which, 1.0);
    }

    /// Play this recording of it, if there is room and it could be read.
    fn begin(&mut self, noise: Noise, which: usize, loud: f32) {
        if self.voices.len() >= VOICES || which >= self.library[noise as usize].len() {
            return;
        }
        self.voices.push(Voice {
            noise,
            which,
            at: 0,
            loud,
            loops: false,
            risen: 1.0,
            going: None,
        });
    }

    fn start(&mut self, noise: Noise) {
        let runs = |v: &Voice| v.noise == noise && v.loops && v.going.is_none();
        if self.voices.iter().any(runs) || self.voices.len() >= VOICES {
            return;
        }
        if let Some(which) = self.choose(noise) {
            self.voices.push(Voice {
                noise,
                which,
                at: 0,
                loud: 1.0,
                loops: true,
                risen: 0.0,
                going: None,
            });
        }
    }

    /// Let those of this noise, or all, fade out within so many seconds.
    fn stop(&mut self, noise: Option<Noise>, within: f32) {
        for voice in &mut self.voices {
            if noise.is_none_or(|noise| voice.noise == noise) {
                let left = voice.going.map_or(1.0, |(left, _)| left);
                voice.going = Some((left, 1.0 / (within * RATE as f32)));
            }
        }
    }

    fn take(&mut self, order: Order) {
        match order {
            Order::Play(noise, loud) => self.play(noise, loud),
            Order::Hit(which, loud) => self.hit(which, loud),
            Order::Say(noise, which) => self.say(noise, which),
            Order::Start(noise) => self.start(noise),
            Order::Stop(noise) => self.stop(Some(noise), FADE),
            Order::Hush => self.stop(None, HUSH),
            Order::Surround(background, within) => self.surround(background, within),
            Order::Tune(clear) => self.radio.tune(clear),
        }
    }

    fn surround(&mut self, background: Option<Background>, within: f32) {
        let by = 1.0 / (within * RATE as f32);
        for (part, drone) in LOOPS.iter().zip(&mut self.drones) {
            let wanted = background.is_some_and(|background| background.has(part));
            drone.by = if wanted { by } else { -by };
        }
    }

    /// Nobody hears any of it any more. Only the background and the radio come again, if there is to
    /// be one by then, and as softly as the first time.
    fn cut(&mut self) {
        self.voices.clear();
        self.radio.now = Default::default();
        for drone in &mut self.drones {
            *drone = Drone {
                by: drone.by.max(0.0),
                ..Drone::default()
            };
        }
    }

    /// Whether there is anything to hear, now or soon.
    fn busy(&self) -> bool {
        !self.voices.is_empty() || self.drones.iter().any(Drone::runs) || self.radio.runs()
    }

    /// The next moment of the background.
    fn drone(&mut self) -> f32 {
        if !self.drones.iter().any(Drone::runs) {
            return 0.0;
        }
        // The melody keeps time with the chords, so neither starts without the other.
        // In the order of `Background`.
        let all = [
            Background::Indoors,
            Background::Porch,
            Background::Night,
            Background::Servers,
        ];
        let ready = all.map(unrolled);
        let mut sum = 0.0;
        for ((part, samples), drone) in LOOPS.iter().zip(&UNROLLED).zip(&mut self.drones) {
            if !drone.runs() || !ready[part.part_of as usize] {
                continue;
            }
            let Some(samples) = samples.get() else {
                continue;
            };
            let Some(sample) = samples.get(drone.at) else {
                *drone = Drone::default();
                continue;
            };
            sum += f32::from(*sample) / f32::from(i16::MAX) * part.loud * drone.risen;
            drone.at = (drone.at + 1) % samples.len();
            drone.risen = (drone.risen + drone.by).min(1.0);
            if drone.risen <= 0.0 {
                // From the start, the next time.
                *drone = Drone::default();
            }
        }
        sum
    }

    /// The next moment of all of it.
    fn next(&mut self) -> f32 {
        let mut sum = self.drone() + self.radio.next();
        let library = &self.library;
        self.voices.retain_mut(|voice| {
            let samples = &library[voice.noise as usize][voice.which];
            let Some(sample) = samples.get(voice.at) else {
                return false;
            };
            let mut loud = voice.loud * voice.risen;
            voice.risen = (voice.risen + 1.0 / (RISE * RATE as f32)).min(1.0);
            if let Some((left, by)) = &mut voice.going {
                loud *= *left;
                *left -= *by;
                if *left <= 0.0 {
                    return false;
                }
            }
            sum += sample * loud;
            voice.at += 1;
            if voice.loops && voice.at == samples.len() {
                voice.at = 0;
            }
            true
        });
        // Down at once, and slowly up again.
        self.gain = (self.gain + 1.0 / (RECOVERY * RATE as f32)).min(1.0);
        if sum.abs() * self.gain > CEILING {
            self.gain = CEILING / sum.abs();
        }
        sum * self.gain
    }

    /// Fill what the server wants. That is silence if there is nothing, as
    /// stopping short would end the stream.
    fn fill(&mut self, out: &mut [u8]) -> usize {
        self.asked = Instant::now();
        if self.busy() {
            self.heard = self.asked;
        }
        let (samples, rest) = out.as_chunks_mut::<2>();
        for sample in samples {
            *sample = ((self.next() * f32::from(i16::MAX)) as i16).to_le_bytes();
        }
        rest.fill(0);
        out.len()
    }
}

/// What a tape hears, and when it did.
pub struct Recorded(mpsc::Receiver<(Order, Instant)>);

/// Plays that again for the tape, by the tape's own clock.
pub struct Soundtrack {
    mixer: Mixer,
    notes: mpsc::Receiver<(Order, Instant)>,
    /// The first that is not due yet.
    next: Option<(Order, Instant)>,
}

impl Soundtrack {
    pub const RATE: u32 = RATE;

    /// Reads all recordings, so not where anybody waits for it.
    pub fn new(Recorded(notes): Recorded) -> Soundtrack {
        Soundtrack {
            mixer: Mixer::new(library()),
            notes,
            next: None,
        }
    }

    /// The next `count` samples, two bytes each, with what came until `now`.
    pub fn play(&mut self, now: Instant, count: usize) -> Vec<u8> {
        while let Some((order, at)) = self.next.take().or_else(|| self.notes.try_recv().ok()) {
            if at > now {
                self.next = Some((order, at));
                break;
            }
            order.prepare();
            self.mixer.take(order);
        }
        let mut out = vec![0; count * 2];
        self.mixer.fill(&mut out);
        out
    }
}

fn lock(mixer: &Mutex<Mixer>) -> MutexGuard<'_, Mixer> {
    mixer.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Ask the sound server for a stream. This can take forever.
fn connect(mixer: Arc<Mutex<Mixer>>, volume: protocol::ChannelVolume) -> Result<PlaybackStream> {
    let socket = pulseaudio::socket_path_from_env().context("there is no sound server")?;
    // `Client::from_env` sends none if there is no file, which PipeWire refuses.
    let client = Client::new_unix(
        c"Defenestrate",
        UnixStream::connect(socket)?,
        Some(cookie()),
    )?;
    let params = protocol::PlaybackStreamParams {
        sample_spec: protocol::SampleSpec {
            format: protocol::SampleFormat::S16Le,
            channels: 1,
            sample_rate: RATE,
        },
        channel_map: protocol::ChannelMap::mono(),
        cvolume: Some(volume),
        sink_name: Some(protocol::DEFAULT_SINK.to_owned()),
        buffer_attr: protocol::stream::BufferAttr {
            target_length: AHEAD * RATE / 1000 * 2,
            ..Default::default()
        },
        flags: protocol::stream::StreamFlags {
            adjust_latency: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let source = (move |out: &mut [u8]| lock(&mixer).fill(out)).as_playback_source();
    Ok(zbus::block_on(
        client.create_playback_stream(params, source),
    )?)
}

/// Send the server a request, and do not wait for its answer.
fn ask(request: impl Future) {
    let _ = pin!(request).poll(&mut Context::from_waker(Waker::noop()));
}

enum Line {
    /// Not before this.
    Closed(Instant),
    /// Somebody is asking since then.
    Dialling(Instant),
    /// The same, but nobody waits for it any more.
    Forgotten,
    Open {
        stream: PlaybackStream,
        paused: bool,
    },
}

/// The thread that takes the notes. Only this one knows about the server.
struct Player {
    mixer: Arc<Mutex<Mixer>>,
    line: Line,
    /// What came while there was no stream yet.
    early: Vec<(Order, Instant)>,
    /// To hear from the thread that connects.
    own: mpsc::SyncSender<Message>,
    said: bool,
}

impl Player {
    fn dial(&mut self) {
        let (mixer, own) = (self.mixer.clone(), self.own.clone());
        let call = move || {
            let result = connect(mixer, protocol::ChannelVolume::norm(1));
            let _ = own.send(Message::Connected(result));
        };
        let thread = thread::Builder::new().name("sound server".into());
        self.line = match thread.spawn(call) {
            Ok(_) => Line::Dialling(Instant::now()),
            Err(_) => Line::Closed(Instant::now() + RETRY),
        };
    }

    fn give_up(&mut self, why: &str) {
        if !std::mem::replace(&mut self.said, true) {
            tracing::warn!("no sound: {why}");
        }
        self.early.clear();
        lock(&self.mixer).cut();
        self.line = match self.line {
            // That thread still hangs there. One is enough.
            Line::Dialling(_) => Line::Forgotten,
            _ => Line::Closed(Instant::now() + RETRY),
        };
    }

    fn take(&mut self, order: Order, since: Instant) {
        if order.lasts() {
            // Also if nobody listens now, so that it is there for whoever does next.
            lock(&self.mixer).take(order);
            // You turn the radio all the time, and it is read only once.
            let tuned = matches!(order, Order::Tune(_));
            let read = tuned && RECEIVED.iter().all(|samples| samples.get().is_some());
            if !read {
                let reader = thread::Builder::new().name("background".into());
                let _ = reader.spawn(move || order.prepare());
            }
        }
        if matches!(self.line, Line::Closed(from) if Instant::now() >= from) {
            self.dial();
        }
        match &mut self.line {
            Line::Open { stream, paused } => {
                let mut mixer = lock(&self.mixer);
                let late = since.elapsed() > LATE;
                let done = order.lasts();
                let once = matches!(order, Order::Play(..) | Order::Hit(..) | Order::Say(..));
                if !(done || late && once) {
                    mixer.take(order);
                }
                if *paused && mixer.busy() {
                    (mixer.asked, mixer.heard) = (Instant::now(), Instant::now());
                    drop(mixer);
                    ask(stream.uncork());
                    *paused = false;
                }
            }
            Line::Dialling(_) if !order.lasts() => {
                self.early.push((order, since));
            }
            Line::Dialling(_) => {}
            Line::Closed(_) | Line::Forgotten => {}
        }
    }

    fn slept(&mut self) {
        if !matches!(self.line, Line::Dialling(_)) {
            lock(&self.mixer).cut();
            self.line = Line::Closed(Instant::now());
        }
    }

    fn connected(&mut self, result: Result<PlaybackStream>) {
        match result {
            Ok(stream) => {
                let now = Instant::now();
                {
                    let mut mixer = lock(&self.mixer);
                    (mixer.asked, mixer.heard) = (now, now);
                }
                self.line = Line::Open {
                    stream,
                    paused: false,
                };
                for (order, since) in std::mem::take(&mut self.early) {
                    self.take(order, since);
                }
            }
            Err(error) => {
                self.line = Line::Closed(Instant::now());
                self.give_up(&format!("{error:#}"));
            }
        }
    }

    /// Give up on a server that does not answer, and rest when all is quiet.
    fn look(&mut self) {
        match &mut self.line {
            Line::Dialling(since) if since.elapsed() > PATIENCE => self.give_up("no answer"),
            Line::Open {
                stream,
                paused: paused @ false,
            } => {
                let (asked, heard) = {
                    let mixer = lock(&self.mixer);
                    (mixer.asked, mixer.heard)
                };
                if asked.elapsed() > PATIENCE {
                    self.give_up("the server went away");
                } else if heard.elapsed() > REST {
                    ask(stream.cork());
                    *paused = true;
                }
            }
            _ => {}
        }
    }

    /// Whether to look again soon, or only when there is a note.
    fn restless(&self) -> bool {
        matches!(
            self.line,
            Line::Dialling(_) | Line::Open { paused: false, .. }
        )
    }

    fn run(mut self, notes: mpsc::Receiver<Message>) {
        self.dial();
        loop {
            let message = if self.restless() {
                notes.recv_timeout(Duration::from_millis(500))
            } else {
                notes
                    .recv()
                    .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            };
            match message {
                Ok(Message::Order(order, since)) => self.take(order, since),
                Ok(Message::Connected(result)) => self.connected(result),
                Ok(Message::Slept) => self.slept(),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            self.look();
        }
    }
}

fn start() -> std::io::Result<mpsc::SyncSender<Message>> {
    let (queue, notes) = mpsc::sync_channel(QUEUE);
    let own = queue.clone();
    thread::Builder::new()
        .name("sounds".into())
        .spawn(move || {
            let player = Player {
                mixer: Arc::new(Mutex::new(Mixer::new(library()))),
                line: Line::Closed(Instant::now()),
                early: Vec::new(),
                own,
                said: false,
            };
            player.run(notes);
        })?;
    Ok(queue)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn second() -> usize {
        RATE as usize
    }

    /// A mixer whose every noise is this one sample, for a second.
    fn flat(sample: f32) -> Mixer {
        let one = vec![vec![sample; second()]; 3];
        Mixer::new(vec![one; Noise::ALL.len()])
    }

    fn take(mixer: &mut Mixer, count: usize) -> Vec<f32> {
        (0..count).map(|_| mixer.next()).collect()
    }

    #[test]
    fn three_short_and_quiet_beeps() {
        let all: Vec<f32> = (0..RATE / 2).map(beep).collect();
        let loud = |ms: u32| {
            let at = (ms * RATE / 1000) as usize;
            all[at..at + 480].iter().any(|s| s.abs() > 0.015)
        };
        let heard: Vec<bool> = (0..48).map(|i| loud(i * 10)).collect();
        let starts = heard.windows(2).filter(|w| !w[0] && w[1]).count();
        assert_eq!(starts + heard[0] as usize, 3);
        assert!(all.iter().all(|s| s.abs() < 1.0 / 8.0));
        // It starts and ends at rest.
        assert_eq!((all[0], all[all.len() - 1]), (0.0, 0.0));
    }

    /// As loud as the beeper, and off when its light is.
    #[test]
    fn the_smoke_alarm_chirps_as_it_blinks() {
        let library = library();
        for (noise, count) in [(Noise::SmokeAlarm, 3), (Noise::Chirp, 1)] {
            let all = &library[noise as usize][0];
            let loud: Vec<bool> = all
                .chunks(RATE as usize / 100)
                .map(|part| part.iter().any(|s| s.abs() > 0.015))
                .collect();
            let starts = loud.windows(2).filter(|w| !w[0] && w[1]).count();
            assert_eq!(starts + usize::from(loud[0]), count);
            let peak = |all: &[f32]| all.iter().fold(0.0_f32, |a, s| a.max(s.abs()));
            assert!(peak(all) <= peak(&library[Noise::Beep as usize][0]) + 0.001);
            assert_eq!((all[0], all[all.len() - 1]), (0.0, 0.0));
        }
    }

    #[test]
    fn every_recording_plays_and_is_accounted_for() {
        let sources = include_str!("../assets/sounds/SOURCES.md");
        for (noise, files) in Noise::ALL.iter().zip(RECORDINGS) {
            let made = [Noise::Beep, Noise::SmokeAlarm, Noise::Chirp].contains(noise);
            assert_eq!(files.is_empty(), made);
            for (name, ogg) in *files {
                let all = decode(ogg).unwrap_or_else(|e| panic!("{name}: {e:#}"));
                let secs = all.len() as f32 / RATE as f32;
                // Each yell is over by the time that the next may come.
                let most = match noise {
                    Noise::Hit => YELLING.as_secs_f32(),
                    // As long as the flames.
                    Noise::Burn => 6.5,
                    _ => 4.0,
                };
                assert!((0.05..most).contains(&secs), "{name} takes {secs} s");
                let peak = all.iter().fold(0.0_f32, |a, s| a.max(s.abs()));
                assert!((0.02..CEILING).contains(&peak), "{name} peaks at {peak}");
                if *noise != Noise::LiftMotor {
                    let ends = [all[0], all[all.len() - 1]];
                    assert!(ends.iter().all(|s| s.abs() < 0.02), "{name}: {ends:?}");
                }
                assert!(sources.contains(&format!("`{name}.ogg`")), "{name}");
            }
        }
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/sounds");
        let there = std::fs::read_dir(dir).unwrap().count();
        let used: usize = RECORDINGS.iter().map(|files| files.len()).sum();
        assert_eq!(
            there,
            used + LOOPS.len() + RADIO.len() + 1,
            "a file nothing plays"
        );
    }

    #[test]
    fn the_background_has_no_seam() {
        for background in [Background::Indoors, Background::Porch, Background::Servers] {
            unroll(background);
        }
        let sources = include_str!("../assets/sounds/SOURCES.md");
        warm_up();
        let parts = LOOPS.iter().map(|part| (part.name, part.loud));
        let radio = RADIO.iter().map(|(name, _, loud)| (*name, *loud));
        let samples = UNROLLED.iter().chain(&RECEIVED);
        for ((name, loud), samples) in parts.chain(radio).zip(samples) {
            let all = samples.get().unwrap();
            assert!(sources.contains(&format!("`{name}.ogg`")), "{name}");
            let steps = |from: &[i16]| -> Vec<u32> {
                let pairs = from.windows(2);
                pairs
                    .map(|w| i32::from(w[1]).abs_diff(w[0].into()))
                    .collect()
            };
            let mut usual = steps(all);
            usual.sort_unstable();
            let seam = steps(&[all[all.len() - 1], all[0]])[0];
            let most = usual[usual.len() * 99 / 100];
            assert!(seam <= most, "{name} jumps by {seam}, and else by {most}");
            // Far below what you do yourself.
            let peak = all.iter().map(|s| s.unsigned_abs()).max().unwrap();
            let peak = f32::from(peak) / f32::from(i16::MAX) * loud;
            assert!((0.005..0.06).contains(&peak), "{name} peaks at {peak}");
        }
    }

    const T: bool = true;
    const F: bool = false;

    #[test]
    fn at_night_the_birds_are_asleep() {
        let of = |background: Background| -> Vec<&str> {
            let parts = LOOPS.iter().filter(|part| background.has(part));
            parts.map(|part| part.name).collect()
        };
        assert_eq!(of(Background::Night), ["leaves"]);
        let porch = of(Background::Porch);
        assert!(porch.contains(&"leaves") && porch.len() > 1);
    }

    #[test]
    fn the_background_comes_and_goes_softly() {
        unroll(Background::Indoors);
        unroll(Background::Porch);
        unroll(Background::Servers);
        let mut mixer = flat(0.1);
        let running = |mixer: &Mixer| mixer.drones.map(|drone| drone.runs());
        assert!(!mixer.busy());
        mixer.take(Order::Surround(Some(Background::Indoors), 1.0));
        assert!(mixer.busy());
        assert_eq!(mixer.next(), 0.0);
        take(&mut mixer, second() + 100);
        assert_eq!(running(&mixer), [T, T, F, F, F, F, F]);
        assert_eq!(mixer.drones[0].risen, 1.0);

        // Out on the porch the rest is hushed, but this only changes.
        mixer.play(Noise::Hop, 1.0);
        mixer.take(Order::Hush);
        mixer.take(Order::Surround(Some(Background::Porch), 1.0));
        take(&mut mixer, second() / 2);
        assert_eq!(running(&mixer), [T, T, T, T, T, F, F]);
        let half = mixer.drones.map(|drone| (drone.risen * 10.0).round());
        assert_eq!(half, [5.0, 5.0, 5.0, 5.0, 5.0, 0.0, 0.0]);
        take(&mut mixer, second() / 2 + 100);
        assert_eq!(running(&mixer), [F, F, T, T, T, F, F]);
        mixer.take(Order::Surround(Some(Background::Servers), 1.0));
        take(&mut mixer, second() + 100);
        assert_eq!(running(&mixer), [F, F, F, F, F, T, T]);

        mixer.take(Order::Surround(None, 1.0));
        take(&mut mixer, second() + 100);
        assert!(!mixer.busy());
        assert!(mixer.drones.iter().all(|drone| drone.at == 0));
    }

    /// It clears as you turn it, without a click, and ends.
    #[test]
    fn the_radio_glides() {
        warm_up();
        let mut mixer = flat(0.1);
        mixer.take(Order::Tune(Some(0.0)));
        assert!(mixer.busy());
        assert_eq!(mixer.next(), 0.0);
        for (clear, wanted) in [
            (0.0, [1.0, 0.0]),
            (1.0, [1.0 - CLEARS, 1.0]),
            (0.5, [0.575, 0.5]),
        ] {
            mixer.take(Order::Tune(Some(clear)));
            let mut before = mixer.radio.now;
            for _ in 0..second() / 2 {
                mixer.next();
                let now = mixer.radio.now;
                assert!(now.iter().zip(before).all(|(a, b)| (a - b).abs() < 0.001));
                before = now;
            }
            let close = |(a, b): (&f32, f32)| (a - b).abs() < 0.001;
            assert!(before.iter().zip(wanted).all(close), "{before:?}");
        }
        // A new server starts it softly, and locking ends it at once.
        mixer.cut();
        assert!(mixer.busy());
        assert_eq!(mixer.next(), 0.0);
        take(&mut mixer, second());
        mixer.take(Order::Tune(None));
        take(&mut mixer, (HUSH * RATE as f32) as usize + 10);
        assert!(!mixer.busy());
        assert_eq!(mixer.next(), 0.0);
    }

    #[test]
    fn a_tape_has_the_radio() {
        let sounds = Sounds::new(false, true, None).unwrap();
        sounds.tune(Some(0.3));
        let mut tape = Soundtrack::new(sounds.record());
        let mut heard = || {
            let bytes = tape.play(Instant::now(), second());
            bytes.iter().any(|b| *b != 0)
        };
        assert!(heard());
        sounds.tune(None);
        heard();
        assert!(!heard());
    }

    /// Or the stream would never rest.
    #[test]
    fn it_rests_without_a_background() {
        let mut mixer = flat(0.1);
        let mut out = [0; 200];
        mixer.take(Order::Surround(Some(Background::Indoors), 0.001));
        mixer.heard = mixer.asked - REST;
        mixer.fill(&mut out);
        assert_eq!(mixer.heard, mixer.asked);
        unroll(Background::Indoors);
        mixer.take(Order::Surround(None, 0.001));
        mixer.fill(&mut out);
        let heard = mixer.heard;
        mixer.fill(&mut out);
        assert!(!mixer.busy() && mixer.heard == heard);
    }

    #[test]
    fn the_background_outlives_the_server() {
        let (own, _notes) = mpsc::sync_channel(QUEUE);
        let mut player = Player {
            mixer: Arc::new(Mutex::new(flat(0.1))),
            line: Line::Closed(Instant::now() + RETRY),
            early: Vec::new(),
            own,
            said: true,
        };
        player.take(
            Order::Surround(Some(Background::Porch), 1.0),
            Instant::now(),
        );
        player.give_up("a test");
        assert!(lock(&player.mixer).busy());
    }

    /// What goes while there is no server is not heard once there is one again.
    #[test]
    fn a_background_that_went_meanwhile_stays_away() {
        unroll(Background::Indoors);
        unroll(Background::Porch);
        let indoors = Order::Surround(Some(Background::Indoors), 0.1);
        for (then, wanted) in [
            (None, [F; 7]),
            (Some(Background::Porch), [F, F, T, T, T, F, F]),
            (Some(Background::Indoors), [T, T, F, F, F, F, F]),
            (Some(Background::Servers), [F, F, F, F, F, T, T]),
        ] {
            let mut mixer = flat(0.1);
            mixer.take(indoors);
            take(&mut mixer, second() / 2);
            mixer.cut();
            mixer.take(Order::Surround(then, 0.1));
            assert_eq!(mixer.drones.map(|drone| drone.runs()), wanted);
            // Softly, and not from the middle.
            assert_eq!(mixer.next(), 0.0);
        }
    }

    /// Read here one after the other, as it happens when you start. It has a process
    /// of its own, as others may have read them already.
    #[test]
    #[ignore = "what the next one runs"]
    fn reads_the_chords_first() {
        let mut mixer = flat(0.1);
        mixer.take(Order::Surround(Some(Background::Indoors), 0.1));
        for (part, samples) in LOOPS.iter().zip(&UNROLLED).take(2) {
            take(&mut mixer, 1000);
            assert!(mixer.busy() && mixer.drones.iter().all(|drone| drone.at == 0));
            let all = decode(part.ogg).unwrap();
            samples.set(all.into_iter().map(|_| 1).collect()).unwrap();
        }
        take(&mut mixer, 1000);
        assert_eq!((mixer.drones[0].at, mixer.drones[1].at), (1000, 1000));
    }

    #[test]
    fn the_melody_keeps_time_with_the_chords() {
        let name = "sound::tests::reads_the_chords_first";
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--ignored", name])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && said.contains("1 passed"),
            "{said}"
        );
    }

    #[test]
    fn a_lost_change_of_background_comes_again() {
        let (queue, notes) = mpsc::sync_channel(1);
        let sounds = Sounds {
            queue: Some(queue),
            ..Sounds::new(false, true, None).unwrap()
        };
        sounds.play(Noise::Step);
        sounds.surround(Some(Background::Indoors), 1.0);
        assert_eq!(sounds.background.get(), None);
        notes.recv().unwrap();
        sounds.surround(Some(Background::Indoors), 1.0);
        assert_eq!(sounds.background.get(), Some(Background::Indoors));
        // It is there already.
        notes.recv().unwrap();
        sounds.surround(Some(Background::Indoors), 1.0);
        assert!(notes.try_recv().is_err());
    }

    #[test]
    fn a_tape_has_the_background_from_its_start() {
        let sounds = Sounds::new(false, true, None).unwrap();
        sounds.surround(Some(Background::Indoors), 1.0);
        let mut tape = Soundtrack::new(sounds.record());
        let mut heard = |seconds| {
            let bytes = tape.play(Instant::now(), second() * seconds);
            bytes.iter().any(|b| *b != 0)
        };
        assert!(heard(1));
        sounds.surround(None, 0.5);
        heard(1);
        assert!(!heard(1));

        let sounds = Sounds {
            silent: true,
            ..Sounds::new(false, true, None).unwrap()
        };
        sounds.surround(Some(Background::Indoors), 1.0);
        assert_eq!(sounds.background.get(), None);
    }

    #[test]
    fn farther_is_quieter() {
        for (distance, want) in [(0.0, 1.0), (1.5, 1.0), (4.0, 0.5), (8.0, 0.25)] {
            let got = loudness(distance);
            assert!((got - want).abs() < 0.001, "{got} at {distance} m");
        }
        let all: Vec<f32> = (0..200).map(|i| loudness(i as f32 * 0.1)).collect();
        assert!(all.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < 0.05));
    }

    #[test]
    fn sounds_add_up_and_end() {
        let mut mixer = flat(0.1);
        mixer.play(Noise::Hop, 1.0);
        mixer.play(Noise::Land, 0.5);
        assert!((mixer.next() - 0.15).abs() < 1e-6);
        take(&mut mixer, second());
        assert!(mixer.voices.is_empty());
        assert_eq!(mixer.next(), 0.0);
    }

    #[test]
    fn a_pile_of_them_never_clips() {
        let mut mixer = flat(0.9);
        for noise in Noise::ALL {
            mixer.play(*noise, 1.0);
        }
        assert_eq!(mixer.voices.len(), VOICES);
        assert!(take(&mut mixer, 1000).iter().all(|s| *s <= CEILING + 1e-4));
        // Alone again, it soon gets all of its loudness back.
        mixer.voices.clear();
        take(&mut mixer, second() / 2);
        mixer.library[Noise::Hop as usize] = vec![vec![0.2; 10]];
        mixer.play(Noise::Hop, 1.0);
        assert!((mixer.next() - 0.2).abs() < 1e-6);
    }

    #[test]
    fn the_same_noise_at_once_is_one() {
        let mut mixer = flat(0.1);
        mixer.play(Noise::Card, 1.0);
        mixer.play(Noise::Card, 1.0);
        assert_eq!(mixer.voices.len(), 1);
        take(&mut mixer, second() / 10);
        mixer.play(Noise::Card, 1.0);
        assert_eq!(mixer.voices.len(), 2);
    }

    #[test]
    fn no_recording_twice_in_a_row() {
        let mut mixer = flat(0.1);
        let all: Vec<_> = (0..200).map(|_| mixer.choose(Noise::Step)).collect();
        assert!(all.windows(2).all(|w| w[0] != w[1]));
        assert!((0..3).all(|which| all.contains(&Some(which))));
    }

    /// How many of so many throws hit somebody, this long after one another.
    fn hits(yells: &mut Yells, throws: u32, apart: Duration) -> Vec<Option<usize>> {
        let start = Instant::now();
        (0..throws).map(|i| yells.hit(start + apart * i)).collect()
    }

    #[test]
    fn as_many_are_hit_as_you_choose() {
        let long = Duration::from_secs(60);
        for (chosen, wanted) in [
            (Some(100), 1000..=1000),
            (Some(0), 0..=0),
            (Some(60), 550..=650),
            (None, 160..=240),
        ] {
            let mut yells = Yells::new(chosen, true);
            yells.chance = chosen.unwrap_or(HITS);
            let all = hits(&mut yells, 1000, long);
            let count = all.iter().flatten().count();
            assert!(wanted.contains(&count), "{count} at {chosen:?}");
        }
        let all = hits(&mut Yells::new(None, true), 1000, long);
        assert_eq!(all.iter().flatten().count(), 0);
        let same = || hits(&mut Yells::new(Some(50), true), 100, long);
        assert_eq!(same(), same());
    }

    #[test]
    fn nobody_yells_over_another_or_repeats_them() {
        let second = Duration::from_secs(1);
        let gaps = |yells: &mut Yells| {
            let all = hits(yells, 2000, second);
            let lines: Vec<_> = all.iter().flatten().collect();
            assert!(lines.windows(2).all(|w| w[0] != w[1]));
            let count = RECORDINGS[Noise::Hit as usize].len();
            assert!((0..count).all(|which| lines.contains(&&which)));
            let at: Vec<_> = (0..all.len()).filter(|i| all[*i].is_some()).collect();
            at.windows(2).map(|w| w[1] - w[0]).min().unwrap()
        };
        assert_eq!(gaps(&mut Yells::new(Some(100), true)), 6);
        let mut usual = Yells::new(None, true);
        usual.chance = 100;
        assert_eq!(gaps(&mut usual), 20);
    }

    #[test]
    fn things_that_fly_out_at_once_sound_like_one() {
        let (throw, hit) = (Order::Play(Noise::Throw, 0.5), Order::Hit(1, 0.25));
        for orders in [[throw, hit, throw], [hit, throw, throw]] {
            let mut mixer = flat(0.1);
            orders.into_iter().for_each(|order| mixer.take(order));
            let all: Vec<_> = mixer.voices.iter().map(|v| (v.noise, v.which)).collect();
            assert_eq!(all, [(Noise::Hit, 1)]);
        }
        // A moment later it is another one.
        let mut mixer = flat(0.1);
        mixer.take(throw);
        take(&mut mixer, second() / 10);
        mixer.take(hit);
        assert_eq!(mixer.voices.len(), 2);
    }

    #[test]
    fn locking_stops_a_yell_that_is_still_to_come() {
        let mut mixer = Mixer::new(library());
        mixer.take(Order::Hit(0, 1.0));
        // The whoosh is over, and nothing has landed.
        take(&mut mixer, second());
        assert_eq!(mixer.voices.len(), 1);
        mixer.take(Order::Hush);
        assert!(take(&mut mixer, second() * 5).iter().all(|s| *s == 0.0));
        assert!(mixer.voices.is_empty());
    }

    #[test]
    fn pam_never_repeats_herself_and_a_tape_has_what_you_heard() {
        let (queue, notes) = mpsc::sync_channel(QUEUE);
        let sounds = Sounds {
            queue: Some(queue),
            ..Sounds::new(false, true, None).unwrap()
        };
        let Recorded(tape) = sounds.record();
        let _around = tape.recv().unwrap();
        let mut said = Vec::new();
        for _ in 0..100 {
            sounds.say(Noise::Pam);
            // Something else in between does not count.
            sounds.say(Noise::Hm);
            for noise in [Noise::Pam, Noise::Hm] {
                let Message::Order(Order::Say(what, heard), _) = notes.recv().unwrap() else {
                    panic!("she said nothing");
                };
                assert_eq!(what, noise);
                let taped = tape.recv().unwrap().0;
                assert!(
                    matches!(taped, Order::Say(what, which) if (what, which) == (noise, heard))
                );
                if noise == Noise::Pam {
                    said.push(heard);
                }
            }
        }
        assert!(said.windows(2).all(|w| w[0] != w[1]));
        assert!((0..RECORDINGS[Noise::Pam as usize].len()).all(|which| said.contains(&which)));
        // Out on the porch she says nothing.
        sounds.hush();
        sounds.say(Noise::Pam);
        assert!(matches!(
            notes.recv().unwrap(),
            Message::Order(Order::Hush, _)
        ));
        assert!(notes.try_recv().is_err());
    }

    #[test]
    fn pam_does_not_talk_over_herself() {
        let mut mixer = Mixer::new(library());
        mixer.take(Order::Say(Noise::Pam, 4));
        take(&mut mixer, second() / 2);
        mixer.take(Order::Say(Noise::Pam, 2));
        let all: Vec<_> = mixer.voices.iter().map(|v| (v.noise, v.which)).collect();
        assert_eq!(all, [(Noise::Pam, 4)], "she is not done yet");
        mixer.take(Order::Say(Noise::OhDear, 0));
        take(&mut mixer, second() / 10);
        let all: Vec<_> = mixer.voices.iter().map(|v| v.noise).collect();
        assert_eq!(all, [Noise::OhDear], "you were faster");
        take(&mut mixer, second());
        mixer.take(Order::Say(Noise::Pam, 2));
        assert_eq!(mixer.voices.len(), 1);
    }

    /// The pen or the stamp is heard first.
    #[test]
    fn pam_lets_the_pen_and_the_stamp_finish() {
        let library = library();
        for noise in [Noise::Pam, Noise::Hm] {
            for all in &library[noise as usize] {
                let begins = all.iter().position(|s| s.abs() > 0.01).unwrap();
                assert!(begins >= second() * 3 / 10, "{noise:?} begins at {begins}");
            }
        }
        assert!(library[Noise::Pen as usize][0].len() < second() * 3 / 10);
    }

    #[test]
    fn a_tape_has_the_yell_that_you_heard() {
        let (queue, notes) = mpsc::sync_channel(QUEUE);
        let sounds = Sounds {
            queue: Some(queue),
            yells: RefCell::new(Yells::new(Some(100), true)),
            ..Sounds::new(false, true, None).unwrap()
        };
        let Recorded(tape) = sounds.record();
        let _around = tape.recv().unwrap();
        sounds.throw(8.0);
        let Message::Order(Order::Hit(heard, loud), _) = notes.recv().unwrap() else {
            panic!("nobody was hit");
        };
        assert_eq!(loud, loudness(8.0));
        assert!(matches!(tape.recv().unwrap().0, Order::Hit(which, _) if which == heard));
        // Out on the porch nobody is.
        sounds.hush();
        *sounds.yells.borrow_mut() = Yells::new(Some(100), true);
        sounds.throw(0.0);
        assert!(matches!(
            notes.recv().unwrap(),
            Message::Order(Order::Hush, _)
        ));
        assert!(notes.try_recv().is_err());
    }

    #[test]
    fn a_loop_goes_on_and_starts_and_ends_softly() {
        let mut mixer = flat(0.5);
        mixer.start(Noise::LiftMotor);
        mixer.start(Noise::LiftMotor);
        assert_eq!(mixer.voices.len(), 1);
        let mut all = take(&mut mixer, second() * 5 / 2);
        assert_eq!(all[all.len() - 1], 0.5);
        mixer.stop(Some(Noise::LiftMotor), FADE);
        all.extend(take(&mut mixer, second() / 2));
        assert!(mixer.voices.is_empty());
        assert_eq!((all[0], all[all.len() - 1]), (0.0, 0.0));
        assert!(all.windows(2).all(|w| (w[1] - w[0]).abs() < 0.001));
    }

    #[test]
    fn hushing_ends_everything_without_a_click() {
        let mut mixer = flat(0.2);
        mixer.start(Noise::LiftMotor);
        mixer.play(Noise::Throw, 1.0);
        take(&mut mixer, second() / 2);
        mixer.take(Order::Hush);
        // The door may still be heard.
        mixer.play(Noise::KeyIn, 1.0);
        let all = take(&mut mixer, second() / 10);
        assert!(all.windows(2).all(|w| (w[1] - w[0]).abs() < 0.001));
        assert_eq!(mixer.voices.len(), 1);
    }

    #[test]
    fn the_server_always_gets_what_it_asks_for() {
        let mut mixer = flat(0.5);
        let mut out = [7; 101];
        assert_eq!(mixer.fill(&mut out), 101);
        assert_eq!(out, [0; 101]);
        mixer.play(Noise::Hop, 1.0);
        assert_eq!(mixer.fill(&mut out), 101);
        assert_eq!(i16::from_le_bytes([out[0], out[1]]), i16::MAX / 2);
    }

    #[test]
    fn a_full_queue_never_holds_up_the_world() {
        let (queue, _notes) = mpsc::sync_channel(QUEUE);
        let sounds = Sounds {
            queue: Some(queue),
            ..Sounds::new(false, true, None).unwrap()
        };
        let start = Instant::now();
        for _ in 0..QUEUE * 4 {
            sounds.play(Noise::Step);
        }
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_tape_hears_what_came_while_it_ran() {
        let sounds = Sounds::new(false, true, None).unwrap();
        sounds.play(Noise::Hop);
        let mut tape = Soundtrack::new(sounds.record());
        let start = Instant::now();
        sounds.play(Noise::Land);
        sounds.stop_recording();
        sounds.play(Noise::Hop);
        let quiet = |bytes: &[u8]| bytes.iter().all(|b| *b == 0);
        assert!(quiet(&tape.play(start - Duration::from_secs(1), 4800)));
        assert!(!quiet(&tape.play(Instant::now(), 4800)));
        assert_eq!(tape.mixer.voices.len(), 1);

        let sounds = Sounds {
            silent: true,
            ..Sounds::new(false, true, None).unwrap()
        };
        let mut tape = Soundtrack::new(sounds.record());
        sounds.play(Noise::Land);
        assert!(quiet(&tape.play(Instant::now(), 4800)));
    }

    #[test]
    fn what_comes_passes_once() {
        let mut time = 0.0;
        let mut count = 0;
        for _ in 0..100 {
            time += 0.017;
            count += passed(time, 0.017, 0.7) as u32;
        }
        assert_eq!(count, 1);
    }

    /// Not a test: what the next one runs, with a sound server of its own.
    #[test]
    #[ignore = "the world that the next test listens to"]
    fn world_without_a_server() {
        let sounds = Sounds::new(true, true, None).unwrap();
        let end = Instant::now() + PATIENCE + Duration::from_secs(1);
        let mut slowest = Duration::ZERO;
        while Instant::now() < end {
            let start = Instant::now();
            for noise in Noise::ALL {
                sounds.play(*noise);
            }
            slowest = slowest.max(start.elapsed());
            thread::sleep(Duration::from_millis(16));
        }
        assert!(slowest < Duration::from_millis(16), "{slowest:?}");
        // The tests' two, ours, and at most one that waits for an answer.
        let threads = std::fs::read_dir("/proc/self/task").unwrap().count();
        assert!(threads <= 4, "{threads} threads");
    }

    #[test]
    fn a_missing_or_silent_server_holds_nothing_up() {
        let tmp = tempfile::tempdir().unwrap();
        let silent = tmp.path().join("silent");
        let _never_answers = std::os::unix::net::UnixListener::bind(&silent).unwrap();
        let missing = tmp.path().join("missing");
        thread::scope(|scope| {
            for server in [silent, missing] {
                scope.spawn(move || {
                    let name = "sound::tests::world_without_a_server";
                    let output = std::process::Command::new(std::env::current_exe().unwrap())
                        .args(["--exact", "--ignored", name])
                        .env("PULSE_SERVER", format!("unix:{}", server.display()))
                        .output()
                        .unwrap();
                    let said = String::from_utf8_lossy(&output.stdout);
                    assert!(
                        output.status.success() && said.contains("1 passed"),
                        "{said}"
                    );
                });
            }
        });
    }

    /// Needs a sound server, so only when asked for. Better one of your own whose
    /// output goes nowhere, as you would hear this. It says what that costs.
    #[test]
    #[ignore]
    fn a_background_costs_little_and_none_nothing() {
        // In hundredths of a second.
        let used = || -> u64 {
            let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
            let fields: Vec<_> = stat.rsplit(')').next().unwrap().split(' ').collect();
            fields[12].parse::<u64>().unwrap() + fields[13].parse::<u64>().unwrap()
        };
        let slept = || -> u64 {
            let tasks = std::fs::read_dir("/proc/self/task").unwrap();
            let all = tasks.filter_map(|task| {
                let status = std::fs::read_to_string(task.ok()?.path().join("status")).ok()?;
                let line = status.lines().find(|l| l.starts_with("voluntary"))?;
                line.split_whitespace().last()?.parse::<u64>().ok()
            });
            all.sum()
        };
        let sounds = Sounds::new(true, true, None).unwrap();
        let mut woken = Vec::new();
        for background in [
            Some(Background::Indoors),
            None,
            Some(Background::Porch),
            None,
        ] {
            sounds.surround(background, 0.5);
            // Read, and quiet long enough to rest.
            thread::sleep(REST + Duration::from_secs(3));
            let (cpu, wakes) = (used(), slept());
            thread::sleep(Duration::from_secs(8));
            let (cpu, wakes) = ((used() - cpu) as f32 / 8.0, (slept() - wakes) / 8);
            println!("{background:?}: {cpu:.2} % of a core, woken {wakes} times a second");
            woken.push(wakes);
        }
        assert!(woken[0] > 5 && woken[2] > 5, "it does not play");
        assert!(woken[1] <= 1 && woken[3] <= 1, "it does not rest");
    }

    /// Needs a sound server, so only when asked for. You hear nothing.
    #[test]
    #[ignore]
    fn plays_to_the_end() {
        let mixer = Arc::new(Mutex::new(Mixer::new(library())));
        lock(&mixer).play(Noise::Beep, 1.0);
        let stream = connect(mixer.clone(), protocol::ChannelVolume::muted(1)).unwrap();
        thread::sleep(Duration::from_secs(1));
        assert!(lock(&mixer).voices.is_empty(), "it plays");
        ask(stream.cork());
        thread::sleep(Duration::from_millis(300));
        let asked = lock(&mixer).asked;
        thread::sleep(Duration::from_millis(500));
        assert_eq!(lock(&mixer).asked, asked, "it rests");
        lock(&mixer).play(Noise::Hop, 1.0);
        ask(stream.uncork());
        thread::sleep(Duration::from_secs(1));
        assert!(lock(&mixer).voices.is_empty(), "it plays again");
    }
}
