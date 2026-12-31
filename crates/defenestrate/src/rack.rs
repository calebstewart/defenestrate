//! The rack at home, where the workspaces' guns hang.

use crate::{
    app::{Aimed, App},
    render::{Contents, home as draw},
    sound::Noise,
    windows::Spot,
};
use defenestrate_world::{
    gun::Gun,
    hands::Item,
    workspace::{RoomId, Workspace},
};

impl App {
    /// How many windows hang in a workspace.
    fn windows_in(&self, workspace: Workspace) -> usize {
        let room = RoomId::Workspace(workspace);
        let windows = self.windows.iter();
        let hang = windows.filter(|w| w.room == room && matches!(w.spot, Spot::Wall(_)));
        hang.count()
    }

    /// Take a gun off the rack, or hang it back. That changes nothing about
    /// its workspace.
    pub fn use_rack(&mut self, workspace: Workspace) {
        let Some(home) = &self.room.home else {
            return;
        };
        let row = home.rack.row(workspace).centre;
        let gun = Item::Gun(Gun::Workspace(workspace));
        if self.guns.contains(&workspace) {
            self.guns.retain(|gun| *gun != workspace);
            self.hands.give_up(gun);
            self.hear(Noise::Hang, row);
            let number = workspace.number();
            self.notice(format!("Workspace gun {number} is back on the rack"));
        } else {
            self.guns.push(workspace);
            self.guns.sort();
            self.hear(Noise::PickUp, row);
            self.take(gun);
        }
        self.stale = true;
    }

    /// What a click on the rack would do.
    pub fn rack_hint(&self, aimed: &Option<Aimed>) -> Option<String> {
        let Some(Aimed::Rack(workspace)) = aimed else {
            return None;
        };
        let number = workspace.number();
        let count = match self.windows_in(*workspace) {
            0 => "no windows".into(),
            1 => "1 window".into(),
            n => format!("{n} windows"),
        };
        let what = if self.guns.contains(workspace) {
            "put its gun back"
        } else {
            "take the gun"
        };
        Some(format!("Workspace {number}: {count}. Click to {what}"))
    }

    pub fn rack_contents(&self, contents: &mut Contents) {
        let Some(home) = &self.room.home else {
            return;
        };
        draw::rack(&mut contents.props, &home.rack);
        for workspace in Workspace::all() {
            let taken = self.guns.contains(&workspace);
            let windows = self.windows_in(workspace);
            draw::rack_row(&mut contents.props, &home.rack, workspace, taken, windows);
        }
    }
}
