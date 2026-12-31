//! A yes or no that is kept for the next time, in a small file of its own.

use anyhow::{Context as _, Result};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub struct Kept {
    yes: bool,
    /// None if nothing is kept.
    file: Option<PathBuf>,
    /// What the file says for yes, and for no.
    words: [&'static str; 2],
}

fn write(file: &Path, word: &str) -> Result<()> {
    let dir = file.parent().context("no directory")?;
    fs::create_dir_all(dir)?;
    // Whole or not at all.
    let new = file.with_extension("new");
    fs::write(&new, format!("{word}\n"))?;
    Ok(fs::rename(new, file)?)
}

impl Kept {
    /// As it was left in the file with this name, or else `usual`.
    pub fn open(dir: Option<&Path>, name: &str, words: [&'static str; 2], usual: bool) -> Kept {
        let file = dir.map(|dir| dir.join(name));
        let yes = match file.as_ref().map(fs::read_to_string) {
            Some(Ok(text)) => {
                let said = words.iter().position(|word| text.trim_end() == *word);
                said.map_or(usual, |word| word == 0)
            }
            Some(Err(error)) if error.kind() != io::ErrorKind::NotFound => {
                tracing::warn!("cannot read how you left the {name}: {error}");
                usual
            }
            _ => usual,
        };
        Kept { yes, file, words }
    }

    pub fn yes(&self) -> bool {
        self.yes
    }

    pub fn turn(&mut self) {
        self.yes = !self.yes;
        if let Some(file) = &self.file
            && let Err(error) = write(file, self.words[!self.yes as usize])
        {
            tracing::warn!("{} will not be remembered: {error:#}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(dir: Option<&Path>, usual: bool) -> Kept {
        Kept::open(dir, "thing", ["in", "out"], usual)
    }

    #[test]
    fn stays_as_you_left_it() {
        let tmp = tempfile::tempdir().unwrap();
        // Not there yet.
        let dir = tmp.path().join("state/defenestrate");
        for usual in [false, true] {
            let mut kept = open(Some(&dir), usual);
            assert_eq!(kept.yes(), usual);
            assert!(!dir.exists(), "nothing changed yet");
            kept.turn();
            assert_eq!(
                (kept.yes(), open(Some(&dir), usual).yes()),
                (!usual, !usual)
            );
            kept.turn();
            assert_eq!((kept.yes(), open(Some(&dir), !usual).yes()), (usual, usual));
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
            fs::remove_dir_all(&dir).unwrap();
        }
    }

    #[test]
    fn works_where_nothing_can_be_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("file");
        fs::write(&file, "no directory").unwrap();
        for dir in [None, Some(&*file)] {
            let mut kept = open(dir, false);
            assert!(!kept.yes());
            kept.turn();
            assert!(kept.yes());
        }
    }

    #[test]
    fn a_file_that_makes_no_sense_means_the_usual() {
        let tmp = tempfile::tempdir().unwrap();
        for nonsense in [&[0xff, 0x00][..], b"", b"inn\n"] {
            fs::write(tmp.path().join("thing"), nonsense).unwrap();
            for usual in [false, true] {
                assert_eq!(open(Some(tmp.path()), usual).yes(), usual);
            }
        }
    }
}
