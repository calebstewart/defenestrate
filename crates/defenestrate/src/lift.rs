//! Stepping into a lift, using its board, and riding.

use crate::{
    app::{App, Subject},
    files::pretty,
    render::{Contents, lift as draw},
    sound::Noise,
    ticks,
};
use defenestrate_world::{
    aim::along,
    lift::{Kind, Moving, Panel, Ride, far_panel, near_panel},
    room::{Look, Place, Room},
    scan::{Listing, scan},
    travel::{Journey, out_of},
};
use glam::{Vec2, vec2};
use std::{
    io,
    path::Path,
    time::{Duration, Instant},
};

const KEY_ESC: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const KEY_ENTER: u32 = 28;
const KEY_KEYPAD_ENTER: u32 = 96;
const KEY_HOME: u32 = 102;
const KEY_UP: u32 = 103;
const KEY_PAGE_UP: u32 = 104;
const KEY_END: u32 = 107;
const KEY_DOWN: u32 = 108;
const KEY_PAGE_DOWN: u32 = 109;

/// How long a key is held before it repeats, and between repeats.
const PATIENCE: Duration = Duration::from_millis(350);
const REPEAT: Duration = Duration::from_millis(35);

/// A key held down at the board, the Rolodex, the placard or a server.
pub struct Holding {
    code: u32,
    typed: Option<char>,
    next: Instant,
}

impl App {
    /// Step in and face the board. If you `walked` in, stepping out leaves you
    /// in front of it with your back to it.
    pub fn step_in(&mut self, walked: bool) {
        let (Some(view), Some(lift)) = (self.room.at_board(self.view_size()), self.room.lift)
        else {
            return;
        };
        self.focus.snap(Subject::Board, &self.camera, view);
        if walked {
            self.focus.come_back_to(out_of(&lift.place));
        }
        // So that stepping out does not take you straight back in.
        self.refused = Some(self.room.id.clone());
        self.cursor = vec2(0.5, 0.5);
        self.stale = true;
    }

    /// A key at the board, the Rolodex, the placard, a server or a console, and what it types if anything.
    pub fn search_key(&mut self, code: u32, typed: Option<char>, pressed: bool) {
        if !pressed {
            self.holding.take_if(|held| held.code == code);
            return;
        }
        self.holding = Some(Holding {
            code,
            typed,
            next: ticks::now() + PATIENCE,
        });
        self.search_press(code, typed);
    }

    fn search_press(&mut self, code: u32, typed: Option<char>) {
        match self.focus.on() {
            Some(Subject::Board) => self.board_press(code, typed),
            Some(Subject::Rolodex) => self.rolodex_press(code, typed),
            Some(Subject::Placard) => self.placard_press(code, typed),
            Some(Subject::Server) => self.server_press(code),
            Some(Subject::Console) => self.console_press(code, typed),
            _ => {}
        }
    }

    /// Press the held key again, if it is time.
    pub fn repeat_key(&mut self) {
        if !matches!(
            self.focus.on(),
            Some(
                Subject::Board
                    | Subject::Rolodex
                    | Subject::Placard
                    | Subject::Server
                    | Subject::Console
            )
        ) {
            self.holding = None;
        }
        let now = ticks::now();
        let Some(held) = self.holding.as_mut().filter(|held| now >= held.next) else {
            return;
        };
        held.next = now + REPEAT;
        let (code, typed) = (held.code, held.typed);
        // These would act on whatever comes after.
        if !matches!(code, KEY_ESC | KEY_ENTER | KEY_KEYPAD_ENTER) {
            self.search_press(code, typed);
        }
    }

    /// The motor runs while the car moves. Then the panel slides aside.
    pub fn hear_lift(&mut self) {
        let ride = self.trip.as_ref().and_then(Journey::ride);
        let runs = ride.is_some_and(Ride::runs);
        let arrives = self.sounds.motor_runs() && !runs && ride.is_some();
        self.sounds.run_motor(runs);
        if arrives {
            self.sounds.play(Noise::LiftOpen);
            if ride.is_some_and(|ride| ride.kind == Kind::Portal) {
                self.sounds.play(Noise::Portal);
            }
        }
    }

    fn board_press(&mut self, code: u32, typed: Option<char>) {
        let stops = &self.room.stops;
        let known = matches!(
            code,
            KEY_BACKSPACE | KEY_UP | KEY_DOWN | KEY_PAGE_UP | KEY_PAGE_DOWN | KEY_HOME | KEY_END
        );
        if known || typed.is_some_and(|c| !c.is_control()) {
            self.sounds.play(Noise::Button);
        }
        const PAGE: isize = defenestrate_world::board::ROWS as isize;
        match code {
            KEY_ESC => {
                if !self.board.clear(stops) {
                    self.release();
                }
            }
            KEY_ENTER | KEY_KEYPAD_ENTER => self.choose(),
            KEY_BACKSPACE => self.board.erase(stops),
            KEY_UP => self.board.step(-1),
            KEY_DOWN => self.board.step(1),
            KEY_PAGE_UP => self.board.step(-PAGE),
            KEY_PAGE_DOWN => self.board.step(PAGE),
            KEY_HOME => self.board.step(isize::MIN),
            KEY_END => self.board.step(isize::MAX),
            _ => {
                if let Some(c) = typed {
                    self.board.put(c, stops);
                }
            }
        }
        self.stale = true;
    }

    /// Where on the board the mouse is, if it is on it.
    fn on_board(&self) -> Option<Vec2> {
        let way = self.camera.through(self.cursor, self.view_size());
        along(self.camera.at, way, self.room.board()).map(|hit| hit.uv)
    }

    /// The mouse moved at the board.
    pub fn point_at_board(&mut self) {
        if let Some(at) = self.on_board() {
            self.board.point(at);
        }
    }

    pub fn click_board(&mut self) {
        match self.on_board() {
            Some(at) => {
                if self.board.point(at) {
                    self.choose();
                }
            }
            None => self.release(),
        }
    }

    /// Set off for what is highlighted, if it can be reached.
    fn choose(&mut self) {
        let Some(stop) = self.board.picked(&self.room.stops).cloned() else {
            return;
        };
        self.sounds.play(Noise::Button);
        let listing = if stop.look == Look::Broken {
            Err((format!("{} is missing", pretty(&stop.to)), false))
        } else {
            look_in(&stop.to)
        };
        match listing {
            Ok(listing) => {
                let kind = if stop.look == Look::Plain {
                    Kind::Down
                } else {
                    Kind::Portal
                };
                let panel = Panel::Board(self.board.page(&self.room.stops));
                self.ride(kind, panel, Room::new(&listing));
            }
            Err((why, locked)) => {
                self.sounds.play(Noise::Refused);
                self.board.refuse(&self.room.stops, why, locked);
            }
        }
        self.stale = true;
    }

    /// Up, through `../`.
    pub fn ride_up(&mut self, to: Room) {
        self.ride(
            Kind::Up,
            Panel::Up(to.id.dir().map(Path::to_owned).unwrap_or_default()),
            to,
        );
    }

    fn ride(&mut self, kind: Kind, panel: Panel, to: Room) {
        self.focus.let_go();
        let ride = Ride::new(kind, panel, &self.camera, self.view_size(), to);
        self.trip = Some(Journey::Ride(ride));
        self.stale = true;
    }

    /// Put the panels of this room's lifts in the picture, moving if you are
    /// on a ride.
    pub fn lift_contents(&self, contents: &mut Contents) {
        let ride = self.trip.as_ref().and_then(Journey::ride);
        let mine = ride.and_then(|ride| ride.opening(&self.room));
        let (m, signs) = (&mut contents.props, &mut contents.signs);
        let mut car = |opening: Place, shows: &dyn Fn() -> Panel| {
            let Some(ride) = ride.filter(|_| mine == Some(opening)) else {
                draw::panel(m, signs, &far_panel(&opening, 0.0), &shows());
                return;
            };
            match ride.moving() {
                Moving::Between(rounds) => {
                    draw::panel(m, signs, &far_panel(&opening, 0.0), &ride.panel);
                    draw::passing_lights(m, &opening, rounds);
                }
                Moving::ToPortal(aside) => {
                    draw::portal_behind(m, &opening);
                    draw::panel(m, signs, &far_panel(&opening, aside), &ride.panel);
                }
                // The far end is behind you.
                Moving::Arriving(aside) => {
                    draw::panel(m, signs, &near_panel(&opening, aside), &ride.panel);
                }
            }
        };
        if let Some(lift) = self.room.lift {
            car(lift.place, &|| {
                Panel::Board(self.board.page(&self.room.stops))
            });
        }
        if let Some(opening) = self.room.lift_up() {
            car(opening, &|| {
                let above = self.room.id.dir().and_then(Path::parent);
                let above = above.unwrap_or(Path::new("/"));
                Panel::Up(above.to_owned())
            });
        }
    }
}

/// What is in a directory, or why nobody can say and whether it is locked.
pub fn look_in(path: &Path) -> Result<Listing, (String, bool)> {
    scan(path).map_err(|error| {
        let locked = error.kind() == io::ErrorKind::PermissionDenied;
        let why = match error.kind() {
            io::ErrorKind::PermissionDenied => "locked".to_owned(),
            io::ErrorKind::NotFound => "gone".to_owned(),
            _ => format!("closed: {error}"),
        };
        (format!("{} is {why}", pretty(path)), locked)
    })
}
