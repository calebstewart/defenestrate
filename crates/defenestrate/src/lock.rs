//! Out on the porch: locked out, or on your way to logging out. Being asleep is
//! no different to the rest of the program: for that see `doze.rs`.
//!
//! While you are there the room is not drawn, and stands still. Only your apps
//! go on. Coming back, you find it as you left it.
//!
//! The lock only pretends. It counts what is typed and never keeps it, and
//! opens for anything. Nothing here protects the computer.

use crate::{
    app::{App, Id},
    doze::{DARK, Slumber},
    home::Rest,
    render::{
        Contents,
        mesh::Colour,
        porch::{self as draw, Porch as View},
    },
    sound::{Noise, passed},
    windows::Spot,
};
use defenestrate_world::{
    camera::{Camera, EYE},
    hop::Hop,
    porch::{
        self, LOCKING, OPENING, PULLING, Pose, RATTLING, TEETH, UNLOCKING, flood, share, swing,
    },
};
use smithay::utils::SERIAL_COUNTER;
use std::{
    f32::consts::PI,
    time::{Duration, Instant},
};

const KEY_ESC: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const KEY_ENTER: u32 = 28;
const KEY_S: u32 = 31;
const KEY_KEYPAD_ENTER: u32 = 96;
const KEY_DOWN: u32 = 108;

/// How long apps get to close before you stay after all.
pub const PATIENCE: Duration = Duration::from_secs(4);
/// Seconds for the porch to appear, and for the light to clear once inside.
const FADE: f32 = 0.25;
const DAZZLE: f32 = 0.3;
/// How long the key twitches when you type.
const TWITCH: f32 = 0.12;
/// When it gets light after the light goes off, and how long that takes.
const DAWN: f32 = 0.5;
const DAY: f32 = 1.0;

#[derive(Default)]
pub struct Porch {
    pub stage: Option<Stage>,
    /// How dark it still is, from 1 to 0.
    dark: f32,
    /// How much light there still is in your eyes once inside, from 1 to 0.
    dazzle: f32,
}

/// Where you find yourself once you are back in.
pub enum Back {
    /// Where you were.
    Here,
    /// Just inside the front door, where you locked it.
    Foyer,
    /// Up from the bed.
    Bedside,
}

pub enum Stage {
    /// You took the key, and it is locking the door behind you. Until it has,
    /// you can go back in without a password.
    Locking {
        time: f32,
    },
    Locked {
        /// How many characters have been typed. What they were is not kept.
        typed: usize,
        /// Seconds since the last.
        since: f32,
    },
    /// The key does not fit.
    Rattling {
        time: f32,
    },
    Unlocking {
        time: f32,
        typed: usize,
    },
    /// The key is locking the door behind you, and you can still turn back.
    Leaving {
        time: f32,
    },
    /// The apps have been asked to close. After that there is no turning back,
    /// but any of them can keep you in.
    Packing {
        asked: Instant,
    },
    /// Nobody is home.
    Gone {
        time: f32,
    },
    /// The door opens, once the key is out of it.
    Returning {
        time: f32,
        /// And how many teeth it has.
        key: Option<(Pose, usize)>,
        saying: Option<String>,
        /// You unlocked it, rather than turned back.
        unlocked: bool,
    },
    /// In bed, in the dark.
    Asleep(Slumber),
}

impl Porch {
    /// Whoever was about to come in is not, and a door that was being locked is.
    /// Nobody logs out any more.
    pub fn shut(&mut self) {
        if let Some(
            Stage::Locking { .. }
            | Stage::Unlocking { .. }
            | Stage::Returning { .. }
            | Stage::Leaving { .. }
            | Stage::Packing { .. },
        ) = self.stage
        {
            self.stage = Some(Stage::Locked {
                typed: 0,
                since: TWITCH,
            });
        }
    }

    /// Whether the next picture will be different, or something may happen.
    pub fn moving(&self) -> bool {
        self.dark > 0.0
            || self.dazzle > 0.0
            || match &self.stage {
                None => false,
                Some(Stage::Locked { since, .. }) => *since < TWITCH,
                Some(Stage::Asleep(slumber)) => slumber.moving(),
                Some(_) => true,
            }
    }
}

/// How many teeth the key has left. It goes blank as it comes out of the lock,
/// ready for your password.
fn blanking(time: f32) -> usize {
    let gone = share(time, LOCKING - 0.25, 0.25);
    ((1.0 - gone) * TEETH as f32).ceil() as usize
}

impl App {
    /// Whether you are out on the porch, or asleep. Then nothing may show or
    /// reach the room or its windows.
    pub fn outside(&self) -> bool {
        self.porch.stage.is_some()
    }

    /// Whether you are out like a light, rather than on the porch.
    pub fn sleeping(&self) -> bool {
        matches!(self.porch.stage, Some(Stage::Asleep(_)))
    }

    /// Whether the apps have been asked to close, so that you must wait.
    pub fn packing(&self) -> bool {
        matches!(
            self.porch.stage,
            Some(Stage::Packing { .. } | Stage::Gone { .. })
        )
    }

    pub fn log_out(&mut self) {
        if !self.outside() {
            self.go_out(Stage::Leaving { time: 0.0 });
        }
    }

    /// The key beside the door. It leaves you a moment to think again.
    pub fn take_key(&mut self) {
        if !self.outside() {
            self.go_out(Stage::Locking { time: 0.0 });
        }
    }

    pub fn go_out(&mut self, stage: Stage) {
        let asleep = matches!(stage, Stage::Asleep(_));
        // Before anything of the porch is there to be filmed or heard.
        self.stop_tape(true);
        self.lower();
        self.sounds.hush();
        self.dismiss_menus();
        self.porch = Porch {
            stage: Some(stage),
            // Your eyes are shut already.
            dark: if asleep { 0.0 } else { 1.0 },
            dazzle: 0.0,
        };
        self.holding = None;
        self.silence();
        self.stale = true;
    }

    pub fn come_in(&mut self, saying: Option<String>, back: Back) {
        let asleep = matches!(self.porch.stage, Some(Stage::Asleep(_)));
        self.porch = Porch {
            stage: None,
            dark: 0.0,
            dazzle: if asleep { 0.0 } else { 1.0 },
        };
        self.sounds.back_inside();
        if !asleep {
            self.sounds.play(Noise::DoorShut);
        }
        if !matches!(back, Back::Here) {
            self.focus.let_go();
            self.hop = Hop::default();
            self.rest = Rest::default();
            match (&self.room.home, back) {
                (Some(home), Back::Bedside) => self.camera = home.beside_bed(),
                (Some(home), _) => self.camera = home.at_front_door(),
                // It went while you were away.
                (None, _) => {
                    self.camera.at.y = EYE;
                    self.camera.settle(&self.room);
                }
            }
        }
        // Keys from before or from out here do not walk you.
        self.held.let_go();
        if let Some(window) = self.focused() {
            let surface = window.toplevel().wl_surface().clone();
            let keyboard = self.keyboard.clone();
            keyboard.set_focus(self, Some(surface), SERIAL_COUNTER.next_serial());
            self.point();
        }
        let mut told: Vec<String> = self.untold().into_iter().collect();
        told.extend(self.displays.news());
        self.trash.look();
        self.check_beeper();
        let words = saying.into_iter().chain(told).collect::<Vec<_>>();
        if !words.is_empty() {
            self.notice(words.join(". "));
        }
        self.stale = true;
    }

    /// A key went down on the porch. Of what it types, only whether it does.
    pub fn porch_key(&mut self, code: u32, types: bool) {
        match &mut self.porch.stage {
            Some(Stage::Locked { typed, since }) => {
                match code {
                    KEY_ENTER | KEY_KEYPAD_ENTER => {
                        let (time, typed) = (0.0, *typed);
                        self.sounds.play(Noise::KeyIn);
                        self.porch.stage = Some(if typed > 0 {
                            Stage::Unlocking { time, typed }
                        } else {
                            Stage::Rattling { time }
                        });
                        return;
                    }
                    KEY_ESC => *typed = 0,
                    KEY_BACKSPACE => *typed = typed.saturating_sub(1),
                    _ if types => *typed += 1,
                    _ => return,
                }
                *since = 0.0;
            }
            // Not S here: a password may start with it.
            Some(Stage::Locking { .. }) if code == KEY_ESC => self.turn_back(),
            // Whoever types will not turn back, and need not wait.
            Some(Stage::Locking { .. }) if types => {
                self.porch.stage = Some(Stage::Locked {
                    typed: 1,
                    since: 0.0,
                });
            }
            Some(Stage::Asleep(slumber)) => slumber.key(code, types),
            // Back is back, in either sense.
            Some(Stage::Leaving { .. }) if matches!(code, KEY_ESC | KEY_S | KEY_DOWN) => {
                self.turn_back();
            }
            _ => {}
        }
    }

    /// The release key was tapped on the porch.
    pub fn porch_release(&mut self) {
        match self.porch.stage {
            Some(Stage::Locking { .. } | Stage::Leaving { .. }) => self.turn_back(),
            // It lets go of the mouse, as when walking.
            _ => self.free_mouse = true,
        }
    }

    fn turn_back(&mut self) {
        let (time, teeth) = match self.porch.stage {
            Some(Stage::Locking { time }) => (time, blanking(time)),
            Some(Stage::Leaving { time }) => (time, TEETH),
            _ => return,
        };
        self.porch.stage = Some(Stage::Returning {
            time: 0.0,
            key: Some((Pose::locking(time), teeth)),
            saying: Some("You stay".into()),
            unlocked: false,
        });
    }

    /// Ask every app to close, and whether it is there at all.
    pub fn ask_to_close(&mut self) {
        for window in &mut self.windows {
            // Dialogs go with their windows.
            if !matches!(window.spot, Spot::Over(_)) {
                window.toplevel().send_close();
                window.thrown = Some(Instant::now());
            }
            window.silent = true;
        }
        for window in &self.windows {
            // This fails if its app has yet to answer the last, also when that
            // was for another of its windows.
            let _ = (window.toplevel().client()).send_ping(SERIAL_COUNTER.next_serial());
        }
    }

    /// Nobody waits for the apps to close any more, because of this window.
    /// With its question, which you would not see in your bag.
    pub fn unask(&mut self, id: Option<Id>) {
        if let Some(id) = id {
            self.hang_up(id);
        }
        for window in &mut self.windows {
            window.thrown = None;
        }
    }

    /// A window, and where it is.
    pub fn named_with_room(&self, id: Id) -> Option<String> {
        self.window(id).map(|window| {
            let place = if window.spot == Spot::Tablet {
                "on your tablet".into()
            } else {
                format!("in {}", crate::files::called(&window.room))
            };
            format!("{} {place}", window.title())
        })
    }

    /// This window will not close, so nobody leaves.
    pub fn stay_for(&mut self, id: Id) {
        self.unask(Some(id));
        let window = self.named_with_room(id);
        let saying = window.map(|window| format!("{window} is not ready to close"));
        self.porch.stage = Some(Stage::Returning {
            time: 0.0,
            key: None,
            saying,
            unlocked: false,
        });
    }

    /// What there is to hear in the next `dt` seconds. How much you typed makes
    /// no difference to it.
    fn hear_lock(&self, dt: f32) {
        let comes: &[(f32, Noise)] = match &self.porch.stage {
            Some(Stage::Locking { .. } | Stage::Leaving { .. }) => {
                &[(0.25, Noise::KeyIn), (0.7, Noise::Bolt)]
            }
            Some(Stage::Rattling { .. }) => &[(0.3, Noise::Rattle)],
            Some(Stage::Unlocking { .. }) => &[(0.35, Noise::Bolt)],
            Some(Stage::Returning { key: None, .. }) => &[(f32::EPSILON, Noise::DoorOpen)],
            Some(Stage::Returning { .. }) => &[(PULLING, Noise::DoorOpen)],
            _ => return,
        };
        let Some(
            Stage::Locking { time }
            | Stage::Leaving { time }
            | Stage::Rattling { time }
            | Stage::Unlocking { time, .. }
            | Stage::Returning { time, .. },
        ) = &self.porch.stage
        else {
            return;
        };
        for (at, noise) in comes {
            if passed(time + dt, dt, *at) {
                self.sounds.play(*noise);
            }
        }
    }

    /// Move the porch, or the light it leaves in your eyes, on by `dt` seconds.
    pub fn wait_outside(&mut self, dt: f32) {
        let unfinished = self.unfinished();
        self.hear_lock(dt);
        // Also out here you may want it quieter.
        self.work_walkman(dt);
        let porch = &mut self.porch;
        porch.dark = (porch.dark - dt / FADE).max(0.0);
        porch.dazzle = (porch.dazzle - dt / DAZZLE).max(0.0);
        match &mut porch.stage {
            None => {}
            Some(Stage::Locking { time }) => {
                *time += dt;
                if *time >= LOCKING {
                    porch.stage = Some(Stage::Locked {
                        typed: 0,
                        since: TWITCH,
                    });
                }
            }
            Some(Stage::Locked { since, .. }) => *since += dt,
            Some(Stage::Rattling { time }) => {
                *time += dt;
                if *time >= RATTLING {
                    porch.stage = Some(Stage::Locked {
                        typed: 0,
                        since: 0.0,
                    });
                }
            }
            Some(Stage::Unlocking { time, .. }) => {
                *time += dt;
                if *time >= UNLOCKING {
                    porch.stage = Some(Stage::Returning {
                        time: 0.0,
                        key: None,
                        saying: None,
                        unlocked: true,
                    });
                }
            }
            Some(Stage::Leaving { time }) => {
                *time += dt;
                if *time >= LOCKING {
                    let asked = Instant::now();
                    porch.stage = Some(Stage::Packing { asked });
                    self.ask_to_close();
                }
            }
            Some(Stage::Packing { asked }) => {
                let late = asked.elapsed() > PATIENCE;
                match self.windows.first().map(|w| w.id) {
                    None if let Some(saying) = &unfinished => {
                        // A file is no different from unsaved work.
                        if late {
                            self.porch.stage = Some(Stage::Returning {
                                time: 0.0,
                                key: None,
                                saying: Some(saying.clone()),
                                unlocked: false,
                            });
                        }
                    }
                    None => porch.stage = Some(Stage::Gone { time: 0.0 }),
                    Some(id) if late => self.stay_for(id),
                    Some(_) => {}
                }
            }
            Some(Stage::Gone { time }) => {
                *time += dt;
                self.quit = *time >= DAWN + DAY;
            }
            Some(Stage::Returning {
                time,
                key,
                saying,
                unlocked,
            }) => {
                *time += dt;
                let pulling = if key.is_some() { PULLING } else { 0.0 };
                if *time >= pulling + OPENING {
                    let saying = saying.take();
                    let back = if *unlocked { Back::Foyer } else { Back::Here };
                    self.come_in(saying, back);
                }
            }
            Some(Stage::Asleep(slumber)) => {
                let sounds = &self.sounds;
                let up =
                    slumber.advance(dt, |noise| sounds.play(noise), |noise| sounds.stop(noise));
                if up {
                    let in_bed = slumber.in_bed;
                    self.rise(in_bed);
                }
            }
        }
    }

    /// The whole picture while you are out: nothing of the room is in it.
    pub fn porch_contents(&self) -> Contents {
        if let Some(Stage::Asleep(slumber)) = &self.porch.stage {
            return self.slumber_contents(slumber);
        }
        let mut contents = Contents {
            outside: true,
            ..Contents::default()
        };
        let (mut light, mut opened, mut caption) = (true, 0.0, None);
        let mut key = None;
        match &self.porch.stage {
            None | Some(Stage::Asleep(_)) => {}
            Some(Stage::Locking { time }) => {
                key = Some((Pose::locking(*time).key(), blanking(*time)));
                caption = Some("Locking. Esc to go back in");
            }
            Some(Stage::Locked { typed, since }) => {
                let mut held = Pose::default().key();
                held.bow.y += (share(*since, 0.0, TWITCH) * PI).sin() * 0.02;
                key = Some((held, *typed));
                caption = Some("Type a password. Only pretending: anything opens it");
            }
            Some(Stage::Rattling { time }) => {
                key = Some((Pose::rattling(*time).key(), 0));
                caption = Some("That is not it");
            }
            Some(Stage::Unlocking { time, typed }) => {
                key = Some((Pose::unlocking(*time).key(), *typed));
            }
            Some(Stage::Leaving { time }) => {
                key = Some((Pose::locking(*time).key(), TEETH));
                caption = Some("Logging out. Step back to stay");
            }
            Some(Stage::Packing { .. }) => caption = Some("Closing your windows"),
            Some(Stage::Gone { time }) => {
                light = false;
                let day = share(*time, DAWN, DAY) * 0.9;
                contents.veil = Some(Colour(0xfffaec, day));
            }
            Some(Stage::Returning {
                time, key: pulled, ..
            }) => {
                opened = *time;
                if let Some((pose, teeth)) = pulled {
                    opened -= PULLING;
                    if opened < 0.0 {
                        key = Some((pose.pulled(*time).key(), *teeth));
                    }
                }
                contents.veil = Some(Colour(0xffe3a0, flood(opened)));
            }
        }
        if self.porch.dark > 0.0 {
            contents.veil = Some(Colour(0x1b120c, self.porch.dark));
        }
        let view = View {
            light,
            swing: swing(opened),
            key,
        };
        draw::porch(&mut contents.props, &mut contents.signs, &view);
        self.walkman_contents(&mut contents, &self.porch_view());
        let caption = caption.map(|text| {
            let mut caption = self.caption(text.into());
            caption.centre.y = (caption.centre.y - self.over_belt()).round();
            caption
        });
        // Even the words wait for the first plain picture.
        contents
            .captions
            .extend(caption.filter(|_| self.porch.dark < 1.0));
        contents
    }

    /// Where you see that from.
    pub fn porch_view(&self) -> Camera {
        let asleep = match &self.porch.stage {
            Some(Stage::Asleep(slumber)) => self.slumber_view(slumber),
            _ => None,
        };
        asleep.unwrap_or_else(porch::view)
    }

    /// The one colour of every other display meanwhile.
    pub fn plain_dark(&self) -> Colour {
        match &self.porch.stage {
            Some(Stage::Asleep(_)) => Colour(DARK, 1.0),
            _ => Colour(0x1b120c, 1.0),
        }
    }

    /// The light of the hall, just after coming in.
    pub fn dazzled(&self) -> Option<Colour> {
        (self.porch.dazzle > 0.0).then_some(Colour(0xffe3a0, self.porch.dazzle))
    }
}
