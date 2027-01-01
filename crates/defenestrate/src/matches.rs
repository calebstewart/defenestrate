//! The matchbox on the nightstand, the match you strike, and the candle on the dresser.
//! What a match does to the trash is in `trash.rs`.
//!
//! A match burns for some seconds and then goes out by itself. The candle burns until
//! you blow it out or quit, and does nothing else.

use crate::{
    app::{Aimed, App},
    render::{
        Contents, hands as outlines,
        matches::{self as draw, Candle},
    },
    sound::Noise,
};
use defenestrate_world::{
    hands::Item,
    lens::{Pose, Stand},
    matches::Match,
    room::Quad,
};
use glam::Vec3;

/// How long something smokes that has just gone out, in seconds.
const SMOKES: f32 = 1.6;

#[derive(Default)]
pub struct Matches {
    /// Whether you have the box with you.
    taken: bool,
    /// The one that burns in your hand.
    lit: Option<Match>,
    /// What has just gone out.
    smoke: Vec<Smoke>,
    /// Whether the candle burns. Nobody leaves one burning, so it is out the next time
    /// you start.
    candle: bool,
    /// For the flames to flicker by.
    time: f32,
}

struct Smoke {
    at: Vec3,
    /// It was a match in your hand, and not the candle.
    held: bool,
    time: f32,
}

impl Matches {
    pub fn taken(&self) -> bool {
        self.taken
    }

    /// Whether you have one burning.
    pub fn burns(&self) -> bool {
        self.lit.is_some()
    }

    /// Whether you may let go of it, which no double click does.
    pub fn ready(&self) -> bool {
        self.lit.as_ref().is_some_and(Match::ready)
    }

    /// Smoke stays behind in the room it is in.
    pub fn leave(&mut self) {
        self.smoke.clear();
    }

    /// Nobody is there to hold one, nor to see it go out.
    pub fn forget(&mut self) {
        self.lit = None;
        self.smoke.clear();
    }
}

impl App {
    /// Take the box off the nightstand, or put it back.
    pub fn use_matchbox(&mut self) {
        let Some(home) = &self.room.home else {
            return;
        };
        let at = home.matchbox().middle();
        self.hear(Noise::Matchbox, at);
        if self.matches.taken {
            self.snuff();
            self.matches.taken = false;
            self.hands.give_up(Item::Matches);
            self.notice("The matches are back on the nightstand");
        } else {
            self.matches.taken = true;
            self.take(Item::Matches);
        }
        self.stale = true;
    }

    /// With the right button: strike one, or shake it out.
    pub fn use_matches(&mut self) {
        if self.matches.burns() {
            self.snuff();
        } else {
            self.strike();
        }
    }

    /// Strike one, unless one burns already.
    pub fn strike(&mut self) {
        if self.matches.burns() || self.hands.held() != Item::Matches {
            return;
        }
        self.sounds.play(Noise::Strike);
        self.matches.lit = Some(Match::strike());
        self.notice = None;
        self.stale = true;
    }

    /// The match in your hand goes out, if there is one.
    pub fn snuff(&mut self) {
        let Some(at) = self.match_flame() else {
            return;
        };
        self.matches.lit = None;
        self.smokes(at, true);
        self.sounds.play(Noise::Puff);
        self.stale = true;
    }

    /// Let go of it. Says where it was.
    pub fn let_go_of_match(&mut self) -> Option<Vec3> {
        let at = self.match_flame()?;
        self.matches.lit = None;
        Some(at)
    }

    fn match_flame(&self) -> Option<Vec3> {
        let lit = self.matches.lit.as_ref()?;
        Some(self.arms.hold_match(&self.camera, lit).point(lit.at()))
    }

    fn smokes(&mut self, at: Vec3, held: bool) {
        self.matches.smoke.push(Smoke {
            at,
            held,
            time: 0.0,
        });
    }

    /// Light the candle with a match, or blow it out with whatever you hold.
    pub fn use_candle(&mut self) {
        let Some(home) = &self.room.home else {
            return;
        };
        let stand = home.candle();
        if self.matches.candle {
            self.matches.candle = false;
            let wick = self.candle_on(&stand).wick();
            self.hear(Noise::Puff, wick);
            self.smokes(wick, false);
        } else if self.matches.lit.as_ref().is_some_and(Match::lit) {
            self.matches.candle = true;
            self.notice = None;
        } else {
            self.strike();
        }
        self.stale = true;
    }

    fn candle_on<'a>(&self, stand: &'a Stand) -> Candle<'a> {
        let light = self.light();
        Candle {
            stand,
            lit: self.matches.candle,
            night: light.night,
            time: self.matches.time,
        }
    }

    /// Move it all on by `dt` seconds.
    pub fn work_matches(&mut self, dt: f32) {
        // Whatever else you do with your hands or your eyes, you put it out first.
        let busy = self.hands.held() != Item::Matches
            || self.focus.on().is_some()
            || self.trash.in_arms()
            || self.ending();
        if busy {
            self.snuff();
        }
        if let Some(lit) = &mut self.matches.lit
            && !lit.advance(dt)
        {
            self.snuff();
        }
        if self.matches.burns() && matches!(self.aimed(), Some(Aimed::Trash)) {
            // You are about to ask how much there is.
            self.trash.weigh();
        }
        let matches = &mut self.matches;
        matches.time += dt;
        for smoke in &mut matches.smoke {
            smoke.time += dt;
        }
        matches.smoke.retain(|smoke| smoke.time < SMOKES);
        if self.fading() {
            // It goes with the last of the lights.
            self.matches.candle = false;
        }
    }

    /// Whether the next picture will be different. The candle flickers on for hours, but
    /// that only matters if you see it.
    pub fn matches_moving(&self) -> bool {
        let matches = &self.matches;
        matches.burns() || !matches.smoke.is_empty() || (matches.candle && self.candle_in_view())
    }

    fn candle_in_view(&self) -> bool {
        let Some(home) = &self.room.home else {
            return false;
        };
        let at = home.candle().middle();
        (at - self.camera.at).dot(self.camera.forward()) > -0.5
            && self.room.in_sight(self.camera.at, at)
            && !self.nothing_else()
    }

    /// What a click would do with them, or on them.
    pub fn matches_hint(&self, aimed: &Option<Aimed>) -> Option<String> {
        let holds = self.hands.held() == Item::Matches;
        let burns = self.matches.burns();
        Some(match aimed {
            Some(Aimed::Matches) if self.matches.taken => "Click to put the matches back".into(),
            Some(Aimed::Matches) => "Click to take the matches".into(),
            Some(Aimed::Candle) if self.matches.candle => "Click to blow it out".into(),
            Some(Aimed::Candle) if burns => "Click to light the candle".into(),
            Some(Aimed::Candle) if holds => "A candle. Click to strike a match".into(),
            Some(Aimed::Candle) if self.matches.taken => {
                "A candle. The matches are in your bag".into()
            }
            Some(Aimed::Candle) => "A candle. There are matches on the nightstand".into(),
            Some(Aimed::Trash) if holds => self.match_over_can(),
            None if burns && self.room.trash().is_some() => {
                "Click the trash can to burn what is in it. Right-click to shake the match out"
                    .into()
            }
            None if burns => "Right-click to shake the match out".into(),
            _ => return None,
        })
    }

    pub fn matches_contents(&self, contents: &mut Contents, aimed: &Option<Aimed>, photo: bool) {
        let (m, shines) = (&mut contents.props, &mut contents.shining);
        if let Some(home) = &self.room.home {
            let (stand, candle) = (home.matchbox(), home.candle());
            if !self.matches.taken {
                draw::shadow(m, &stand);
                draw::matchbox(m, &Pose::matchbox(home));
            }
            let clear = |mut quad: Quad| {
                // Of the wood it stands on.
                quad.centre.y += quad.across.length() * 0.11;
                quad
            };
            match aimed {
                Some(Aimed::Matches) => outlines::outline(m, &clear(stand.back())),
                Some(Aimed::Candle) => outlines::outline(m, &clear(candle.front())),
                _ => {}
            }
            let drawn = self.candle_on(&candle);
            let top = home.dresser().floor;
            drawn.glow(m, [top.from, top.to]);
            drawn.draw(m, shines, &self.camera);
        }
        if photo {
            return;
        }
        if self.hands.shown() == Item::Matches && !self.arms.away() {
            draw::matchbox(m, &self.arms.hold_matchbox(&self.camera));
            if let Some(lit) = &self.matches.lit {
                let pose = self.arms.hold_match(&self.camera, lit);
                draw::held(m, shines, &self.camera, &pose, lit, self.matches.time);
            }
        }
    }

    /// Their smoke, which is before all else. A photo only has the candle's.
    pub fn smoke_contents(&self, contents: &mut Contents, photo: bool) {
        for smoke in &self.matches.smoke {
            if !(photo && smoke.held) {
                let high = if smoke.held { 0.05 } else { 0.16 };
                let t = smoke.time / SMOKES;
                draw::went_out(&mut contents.steam, &self.camera, smoke.at, high, t);
            }
        }
    }

    pub fn lying_matches(&self, contents: &mut Contents, quad: &Quad) {
        draw::matchbox(&mut contents.props, &Pose::matchbox_lying(quad));
    }
}
