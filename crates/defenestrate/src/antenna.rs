//! The antenna on the roof: turning it, and what comes of pointing it at a network.
//!
//! The sky and the line show what the computer says, never what you asked for. Nothing
//! here waits for an answer (see `tuner.rs`).

use crate::{
    app::{Aimed, App, Subject},
    guard::Entry,
    render::{Contents, antenna as draw},
    sound::Noise,
    ticks,
    tuner::{Deed, Link, News, Radio, Stage, Tuner, Why, Wish},
};
use defenestrate_world::{
    camera::Camera,
    room::Room,
    sky::{self, Aim, Antenna, Heard, Kind, Net, Next, Sky, antenna_hit, in_reach},
};
use smithay::input::keyboard::Keysym;
use std::{
    process::Command,
    time::{Duration, Instant},
};

const KEY_ESC: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const KEY_TAB: u32 = 15;
const KEY_ENTER: u32 = 28;
const KEY_S: u32 = 31;
const KEY_KEYPAD_ENTER: u32 = 96;
const KEY_UP: u32 = 103;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_DOWN: u32 = 108;

/// How often to listen again while you hold it.
const SCANS: Duration = Duration::from_secs(15);
/// How long you may leave a password on the tag without typing.
const KEPT: Duration = Duration::from_secs(60);
/// How long to say what came of it.
const TOLD: Duration = Duration::from_secs(6);
/// How long a line lies there that has snapped.
const SNAPPED: Duration = Duration::from_millis(2500);
/// Seconds for the antenna to swing to the next balloon, to droop, and for the lever.
const SWINGS: f32 = 0.3;
const DROOPS: f32 = 0.7;
const FLIPS: f32 = 0.12;
/// Seconds for the tag to come down the line, or to go up again.
const SLIDES: f32 = 0.3;
/// It squeaks each time it has turned this many degrees, but not again so soon.
const SQUEAKS: f32 = 30.0;
const CATCHES: Duration = Duration::from_millis(600);
/// Below this many degrees there is no sky to point at.
const HORIZON: f32 = 3.0;

#[derive(Default)]
pub struct Mast {
    /// Who can change the network, if this is more than a game to the computer.
    pub tuner: Option<Box<dyn Tuner>>,
    radio: Radio,
    link: Link,
    heard: Vec<Heard>,
    saved: Vec<Net>,
    sky: Sky,
    /// Which way you left it.
    points: Antenna,
    swing: Option<Swing>,
    /// Which way it pointed a moment ago, how far it has turned since it last squeaked, and
    /// when that was.
    pointed: Antenna,
    turned: f32,
    squeaked: Option<Instant>,
    /// You are turning the radio off, and with that goes the network.
    silencing: bool,
    /// How far it droops, and how far the lever is down, from 0 to 1.
    droop: Option<f32>,
    lever: Option<f32>,
    scanned: Option<Instant>,
    /// What you asked for, until we hear what came of it.
    asked: Option<Asked>,
    /// The one that you asked for last and are on, if it has not wanted you to sign in.
    joined: Option<Net>,
    tag: Option<Tag>,
    snapped: Option<(Net, Instant)>,
    /// How long the balloons have bobbed.
    time: f32,
    /// What happened while you were out.
    untold: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Asked {
    Join(Net),
    Leave(Net),
}

struct Swing {
    from: Antenna,
    to: Antenna,
    done: f32,
}

/// The luggage tag that a password is punched into.
struct Tag {
    net: Net,
    entry: Entry,
    /// It came back.
    wrong: bool,
    /// You hold Tab.
    peeks: bool,
    /// It is on its way up, or up there.
    sent: bool,
    /// How far down it is, from 0 to 1.
    down: f32,
}

/// What of the antenna you aim at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Handles,
    Lever,
}

fn towards(from: f32, to: f32, by: f32) -> f32 {
    from + (to - from).clamp(-by, by)
}

/// Where a ray meets the lever, in metres from where it starts.
fn lever_hit(points: Antenna, from: glam::Vec3, way: glam::Vec3) -> Option<f32> {
    let (distance, at) = points.on_box(from, way)?;
    (at.y < 0.0).then_some(distance)
}

impl Mast {
    /// What you hear of it once you are back.
    pub fn untold(&mut self) -> Vec<String> {
        std::mem::take(&mut self.untold)
    }

    /// Where the lever and the antenna rest.
    fn rests(&self) -> f32 {
        if self.radio == Radio::On { 0.0 } else { 1.0 }
    }

    /// Which way it points to look at, which is down if there is nothing to hear.
    fn drawn(&self) -> Antenna {
        let droop = self.droop.unwrap_or(self.rests());
        Antenna {
            el: self.points.el + (sky::DROOP - self.points.el) * droop,
            ..self.points
        }
    }

    fn aim(&self) -> Aim<'_> {
        self.sky.aim(self.points.az, self.points.el)
    }

    fn hear(&mut self) {
        let heard = self.heard.clone();
        self.sky.hear(heard, &self.saved, self.link.net());
    }

    /// A tag that you can type on.
    fn typing(&self) -> Option<&Tag> {
        self.tag.as_ref().filter(|tag| !tag.sent)
    }
}

/// Taking it and letting go.
impl App {
    pub fn holds_antenna(&self) -> bool {
        self.focus.on() == Some(&Subject::Antenna)
    }

    /// What of it you aim at while you walk, and how far away that is.
    pub fn aimed_antenna(&self) -> Option<(f32, Aimed)> {
        let (from, way) = (self.camera.at, self.camera.forward());
        if !self.room.is_roof() || !in_reach(from) {
            return None;
        }
        let drawn = self.mast.drawn();
        if let Some(distance) = lever_hit(drawn, from, way) {
            return Some((distance, Aimed::Antenna(Part::Lever)));
        }
        let distance = antenna_hit(drawn, from, way)?;
        Some((distance, Aimed::Antenna(Part::Handles)))
    }

    pub fn take_antenna(&mut self) {
        let view = self.mast.points.view();
        self.focus.snap(Subject::Antenna, &self.camera, view);
        self.mast.time = 0.0;
        (self.mast.pointed, self.mast.turned) = (self.mast.points, 0.0);
        self.notice = None;
        self.sounds.play(Noise::PickUp);
        if let Some(tuner) = &self.mast.tuner {
            tuner.hold(true);
            tuner.scan();
        }
        self.mast.scanned = Some(ticks::now());
        self.stale = true;
    }

    /// Beside it, on your feet.
    fn beside_antenna(&self) -> Camera {
        let mut camera = self.camera.landed();
        camera.settle(&self.room);
        camera
    }

    /// You let go of the keyboard, and with it of this. It stays as it is, and so does
    /// the network, but nothing is left of a password.
    pub fn leave_antenna(&mut self) {
        if !self.holds_antenna() {
            return;
        }
        self.focus.come_back_to(self.beside_antenna());
        self.mast.swing = None;
        self.mast.tag = None;
        if let Some(tuner) = &self.mast.tuner {
            tuner.hold(false);
        }
        self.sounds.play(Noise::Hang);
    }

    /// The same when you lock or nod off. You find yourself beside it after that.
    pub fn drop_antenna(&mut self) {
        if self.holds_antenna() {
            self.leave_antenna();
            self.camera = self.beside_antenna();
            self.focus.let_go();
        }
    }

    /// You came into this room, which may be the roof.
    pub fn arrive_at_antenna(&mut self, room: &Room) {
        self.mast.sky = Sky::default();
        self.mast.snapped = None;
        self.mast.tag = None;
        if !room.is_roof() {
            return;
        }
        // It did so while nobody looked.
        (self.mast.droop, self.mast.lever) = (None, None);
        if self.mast.radio == Radio::On {
            self.mast.hear();
        }
        if let Some(tuner) = &self.mast.tuner {
            tuner.look();
        }
    }

    /// Wipe a password that somebody else may find. It may be that one is being tried.
    pub fn forget_tag(&mut self) {
        if let Some(tag) = &mut self.mast.tag {
            tag.entry.forget();
            tag.peeks = false;
            self.stale = true;
        }
    }

    /// You let go of Tab, whoever that key was for.
    pub fn cover_tag(&mut self) {
        if let Some(tag) = &mut self.mast.tag {
            tag.peeks = false;
        }
    }

    /// Nobody is to find half a password. This goes by the clock and not by pictures.
    pub fn mind_tag(&mut self) {
        let tag = self.mast.tag.as_ref();
        if tag.is_some_and(|tag| tag.entry.abandoned(KEPT)) {
            self.forget_tag();
        }
    }
}

/// What you do with it.
impl App {
    /// The mouse turned you, and you turn it.
    pub fn turn_antenna(&mut self) {
        if self.focus.gliding() || self.mast.typing().is_some() {
            return;
        }
        self.mast.swing = None;
        self.mast.points = Antenna::held_by(&self.camera);
        self.camera = self.mast.points.view();
        self.stale = true;
    }

    /// Whether the mouse may turn you, as you hold it.
    pub fn antenna_turns(&self) -> bool {
        self.holds_antenna() && !self.focus.gliding() && self.mast.typing().is_none()
    }

    fn swing_antenna(&mut self, which: Next) {
        let heading = self.mast.swing.as_ref().map(|swing| swing.to);
        let from = heading.unwrap_or(self.mast.points);
        let Some(next) = self.mast.sky.next(from.az, from.el, which) else {
            return;
        };
        let to = Antenna {
            az: next.az,
            el: next.el,
        };
        self.mast.swing = Some(Swing {
            from: self.mast.points,
            to,
            done: 0.0,
        });
        self.stale = true;
    }

    pub fn antenna_key(&mut self, code: u32, key: Option<Keysym>, pressed: bool) {
        if self.mast.typing().is_some() {
            return self.tag_key(code, key, pressed);
        }
        if !pressed || self.focus.gliding() && code != KEY_ESC {
            return;
        }
        match code {
            KEY_ESC | KEY_S => self.release(),
            KEY_LEFT => self.swing_antenna(Next::Left),
            KEY_RIGHT => self.swing_antenna(Next::Right),
            KEY_UP => self.swing_antenna(Next::Up),
            KEY_DOWN => self.swing_antenna(Next::Down),
            KEY_ENTER | KEY_KEYPAD_ENTER => self.use_antenna(),
            _ => {}
        }
    }

    fn tag_key(&mut self, code: u32, key: Option<Keysym>, pressed: bool) {
        let Some(tag) = &mut self.mast.tag else {
            return;
        };
        if code == KEY_TAB {
            tag.peeks |= pressed;
        } else if pressed {
            match code {
                KEY_ESC if tag.entry.begun() => tag.entry.forget(),
                KEY_ESC => {
                    self.mast.tag = None;
                    self.sounds.play(Noise::FolderBack);
                }
                KEY_BACKSPACE => tag.entry.pop(),
                KEY_ENTER | KEY_KEYPAD_ENTER => self.send_tag(),
                _ => {
                    if tag.entry.types(key) {
                        tag.wrong = false;
                    }
                }
            }
        }
        self.stale = true;
    }

    fn send_tag(&mut self) {
        let Some(tag) = &mut self.mast.tag else {
            return;
        };
        if tag.entry.count() == 0 {
            return self.notice("Type its password first");
        }
        let Some(secret) = tag.entry.copy() else {
            return self.notice("That is too long for a password");
        };
        (tag.sent, tag.peeks, tag.wrong) = (true, false, false);
        let net = tag.net.clone();
        self.sounds.play(Noise::Button);
        self.join(net, Some(secret));
    }

    fn join(&mut self, net: Net, secret: Option<crate::guard::Secret>) {
        // Whatever is on its way up is for another.
        self.mast.tag.take_if(|tag| !tag.sent || tag.net != net);
        self.mast.snapped = None;
        self.mast.asked = Some(Asked::Join(net.clone()));
        self.notice = None;
        if let Some(tuner) = &self.mast.tuner {
            tuner.ask(Wish::Join(net, secret));
        }
        self.stale = true;
    }

    fn lower_tag(&mut self, net: Net) {
        self.mast.swing = None;
        self.mast.tag = Some(Tag {
            net,
            entry: self.guard.entry(true),
            wrong: false,
            peeks: false,
            sent: false,
            down: 0.0,
        });
        self.notice = None;
        self.sounds.play(Noise::Tag);
        self.stale = true;
    }

    /// Click with its handles in your hands.
    pub fn use_antenna(&mut self) {
        if self.focus.gliding() || self.mast.typing().is_some() {
            return;
        }
        if let Some(swing) = self.mast.swing.take() {
            // You meant the one it swings to, and not what it passes.
            self.mast.points = swing.to;
            self.camera = swing.to.view();
        }
        let (from, way) = (self.camera.at, self.camera.forward());
        if lever_hit(self.mast.points, from, way).is_some() {
            return self.pull_lever();
        }
        if let Some(words) = self.mast.radio.words() {
            return self.notice(words);
        }
        if self.mast.points.el < HORIZON {
            return self.notice("Point it at the sky");
        }
        let (net, known) = match self.mast.aim() {
            Aim::At(balloon) => (balloon.net.clone(), balloon.known),
            Aim::Beside => return self.notice("Point at it, or well away from it"),
            Aim::Empty => return self.disconnect(),
        };
        match &self.mast.link {
            Link::On { net: on, page } if *on == net => {
                if let Some(page) = page.clone() {
                    self.sign_in(&page);
                }
                return;
            }
            Link::Joining(on, _) if *on == net => return,
            _ => {}
        }
        match net.kind {
            _ if known => self.join(net, None),
            Kind::Open => self.join(net, None),
            Kind::Password => self.lower_tag(net),
            Kind::Account => {
                self.notice(
                    "This one wants an account, not just a password. Set it up with nmcli first",
                );
            }
        }
    }

    fn disconnect(&mut self) {
        let Some(net) = self.mast.link.net().cloned() else {
            return;
        };
        self.mast.tag = None;
        self.mast.asked = Some(Asked::Leave(net));
        if let Some(tuner) = &self.mast.tuner {
            tuner.ask(Wish::Leave);
        }
    }

    /// Open the page that a network wants to see you on, in your browser.
    fn sign_in(&mut self, page: &str) {
        if !(page.starts_with("http://") || page.starts_with("https://")) {
            tracing::warn!("that is no page to sign in on");
            return self.notice("It did not say where to sign in");
        }
        let opener = self.opener.clone();
        let Some((program, args)) = opener.split_first() else {
            return;
        };
        let mut command = Command::new(program);
        command.args(args).arg(page);
        if self.launch(command).is_some() {
            self.notice("Your browser opens, and comes to your bag");
        }
    }

    pub fn pull_lever(&mut self) {
        let on = match self.mast.radio {
            Radio::On => false,
            Radio::Off => true,
            other => {
                self.sounds.play(Noise::Rattle);
                return self.notice(other.words().unwrap_or_default());
            }
        };
        self.sounds.play(Noise::Lever);
        self.mast.silencing = !on;
        if let Some(tuner) = &self.mast.tuner {
            tuner.ask(Wish::Radio(on));
        }
        self.stale = true;
    }
}

/// What comes of it.
impl App {
    /// Say so now, or once you are back inside.
    fn tell_of_sky(&mut self, words: String) {
        if self.outside() {
            self.mast.untold.push(words);
        } else {
            self.notice_for(words, TOLD);
        }
    }

    pub fn sky_news(&mut self, news: News) {
        let up_here = self.room.is_roof();
        match news {
            News::Radio(radio) => {
                self.mast.silencing = false;
                if std::mem::replace(&mut self.mast.radio, radio) == radio {
                    return;
                }
                if radio != Radio::On {
                    self.mast.sky.clear();
                    self.mast.heard.clear();
                    // That ends whatever was under way.
                    (self.mast.tag, self.mast.asked) = (None, None);
                }
            }
            News::Heard(heard, saved) => {
                (self.mast.heard, self.mast.saved) = (heard, saved);
                if up_here && self.mast.radio == Radio::On {
                    self.mast.hear();
                }
            }
            News::Link(link) => self.linked(link),
            News::Failed(net, why) => self.failed(net, why),
            News::Unsaved(net) => {
                let name = net.name();
                self.tell_of_sky(format!("You are on “{name}”, but it could not be saved"));
            }
            News::Refused(deed, why) => {
                match deed {
                    Deed::Radio => self.mast.silencing = false,
                    Deed::Leave => {
                        self.mast
                            .asked
                            .take_if(|asked| matches!(asked, Asked::Leave(_)));
                    }
                }
                self.sounds.play(Noise::Fizz);
                self.tell_of_sky(match why {
                    Why::NotAllowed => "You were not allowed to change that".into(),
                    _ => "The radio would not do that. The log says why".into(),
                });
            }
        }
        self.stale = true;
    }

    fn linked(&mut self, link: Link) {
        let before = std::mem::replace(&mut self.mast.link, link);
        if self.room.is_roof() && self.mast.radio == Radio::On {
            // The one you are on shows however weak it is.
            self.mast.hear();
        }
        match (&self.mast.link, &self.mast.asked) {
            (Link::On { net, page }, Some(Asked::Join(asked))) if net == asked => {
                let name = net.name();
                let words = match page {
                    Some(_) => format!("“{name}” wants you to sign in"),
                    None => format!("You are on “{name}”"),
                };
                // You may be typing for another by now.
                self.mast.tag.take_if(|tag| tag.net == *net);
                self.mast.asked = None;
                self.mast.joined = page.is_none().then(|| net.clone());
                self.sounds.play(Noise::Online);
                self.tell_of_sky(words);
            }
            // That shows only once it has been on for a moment.
            (Link::On { net, page: Some(_) }, None) if self.mast.joined.as_ref() == Some(net) => {
                let words = format!("“{}” wants you to sign in", net.name());
                self.mast.joined = None;
                self.tell_of_sky(words);
            }
            (Link::None, Some(Asked::Leave(net))) if before != Link::None => {
                let words = format!("Disconnected from “{}”", net.name());
                self.mast.asked = None;
                self.sounds.play(Noise::Offline);
                self.tell_of_sky(words);
            }
            // Nobody asked for that. It may be that the computer tries again at once. Elsewhere
            // there is no line to see.
            (Link::None | Link::Joining(..), None)
                if self.room.is_roof() && self.mast.radio == Radio::On =>
            {
                if let Link::On { net, .. } = before
                    && !self.mast.silencing
                {
                    self.mast.snapped = Some((net, ticks::now()));
                    self.sounds.play(Noise::Snap);
                }
            }
            _ => {}
        }
    }

    fn failed(&mut self, net: Net, why: Why) {
        if self.mast.asked != Some(Asked::Join(net.clone())) {
            // You have thought of something else since.
            return;
        }
        self.mast.asked = None;
        let again = self.holds_antenna() && self.mast.typing().is_none();
        if why == Why::Unmoved && again {
            // It may be the password. What you typed is still there.
            self.mast.snapped = Some((net.clone(), ticks::now()));
            self.sounds.play(Noise::Snap);
            match &mut self.mast.tag {
                Some(tag) if tag.net == net => tag.sent = false,
                _ => self.lower_tag(net.clone()),
            }
            return self.tell_of_sky(why.words(&net.name()));
        }
        if let Why::TooShort(_) = why {
            // You may type on.
            let tag = self.mast.tag.as_mut().filter(|tag| tag.net == net);
            let _ = tag.map(|tag| tag.sent = false);
            return self.tell_of_sky(why.words(&net.name()));
        }
        self.mast.snapped = Some((net.clone(), ticks::now()));
        self.sounds.play(Noise::Snap);
        let busy = self.mast.typing().is_some_and(|tag| tag.net != net);
        if why == Why::WrongPassword && self.holds_antenna() && !busy {
            let sent = |tag: &Tag| tag.sent && tag.net == net;
            if !self.mast.tag.as_ref().is_some_and(sent) {
                // Yours, but it has another password by now.
                self.lower_tag(net);
            }
            if let Some(tag) = &mut self.mast.tag {
                (tag.sent, tag.wrong) = (false, true);
            }
            self.sounds.play(Noise::Stamp);
            return;
        }
        self.mast.tag.take_if(|tag| tag.net == net);
        self.tell_of_sky(why.words(&net.name()));
    }
}

/// How it looks.
impl App {
    /// Move on by `dt` seconds.
    pub fn work_antenna(&mut self, dt: f32) {
        if !self.room.is_roof() {
            return;
        }
        let held = self.holds_antenna();
        let gliding = self.focus.gliding();
        let mast = &mut self.mast;
        let rests = mast.rests();
        let droop = mast.droop.unwrap_or(rests);
        mast.droop = Some(towards(droop, rests, dt / DROOPS));
        let lever = mast.lever.unwrap_or(rests);
        mast.lever = Some(towards(lever, rests, dt / FLIPS));
        mast.snapped
            .take_if(|(_, since)| ticks::since(*since) >= SNAPPED);
        if held && !gliding {
            if let Some(swing) = &mut mast.swing {
                swing.done = (swing.done + dt / SWINGS).min(1.0);
                mast.points = swing.from.towards(swing.to, swing.done);
                if swing.done >= 1.0 {
                    mast.swing = None;
                }
            }
            self.camera = mast.points.view();
        }
        let by = mast.points.apart(mast.pointed);
        mast.pointed = mast.points;
        mast.turned += by;
        let soon = |last| ticks::since(last) < CATCHES;
        if held && by > 0.0 && mast.turned >= SQUEAKS && !mast.squeaked.is_some_and(soon) {
            (mast.turned, mast.squeaked) = (0.0, Some(ticks::now()));
            self.sounds.play(Noise::Squeak);
        }
        if let Some(tag) = &mut mast.tag {
            let to = if tag.sent { 0.0 } else { 1.0 };
            tag.down = towards(tag.down, to, dt / SLIDES);
        }
        let looks_at = match mast.sky.aim(mast.points.az, mast.points.el) {
            Aim::At(balloon) if held => Some(balloon.net.clone()),
            _ => None,
        };
        mast.sky.advance(dt, held, looks_at.as_ref());
        if held || matches!(mast.link, Link::Joining(..)) {
            mast.time += dt;
        }
        if held
            && mast.radio == Radio::On
            && mast.scanned.is_none_or(|last| ticks::since(last) >= SCANS)
            && let Some(tuner) = &mast.tuner
        {
            tuner.scan();
            mast.scanned = Some(ticks::now());
        }
    }

    /// See to it that the radio plays while you hold it, and is clear where you point at a
    /// balloon. This goes by the clock and not by pictures, like the background.
    pub fn listen_to_sky(&mut self) {
        let mast = &self.mast;
        let on = mast.radio == Radio::On && self.attended() && !self.outside();
        let plays = on && self.holds_antenna() && !self.fading();
        let clear = || mast.sky.clearness(mast.points.az, mast.points.el);
        self.sounds.tune(plays.then(clear));
    }

    /// Whether anything of it moves.
    pub fn antenna_moving(&self) -> bool {
        let mast = &self.mast;
        let rests = Some(mast.rests());
        self.room.is_roof()
            && (self.holds_antenna()
                || mast.sky.moving()
                || mast.droop != rests
                || mast.lever != rests
                || mast.snapped.is_some()
                || matches!(mast.link, Link::Joining(..)))
    }

    /// What a click would do.
    pub fn antenna_hint(&self, aimed: &Option<Aimed>) -> Option<String> {
        let lever = || match self.mast.radio {
            Radio::On => "Click to turn the radio off".to_owned(),
            Radio::Off => "Click to turn the radio on".into(),
            other => other.words().unwrap_or_default().into(),
        };
        match aimed {
            Some(Aimed::Antenna(Part::Lever)) => return Some(lever()),
            Some(Aimed::Antenna(Part::Handles)) => return Some("Click to take the antenna".into()),
            _ if !self.holds_antenna() || self.focus.gliding() => return None,
            _ => {}
        }
        if self.mast.typing().is_some() {
            // It says itself what it is for.
            return None;
        }
        let (from, way) = (self.camera.at, self.camera.forward());
        if lever_hit(self.mast.points, from, way).is_some() {
            return Some(lever());
        }
        if let Some(words) = self.mast.radio.words() {
            return Some(words.into());
        }
        if self.mast.points.el < HORIZON {
            return None;
        }
        let on = self.mast.link.net().map(Net::name);
        let balloon = match self.mast.aim() {
            Aim::At(balloon) => balloon,
            Aim::Beside => return None,
            Aim::Empty => {
                return Some(match on {
                    Some(name) => format!("Click to disconnect from “{name}”"),
                    None => "Empty sky".into(),
                });
            }
        };
        let name = balloon.net.name();
        Some(match &self.mast.link {
            Link::On { net, page } if *net == balloon.net => match page {
                Some(_) => "Click again to sign in".into(),
                None => format!("You are on “{name}”"),
            },
            Link::Joining(net, stage) if *net == balloon.net => match stage {
                Stage::Knocking => format!("Connecting to “{name}”"),
                Stage::Waiting => "Waiting for an address".into(),
            },
            _ => match balloon.net.kind {
                Kind::Password if !balloon.known => {
                    format!("“{name}” wants a password. Click to type it")
                }
                Kind::Account if !balloon.known => format!("“{name}” wants an account"),
                _ => format!("Click to connect to “{name}”"),
            },
        })
    }

    /// The antenna and its sky. A `photo` and a tape show no names: those around you say
    /// where you live.
    pub fn antenna_contents(&self, contents: &mut Contents, aimed: &Option<Aimed>, photo: bool) {
        if !self.room.is_roof() {
            return;
        }
        let mast = &self.mast;
        let light = contents.light;
        let held = self.holds_antenna();
        let rests = mast.rests();
        let drawn = mast.drawn();
        let at = match mast.aim() {
            Aim::At(balloon) if held && mast.radio == Radio::On => Some(&balloon.net),
            _ => None,
        };
        let view = draw::View {
            eye: self.camera.at,
            light,
            time: if held { mast.time } else { 0.0 },
            blank: photo || self.filming(),
        };
        for balloon in &mast.sky.balloons {
            let state = draw::State {
                aimed: at == Some(&balloon.net),
                on: matches!(&mast.link, Link::On { net, .. } if *net == balloon.net),
                page: matches!(&mast.link, Link::On { net, page: Some(_) } if *net == balloon.net),
            };
            draw::balloon(contents, &view, balloon, state);
        }
        let line = match &mast.link {
            Link::On { net, .. } => Some((net, draw::Line::Steady)),
            Link::Joining(net, _) => Some((net, draw::Line::Dashes(mast.time))),
            Link::None => None,
        };
        // It lies there for a moment before there is a new one.
        let line = line.filter(|(net, _)| mast.snapped.as_ref().is_none_or(|one| one.0 != **net));
        let snapped = mast.snapped.as_ref().map(|(net, since)| {
            let t = ticks::since(*since).as_secs_f32() / SNAPPED.as_secs_f32();
            (net, draw::Line::Snapped(t))
        });
        for (net, line) in line.into_iter().chain(snapped) {
            if let Some(balloon) = mast.sky.find_net(net) {
                draw::line(&mut contents.shining, &view, drawn.tip(), balloon, line);
            }
        }
        let strength = match mast.aim() {
            Aim::At(balloon) if mast.radio == Radio::On => balloon.strength,
            _ => 0,
        };
        let on_box = draw::Gauge {
            radio: mast.radio,
            lever: mast.lever.unwrap_or(rests),
            strength,
            left_out: if held { mast.sky.left_out } else { 0 },
            aimed: matches!(aimed, Some(Aimed::Antenna(Part::Lever))),
        };
        let taken = matches!(aimed, Some(Aimed::Antenna(Part::Handles)));
        draw::antenna(&mut contents.shining, light, drawn, taken);
        draw::gauge(contents, drawn, &on_box);
    }

    /// The tag in front of you. It is never filmed, nor on a photo.
    pub fn tag_contents(&self, contents: &mut Contents) {
        let Some(tag) = self.mast.tag.as_ref().filter(|tag| tag.down > 0.0) else {
            return;
        };
        if !self.holds_antenna() || self.slip_up() || self.outside() {
            return;
        }
        contents.pointer = None;
        let letters = tag.entry.letters().filter(|_| tag.peeks);
        draw::tag(
            contents,
            self.view_size(),
            &draw::Tag {
                name: tag.net.name(),
                count: tag.entry.count(),
                wrong: tag.wrong,
                down: tag.down,
            },
            letters,
        );
    }

    #[cfg(test)]
    pub fn sky(&self) -> &Sky {
        &self.mast.sky
    }

    #[cfg(test)]
    pub fn antenna_points(&self) -> Antenna {
        self.mast.points
    }

    #[cfg(test)]
    pub fn link(&self) -> &Link {
        &self.mast.link
    }

    /// How many characters are on the tag that you type on, and whether it came back.
    #[cfg(test)]
    pub fn on_tag(&self) -> Option<(usize, bool)> {
        let tag = self.mast.typing()?;
        Some((tag.entry.count(), tag.wrong))
    }
}
