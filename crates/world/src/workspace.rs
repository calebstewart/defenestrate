//! Workspaces: rooms that are not directories, where windows hang as you like.
//! Nothing here, and nothing about them, is on disk.

use std::path::{Path, PathBuf};

/// A room with nothing but walls for windows. It has a portal gun of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Workspace(u8);

/// The colour of each one's gun, the first being number 1. None is like the
/// home gun, nor like the outline of what you aim at.
const COLOURS: [u32; 5] = [0xefb52c, 0x4c9f52, 0x3d6be0, 0xd2362c, 0x566270];

impl Workspace {
    /// All there are, in the order they hang on the rack.
    pub fn all() -> impl ExactSizeIterator<Item = Workspace> {
        (0..COLOURS.len()).map(|i| Workspace(i as u8))
    }

    /// The one by this number, if there is one.
    pub fn numbered(number: u32) -> Option<Workspace> {
        Workspace::all().find(|workspace| workspace.number() == number)
    }

    /// Counting from 1.
    pub fn number(self) -> u32 {
        self.0 as u32 + 1
    }

    pub fn colour(self) -> u32 {
        COLOURS[self.0 as usize]
    }
}

/// Which room it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RoomId {
    Dir(PathBuf),
    Workspace(Workspace),
    /// Over your home. No window hangs there.
    Roof,
    /// The server room, behind a door at home.
    Servers,
}

impl RoomId {
    /// Its directory, if it is one.
    pub fn dir(&self) -> Option<&Path> {
        match self {
            RoomId::Dir(path) => Some(path),
            RoomId::Workspace(_) | RoomId::Roof | RoomId::Servers => None,
        }
    }

    /// Whether windows hang on its walls.
    pub fn hangs_windows(&self) -> bool {
        !matches!(self, RoomId::Roof | RoomId::Servers)
    }

    pub fn workspace(&self) -> Option<Workspace> {
        match self {
            RoomId::Dir(_) | RoomId::Roof | RoomId::Servers => None,
            RoomId::Workspace(workspace) => Some(*workspace),
        }
    }

    /// Whether it is this directory.
    pub fn is(&self, dir: &Path) -> bool {
        self.dir() == Some(dir)
    }
}

impl From<PathBuf> for RoomId {
    fn from(path: PathBuf) -> RoomId {
        RoomId::Dir(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_has_a_number_and_a_colour() {
        let all: Vec<_> = Workspace::all().collect();
        for (i, one) in all.iter().enumerate() {
            assert_eq!(one.number(), i as u32 + 1);
            assert_eq!(Workspace::numbered(one.number()), Some(*one));
            assert!(all[..i].iter().all(|other| other.colour() != one.colour()));
        }
        assert_eq!(Workspace::numbered(0), None);
        assert_eq!(Workspace::numbered(all.len() as u32 + 1), None);
    }
}
