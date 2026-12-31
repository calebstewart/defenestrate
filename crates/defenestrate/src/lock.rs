//! Out on the porch: locked out, or on your way to logging out.
//!
//! While you are there the room is not drawn, and stands still. Only your apps
//! go on. Coming back in, you find it as you left it.
//!
//! The lock only pretends. It counts what is typed and never keeps it, and
//! opens for anything. Nothing here protects the computer.

use crate::{
    app::{App, Id},
    render::{
        Contents,
        mesh::Colour,
        porch::{self as draw, Porch as View},
    },
    sound::{Noise, passed},
    windows::Spot,
};
use defenestrate_world::porch::{
    LOCKING, OPENING, PULLING, Pose, RATTLING, TEETH, UNLOCKING, flood, share, swing,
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
const PATIENCE: Duration = Duration::from_secs(4);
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
    stage: Option<Stage>,
    /// How dark it still is, from 1 to 0.
    dark: f32,
    /// How much light there still is in your eyes once inside, from 1 to 0.
    dazzle: f32,
}

enum Stage {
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
    },
}

impl Porch {
    /// Whether the next picture will be different, or something may happen.
    pub fn moving(&self) -> bool {
        self.dark > 0.0
            || self.dazzle > 0.0
            || match &self.stage {
                None => false,
                Some(Stage::Locked { since, .. }) => *since < TWITCH,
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
    /// Whether you are out on the porch. Then nothing may show or reach the
    /// room or its windows.
    pub fn outside(&self) -> bool {
        self.porch.stage.is_some()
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

    /// At once, from anywhere, whatever you are doing.
    pub fn lock(&mut self) {
        let locked = Stage::Locked {
            typed: 0,
            since: TWITCH,
        };
        let turned = !matches!(
            self.porch.stage,
            Some(Stage::Locked { .. } | Stage::Rattling { .. })
        );
        match self.porch.stage {
            None => self.go_out(locked),
            // No way back any more, or not back in yet.
            Some(
                Stage::Locking { .. }
                | Stage::Leaving { .. }
                | Stage::Unlocking { .. }
                | Stage::Returning { .. },
            ) => {
                self.porch.stage = Some(locked);
                self.stale = true;
            }
            Some(_) => return,
        }
        if turned {
            self.sounds.play(Noise::Bolt);
        }
    }

    fn go_out(&mut self, stage: Stage) {
        // Before anything of the porch is there to be filmed or heard.
        self.stop_tape(true);
        self.lower();
        self.sounds.hush();
        self.dismiss_menus();
        self.porch = Porch {
            stage: Some(stage),
            dark: 1.0,
            dazzle: 0.0,
        };
        self.holding = None;
        self.silence();
        self.stale = true;
    }

    fn come_in(&mut self, saying: Option<String>) {
        self.porch = Porch {
            stage: None,
            dark: 0.0,
            dazzle: 1.0,
        };
        self.sounds.back_inside();
        self.sounds.play(Noise::DoorShut);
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
        });
    }

    /// This window will not close, so nobody leaves.
    pub fn stay_for(&mut self, id: Id) {
        // With its question, which you would not see in your bag.
        self.hang_up(id);
        for window in &mut self.windows {
            window.thrown = None;
        }
        let saying = self.window(id).map(|window| {
            let place = if window.spot == Spot::Tablet {
                "on your tablet".into()
            } else {
                format!("in {}", crate::files::called(&window.room))
            };
            format!("{} {place} is not ready to close", window.title())
        });
        self.porch.stage = Some(Stage::Returning {
            time: 0.0,
            key: None,
            saying,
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
                    });
                }
            }
            Some(Stage::Leaving { time }) => {
                *time += dt;
                if *time >= LOCKING {
                    let asked = Instant::now();
                    porch.stage = Some(Stage::Packing { asked });
                    for window in &mut self.windows {
                        // Dialogs go with their windows.
                        if !matches!(window.spot, Spot::Over(_)) {
                            window.toplevel().send_close();
                            window.thrown = Some(asked);
                        }
                    }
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
            Some(Stage::Returning { time, key, saying }) => {
                *time += dt;
                let pulling = if key.is_some() { PULLING } else { 0.0 };
                if *time >= pulling + OPENING {
                    let saying = saying.take();
                    self.come_in(saying);
                }
            }
        }
    }

    /// The whole picture while you are out: nothing of the room is in it.
    pub fn porch_contents(&self) -> Contents {
        let mut contents = Contents {
            outside: true,
            ..Contents::default()
        };
        let (mut light, mut opened, mut caption) = (true, 0.0, None);
        let mut key = None;
        match &self.porch.stage {
            None => {}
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
        let caption = caption.map(|text| self.caption(text.into()));
        // Even the words wait for the first plain picture.
        contents
            .captions
            .extend(caption.filter(|_| self.porch.dark < 1.0));
        contents
    }

    /// The light of the hall, just after coming in.
    pub fn dazzled(&self) -> Option<Colour> {
        (self.porch.dazzle > 0.0).then_some(Colour(0xffe3a0, self.porch.dazzle))
    }
}
