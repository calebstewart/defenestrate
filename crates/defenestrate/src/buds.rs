//! The ear buds that keep the background out, and what there is in the background.
//!
//! They only stop that. What you do still sounds, and so do your apps. Whether you
//! wear them is kept for the next time, in a file of its own.

use crate::{
    app::App,
    kept::Kept,
    lock::Stage,
    render::{Contents, buds as draw},
    sound::{Background, Noise},
};
use defenestrate_world::{hands::Item, lens::Pose, room::Quad, workspace::RoomId};
use std::path::Path;

/// Seconds for the background to come or go, and for that when you fall asleep.
const FADE: f32 = 1.5;
const DOZE_OFF: f32 = 2.0;

pub struct Buds(Kept);

impl Buds {
    /// As you left them, which is kept in this directory.
    pub fn open(dir: Option<&Path>) -> Buds {
        Buds(Kept::open(dir, "buds", ["in", "out"], false))
    }

    pub fn worn(&self) -> bool {
        self.0.yes()
    }
}

impl App {
    /// Put them in, or take them out.
    pub fn use_buds(&mut self) {
        self.buds.0.turn();
        self.sounds.play(Noise::Button);
        self.say_buds();
        self.stale = true;
    }

    pub fn say_buds(&mut self) {
        self.notice(if self.buds.worn() {
            "Ear buds: right-click to take them out"
        } else {
            "Ear buds: right-click to put them in, for quiet"
        });
    }

    /// See to it that the right thing is in the background. This goes by the clock
    /// and not by pictures, like nodding off.
    pub fn listen(&mut self) {
        let (background, within) = match &self.porch.stage {
            _ if self.buds.worn() || !self.attended() || self.fading() => (None, FADE),
            None => (Some(self.around()), FADE),
            // It comes back as you sit up.
            Some(Stage::Asleep(slumber)) if slumber.rising() => (Some(self.around()), FADE),
            Some(Stage::Asleep(_)) => (None, DOZE_OFF),
            Some(Stage::Gone { .. }) => (None, FADE),
            // Whatever is in the room, this is all that a passer-by hears.
            Some(_) => (Some(Background::Porch), FADE),
        };
        self.sounds.surround(background, within);
    }

    /// What there is to hear where you are.
    pub fn around(&self) -> Background {
        match self.room.id {
            // Whatever you do in there, its fans go on.
            RoomId::Servers => Background::Servers,
            RoomId::Dir(_) | RoomId::Workspace(_) => Background::Indoors,
            RoomId::Roof if self.light().night < 0.5 => Background::Porch,
            RoomId::Roof => Background::Night,
        }
    }

    /// The case in your hands.
    pub fn buds_contents(&self, contents: &mut Contents) {
        if self.hands.shown() == Item::Buds && !self.arms.away() {
            let pose = self.arms.hold_case(&self.camera);
            draw::case(&mut contents.props, &pose, self.buds.worn());
        }
    }

    pub fn lying_buds(&self, contents: &mut Contents, quad: &Quad) {
        draw::case(
            &mut contents.props,
            &Pose::case_lying(quad),
            self.buds.worn(),
        );
    }
}
