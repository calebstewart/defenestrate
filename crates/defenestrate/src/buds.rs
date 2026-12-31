//! The ear buds that keep the background out, and what there is in the background.
//!
//! They only stop that. What you do still sounds, and so do your apps. Whether you
//! wear them is kept for the next time, in a file of its own.

use crate::{
    app::App,
    lock::Stage,
    render::{Contents, buds as draw},
    sound::{Background, Noise},
};
use anyhow::{Context as _, Result};
use defenestrate_world::{hands::Item, lens::Pose, room::Quad};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Seconds for the background to come or go, and for that when you fall asleep.
const FADE: f32 = 1.5;
const DOZE_OFF: f32 = 2.0;

/// What the file says while you wear them, and while you do not.
const WORN: &str = "in\n";
const CASED: &str = "out\n";

pub struct Buds {
    worn: bool,
    /// None if nothing is kept.
    file: Option<PathBuf>,
}

fn write(file: &Path, worn: bool) -> Result<()> {
    let dir = file.parent().context("no directory")?;
    fs::create_dir_all(dir)?;
    // Whole or not at all.
    let new = file.with_extension("new");
    fs::write(&new, if worn { WORN } else { CASED })?;
    Ok(fs::rename(new, file)?)
}

impl Buds {
    /// As you left them, which is kept in this directory.
    pub fn open(dir: Option<PathBuf>) -> Buds {
        let file = dir.map(|dir| dir.join("buds"));
        let kept = file.as_ref().map(fs::read_to_string);
        let worn = match kept {
            Some(Ok(text)) => text == WORN,
            Some(Err(error)) if error.kind() != io::ErrorKind::NotFound => {
                tracing::warn!("cannot tell whether your ear buds were in: {error}");
                false
            }
            _ => false,
        };
        Buds { worn, file }
    }

    pub fn worn(&self) -> bool {
        self.worn
    }

    fn turn(&mut self) {
        self.worn = !self.worn;
        if let Some(file) = &self.file
            && let Err(error) = write(file, self.worn)
        {
            tracing::warn!("your ear buds will not be remembered: {error:#}");
        }
    }
}

impl App {
    /// Put them in, or take them out.
    pub fn use_buds(&mut self) {
        self.buds.turn();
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
            None => (Some(Background::Indoors), FADE),
            // It comes back as you sit up.
            Some(Stage::Asleep(slumber)) if slumber.rising() => (Some(Background::Indoors), FADE),
            Some(Stage::Asleep(_)) => (None, DOZE_OFF),
            Some(Stage::Gone { .. }) => (None, FADE),
            // Whatever is in the room, this is all that a passer-by hears.
            Some(_) => (Some(Background::Porch), FADE),
        };
        self.sounds.surround(background, within);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_stay_as_you_left_them() {
        let tmp = tempfile::tempdir().unwrap();
        // Not there yet.
        let dir = tmp.path().join("state/defenestrate");
        let open = || Buds::open(Some(dir.clone()));
        let mut buds = open();
        assert!(!buds.worn());
        assert!(!dir.exists(), "nothing changed yet");
        buds.turn();
        assert!(buds.worn() && open().worn());
        buds.turn();
        assert!(!buds.worn() && !open().worn());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn they_work_where_nothing_can_be_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("file");
        fs::write(&file, "no directory").unwrap();
        for dir in [None, Some(file)] {
            let mut buds = Buds::open(dir);
            assert!(!buds.worn());
            buds.turn();
            assert!(buds.worn());
        }
    }

    #[test]
    fn a_file_that_makes_no_sense_means_out() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("buds"), [0xff, 0x00]).unwrap();
        assert!(!Buds::open(Some(tmp.path().into())).worn());
    }
}
