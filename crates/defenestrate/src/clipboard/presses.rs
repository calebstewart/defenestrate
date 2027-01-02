//! The buttons beneath what you hold up: a file's folder, a photo or a tape.

use crate::{
    app::{App, Subject},
    render::{
        Contents,
        clipboard::{BUTTON, Press},
        rolodex::Face,
    },
    sound::Noise,
};
use defenestrate_world::{aim::onto, room::Quad};

/// What one does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    /// Puts what you hold on the clipboard.
    Copy,
    /// Puts a file back, or discards the copy of one.
    Return,
    /// Plays a tape.
    Play,
}

/// In the units of a button: how wide what they belong to is, how far beneath it they are,
/// and how far apart.
const FOLDER: f32 = 750.0;
const PRINT: f32 = 600.0;
const BELOW: f32 = 18.0;
const APART: f32 = 20.0;

/// The places of buttons this wide, in a row beneath something.
fn row(above: &Quad, units: f32, wide: &[u16]) -> Vec<Quad> {
    let right = above.across / units;
    let down = above.down.normalize_or_zero() * right.length();
    let all: f32 = wide.iter().map(|wide| f32::from(*wide) + APART).sum();
    let mut x = (APART - all) / 2.0;
    let middle = above.centre + above.down / 2.0 + down * (BELOW + BUTTON / 2.0);
    let places = wide.iter().map(|wide| {
        let wide = f32::from(*wide);
        let centre = middle + right * (x + wide / 2.0);
        x += wide + APART;
        Quad {
            centre,
            across: right * wide,
            down: down * BUTTON,
        }
    });
    places.collect()
}

impl App {
    pub fn at_print(&self) -> bool {
        self.focus.on() == Some(&Subject::Print)
    }

    /// The buttons there are right now, and where.
    fn presses(&self) -> Vec<(Does, Quad, Press)> {
        let copy = |done| match done {
            true => (Does::Copy, "On your clipboard", 230, true),
            false => (Does::Copy, "Add to clipboard", 230, false),
        };
        let (above, units, all) = if let Some((quad, file, is_copy)) = self.held_folder() {
            let back = if is_copy { "Discard" } else { "Put it back" };
            let copy = copy(self.is_on_top(|what| what.is_file(&file)));
            (quad, FOLDER, vec![copy, (Does::Return, back, 200, false)])
        } else if let (Some(quad), Some((done, plays))) = (self.print_quad(), self.print_is()) {
            let play = plays.then_some((Does::Play, "Play", 130, false));
            (quad, PRINT, play.into_iter().chain([copy(done)]).collect())
        } else {
            return Vec::new();
        };
        let wide: Vec<u16> = all.iter().map(|(.., wide, _)| *wide).collect();
        let way = self.camera.through(self.cursor, self.view_size());
        let places = row(&above, units, &wide).into_iter().zip(all);
        let presses = places.map(|(quad, (does, says, wide, done))| {
            let press = Press {
                says,
                wide,
                plain: does == Does::Return,
                done,
                hot: onto(self.camera.at, way, &quad).is_some(),
            };
            (does, quad, press)
        });
        presses.collect()
    }

    /// Press the button under the mouse, if there is one.
    pub fn press_beneath(&mut self) -> bool {
        let mut all = self.presses().into_iter();
        let Some((does, _, press)) = all.find(|(.., press)| press.hot) else {
            return false;
        };
        if press.done {
            return true;
        }
        self.sounds.play(Noise::Button);
        match does {
            Does::Copy if self.at_print() => self.copy_print(),
            Does::Copy => self.copy_folder(),
            Does::Return => self.return_open(),
            Does::Play => self.use_print(),
        }
        true
    }

    pub fn press_contents(&self, contents: &mut Contents) {
        let presses = self.presses().into_iter();
        contents
            .faces
            .extend(presses.map(|(_, quad, press)| (quad, Face::Press(press))));
    }
}

#[cfg(test)]
impl App {
    /// Where on the picture, from 0 to 1, the button for this is, and what it says.
    pub fn at_press(&self, does: Does) -> Option<(glam::Vec2, &'static str)> {
        let mut all = self.presses().into_iter();
        let (_, quad, press) = all.find(|(what, ..)| *what == does)?;
        Some((self.seen_at(quad.centre), press.says))
    }

    /// Where on the picture, from 0 to 1, you see this.
    pub fn seen_at(&self, at: glam::Vec3) -> glam::Vec2 {
        let ndc = self.camera.view_projection(self.view_size());
        let ndc = ndc.project_point3(at);
        glam::vec2(ndc.x + 1.0, 1.0 - ndc.y) / 2.0
    }
}
