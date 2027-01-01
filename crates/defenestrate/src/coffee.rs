//! A cup of coffee from the thermos in your bag, which keeps you from nodding off for an
//! hour. See `doze.rs` for what that is.
//!
//! The mug shows that it works, as until then nobody locks a computer that you walk away
//! from. Nothing of it is kept: whatever locks empties it, and so does a restart.

use crate::{
    app::{App, Subject},
    clock::Clock,
    launcher::Cargo,
    render::{Contents, coffee as draw},
    sound::{Noise, passed},
};
use defenestrate_world::{
    carry::{Build, Flight},
    coffee::{HIDDEN, LASTS, Pour, SPLASH, left, level, steam, towards, wisps},
    hands::Item,
    lens::Pose,
    room::Quad,
};
use glam::{Vec2, vec2};
use jiff::SignedDuration;
use rustix::time::{ClockId, clock_gettime};
use std::time::Duration;

pub const KEY_C: u32 = 46;

pub struct Coffee {
    cup: Option<Cup>,
    pour: Option<Pour>,
    /// How far up the mug is.
    level: f32,
    /// How long its steam has curled. It only does that while there are pictures anyway,
    /// or the computer would draw for an hour.
    curled: f32,
}

/// How long ago the computer started, suspended or not. Coffee gets cold while it sleeps,
/// but an `Instant` stands still then, and nested in another desktop nobody tells us.
fn since_boot() -> Duration {
    Duration::try_from(clock_gettime(ClockId::Boottime)).unwrap_or_default()
}

struct Cup {
    /// By [`since_boot`].
    poured: Duration,
    /// How old it was then, for tests.
    older: Duration,
}

impl Cup {
    fn age(&self) -> Duration {
        since_boot().saturating_sub(self.poured) + self.older
    }
}

impl Coffee {
    pub fn new() -> Coffee {
        Coffee {
            cup: None,
            pour: None,
            level: HIDDEN,
            curled: 0.0,
        }
    }

    /// Whether it keeps you awake.
    pub fn works(&self) -> bool {
        self.cup.as_ref().is_some_and(|cup| cup.age() < LASTS)
    }

    /// It is gone, and was not thrown out.
    pub fn empty(&mut self) {
        *self = Coffee::new();
    }

    /// Whether it has just worn off.
    pub fn wears_off(&mut self) -> bool {
        self.cup.take_if(|cup| cup.age() >= LASTS).is_some()
    }

    /// When it wears off, by this clock, which somebody may have put right since.
    fn until(&self, clock: &Clock) -> Option<String> {
        let left = LASTS.saturating_sub(self.cup.as_ref()?.age());
        // To the nearest minute, as some of it is always gone by the time you ask.
        let left = SignedDuration::from_secs(left.as_secs_f64().round() as i64);
        Some(clock.moved(left).strftime("%H:%M").to_string())
    }

    /// How full the mug looks.
    fn full(&self) -> f32 {
        match (&self.pour, &self.cup) {
            (Some(pour), _) => pour.full(),
            (None, Some(cup)) => left(cup.age()),
            (None, None) => 0.0,
        }
    }
}

impl App {
    /// Pour a cup, or fill it up.
    pub fn use_thermos(&mut self) {
        if self.coffee.pour.is_some() {
            return;
        }
        if !self.doze.nods_off() {
            return self.notice("You never nod off in here, so save the coffee");
        }
        let had = self.coffee.works().then(|| self.coffee.full());
        self.brew(Duration::ZERO);
        self.coffee.pour = Some(Pour::new(had));
        if let Some(until) = self.coffee.until(&self.clock) {
            self.notice(format!("Awake until {until}. C throws the coffee out"));
        }
    }

    /// Have a cup that is this old already.
    pub fn brew(&mut self, age: Duration) {
        self.coffee.cup = Some(Cup {
            poured: since_boot(),
            older: age,
        });
        self.stale = true;
    }

    /// Out of the window with it, mug and all.
    pub fn throw_out_coffee(&mut self) {
        if !self.coffee.works() {
            return;
        }
        let front = self.mug().mug_front();
        let flight = Flight::new(front, Build::mug(&front), &self.room);
        self.flights.push((flight, Cargo::Mug));
        self.sounds.throw(0.0);
        self.coffee.empty();
        self.notice("There goes your coffee. You may nod off again");
    }

    pub fn say_thermos(&mut self) {
        self.notice(if self.coffee.works() {
            "Thermos: right-click to top up your coffee"
        } else {
            "Thermos: right-click to pour a coffee and stay awake"
        });
    }

    /// What it is called in the bag.
    pub fn thermos_name(&self) -> String {
        match self.coffee.until(&self.clock) {
            Some(until) => format!("Thermos, awake until {until}"),
            None => "Thermos".into(),
        }
    }

    fn mug(&self) -> Pose {
        let (view, coffee) = (self.view_size(), &self.coffee);
        self.arms
            .hold_mug(&self.camera, view, coffee.level, coffee.pour.as_ref())
    }

    /// How far up the mug belongs.
    fn mug_level(&self) -> f32 {
        let nowhere = self.ending()
            || self.asleep()
            || self.looking_through().is_some()
            || self.filling().is_some()
            // The button that jiggles is there.
            || matches!(
                self.focus.on(),
                Some(Subject::Bag | Subject::Floor | Subject::Ladder)
            );
        if nowhere || !self.coffee.works() {
            return HIDDEN;
        }
        level(self.beside_focused())
    }

    /// How much room there is to the right of what you type in and below it, in a
    /// picture 1280 wide.
    fn beside_focused(&self) -> Option<Vec2> {
        let window = self.focused()?;
        // Its frame.
        const EDGE: f32 = 16.0;
        let view = self.view_size();
        // Where it will be, if you are on your way.
        let eye = if self.focus.snapped() {
            self.facing(window)
        } else {
            self.eye()
        };
        let seen = eye.view_projection(view);
        let mut end = vec2(f32::MIN, f32::MAX);
        // A dialog may be in front of a larger window.
        for window in [window, self.root(window)] {
            let place = self.face(window);
            let size = window.window.geometry().size;
            let size = vec2(size.w.max(1) as f32, size.h.max(1) as f32);
            let menus = window.menus.iter().map(|menu| {
                let end = menu.at.loc + menu.at.size;
                vec2(end.x as f32, end.y as f32) / size
            });
            let far = menus.fold(Vec2::ONE, Vec2::max);
            for corner in [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE] {
                let at = seen.project_point3(place.point(corner * far));
                end = vec2(end.x.max(at.x), end.y.min(at.y));
            }
        }
        let high = 1280.0 * view.y / view.x;
        Some(vec2(1.0 - end.x, end.y + 1.0) / 2.0 * vec2(1280.0, high) - EDGE)
    }

    /// Move it on by `dt` seconds.
    pub fn work_coffee(&mut self, dt: f32) {
        let pours = self.walking() && self.hands.held() == Item::Thermos && !self.holding_up();
        let to = self.mug_level();
        let coffee = &mut self.coffee;
        coffee.curled += dt;
        coffee.level = towards(coffee.level, to, dt);
        // You turned to something else, and it is full all the same.
        coffee.pour.take_if(|_| !pours);
        if let Some(pour) = &mut coffee.pour {
            let goes_on = pour.advance(dt);
            if passed(pour.time(), dt, SPLASH) {
                self.sounds.play(Noise::Pour);
            }
            if !goes_on {
                coffee.pour = None;
            }
        }
    }

    pub fn coffee_moving(&self) -> bool {
        self.coffee.pour.is_some() || self.coffee.level != self.mug_level()
    }

    /// The thermos in your hands, and the mug.
    pub fn coffee_contents(&self, contents: &mut Contents) {
        let (coffee, view) = (&self.coffee, self.view_size());
        let pour = coffee.pour.as_ref();
        let m = &mut contents.props;
        let mug = self.mug();
        if self.hands.shown() == Item::Thermos && !self.arms.away() {
            let pose = self.arms.hold_thermos(&self.camera, view, pour);
            draw::held_thermos(m, &pose, coffee.cup.is_some());
            if pour.is_some_and(Pour::runs) {
                draw::stream(m, &pose, &mug, coffee.full());
            }
        }
        if coffee.level <= HIDDEN {
            return;
        }
        draw::held_mug(m, &mug, coffee.full());
        let wisps = coffee.cup.as_ref().map_or(0, |cup| wisps(cup.age()));
        let tall = steam(coffee.level) * pour.map_or(1.0, Pour::steams);
        draw::steam(&mut contents.steam, &mug, wisps, tall, coffee.curled);
    }

    pub fn lying_thermos(&self, contents: &mut Contents, quad: &Quad) {
        let pose = Pose::thermos_lying(quad);
        draw::held_thermos(&mut contents.props, &pose, self.coffee.cup.is_some());
    }
}
