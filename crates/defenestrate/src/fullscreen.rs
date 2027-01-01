//! A window that fills the screen, because you or its app asked for that.
//!
//! You walk right up to it: it stays where it hangs, and the camera stands where its
//! picture covers the view. It fills the screen only while it, or a dialog of it, has
//! the keyboard. So whatever takes that away for good ends this too.

use crate::{
    app::{App, Id, Subject},
    render::{Contents, Leaf, mesh::rgb, surface::Flat},
    ticks,
    windows::{AppWindow, Spot},
};
use defenestrate_world::{monitor::Monitor, room::Place};
use glam::Vec2;
use smithay::wayland::shell::xdg::ToplevelSurface;
use std::time::{Duration, Instant};

/// How long an app has to draw at its new size before everything around it goes
/// black regardless.
const PATIENCE: Duration = Duration::from_millis(500);
/// How long a caption says how to get back.
const HINT: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct Fullscreen {
    filling: Option<Filling>,
    /// The window you let go of last. It counts while you still glide back from it.
    left: Option<Id>,
    /// The app under the mouse would rather not see that.
    pub no_mouse: bool,
}

struct Filling {
    id: Id,
    since: Instant,
    /// What it fills: the picture, as dense as the display.
    screen: Monitor,
    /// You have arrived. There is nothing but black around it from now on.
    there: bool,
    /// Messages came that you have yet to see.
    missed: bool,
}

/// What fills the screen.
impl App {
    /// The window that fills the screen, if one does.
    pub fn filling(&self) -> Option<&AppWindow> {
        let id = self.fullscreen.filling.as_ref()?.id;
        let root = self.root(self.focused()?);
        (root.id == id).then_some(root)
    }

    /// Whether this is the window that fills the screen, or a dialog of it.
    pub fn fills(&self, window: &AppWindow) -> bool {
        let filling = self.filling();
        filling.is_some_and(|filling| filling.id == self.root(window).id)
    }

    /// The screen that this window, or the one it is a dialog of, fills.
    pub fn filled_by(&self, window: &AppWindow) -> Option<Monitor> {
        let filling = self.fullscreen.filling.as_ref()?;
        self.fills(window).then_some(filling.screen)
    }

    /// Whether its app should know that it is fullscreen. On a display of its own it
    /// fills that anyway, so there it only has to ask.
    pub fn is_fullscreen(&self, window: &AppWindow) -> bool {
        match window.spot {
            Spot::Over(_) => false,
            Spot::Display(_) => window.wishes,
            _ => self.fills(window),
        }
    }

    /// Whether you see nothing but that window.
    pub fn nothing_else(&self) -> bool {
        let there = self.fullscreen.filling.as_ref().is_some_and(|f| f.there);
        there && self.filling().is_some()
    }

    fn whole_view(&self) -> Monitor {
        Monitor::new(self.view, self.monitor.scale)
    }
}

/// Into it, and out again.
impl App {
    /// You want this window to fill the screen. `uv` is where the mouse will be.
    pub fn fill(&mut self, id: Id, uv: Vec2) {
        let Some(window) = self.window(id) else {
            self.notice("There is nothing in it yet");
            return;
        };
        let root = self.root(window);
        match root.spot {
            Spot::Display(display) => {
                let number = self.displays.number(display);
                self.notice(format!("It fills display {number} already"));
            }
            Spot::Wall(_) => {
                let root = root.id;
                if self.holding_up() {
                    self.lower();
                }
                self.select(id, uv, false);
                self.begin_filling(root);
            }
            Spot::Carried | Spot::Tablet | Spot::Over(_) => {}
        }
    }

    /// The same for the one you type in, or back to how it was.
    pub fn toggle_filling(&mut self) {
        if self.filling().is_some() {
            self.stop_filling();
        } else if let Some(window) = self.focused() {
            self.fill(window.id, self.cursor);
        }
    }

    /// The window you let go of a moment ago, while you still glide back.
    pub fn just_left(&self) -> Option<Id> {
        let gliding = self.focus.on().is_none() && self.focus.gliding() && self.trip.is_none();
        self.fullscreen.left.filter(|_| gliding)
    }

    /// You let go of whatever you had.
    pub fn letting_go(&mut self) {
        self.fullscreen.left = self.focused().map(|window| window.id);
    }

    /// The window you type in, or the one it is a dialog of, fills the screen.
    fn begin_filling(&mut self, id: Id) {
        let Some(Subject::Window(focused)) = self.focus.on().copied() else {
            return;
        };
        if let Some(window) = self.window_mut(id) {
            window.wishes = false;
        }
        self.fullscreen.filling = Some(Filling {
            id,
            since: ticks::now(),
            screen: self.whole_view(),
            there: false,
            missed: false,
        });
        if !self.focus.snapped()
            && let Some(window) = self.window(focused)
        {
            let view = self.facing(window);
            self.focus
                .snap(Subject::Window(focused), &self.camera, view);
        }
        self.keep_snapped();
        // Every time, as an app that fills the screen can look like anything: a lock,
        // for one.
        self.notice_for(self.way_back(), HINT);
    }

    pub fn way_back(&self) -> String {
        format!("{} takes you back", self.held.release_key().name())
    }

    /// It is a window on the wall again. You still type in it.
    pub fn stop_filling(&mut self) {
        self.forget_filling();
        self.keep_snapped();
    }

    fn forget_filling(&mut self) {
        let Some(filling) = self.fullscreen.filling.take() else {
            return;
        };
        let hint = self.way_back();
        self.notice.take_if(|(text, _)| *text == hint);
        if filling.missed {
            self.raise_beeper();
        }
        self.stale = true;
    }

    /// Notice if something else has taken the keyboard, and whether you have arrived.
    /// Call before every picture.
    pub fn watch_filling(&mut self) {
        let Some(filling) = &self.fullscreen.filling else {
            return;
        };
        let (since, there, full) = (filling.since, filling.there, filling.screen.filled());
        let Some(window) = self.filling() else {
            return self.forget_filling();
        };
        let drawn = window.picture.is_some() && window.pixels() == full;
        let there = there || (!self.focus.gliding() && (drawn || ticks::since(since) >= PATIENCE));
        if let Some(filling) = &mut self.fullscreen.filling {
            filling.there = there;
        }
    }

    /// Whether you are on your way there.
    pub fn arriving(&self) -> bool {
        self.fullscreen.filling.as_ref().is_some_and(|f| !f.there)
    }

    /// The picture has another size, and has kept it for a moment.
    pub fn refill(&mut self) {
        let screen = self.whole_view();
        if let Some(filling) = &mut self.fullscreen.filling {
            filling.screen = screen;
        }
    }

    /// A message beeped that the beeper does not come up for now.
    pub fn miss_message(&mut self) {
        if self.filling().is_some()
            && let Some(filling) = &mut self.fullscreen.filling
        {
            filling.missed = true;
        }
    }
}

/// What apps ask for.
impl App {
    /// An app wants this window to fill the screen. It does if you type in it. If not,
    /// it does once you click it.
    pub fn wish_fullscreen(&mut self, toplevel: &ToplevelSurface) {
        let Some(window) = self.windows.iter().find(|w| w.toplevel() == toplevel) else {
            return;
        };
        let (id, spot) = (window.id, window.spot);
        let yours = self.focused().is_some_and(|w| self.root(w).id == id);
        match spot {
            Spot::Over(_) | Spot::Tablet => {}
            // Behind a slip you would miss what says so.
            Spot::Wall(_) if yours && !self.outside() && !self.slip_up() => {
                if self.filling().is_none() {
                    self.begin_filling(id);
                }
            }
            Spot::Wall(_) | Spot::Carried | Spot::Display(_) => {
                if let Some(window) = self.window_mut(id) {
                    window.wishes = true;
                }
            }
        }
        self.answer(id, toplevel);
    }

    /// And no longer.
    pub fn unwish_fullscreen(&mut self, toplevel: &ToplevelSurface) {
        let window = self.windows.iter_mut().find(|w| w.toplevel() == toplevel);
        let Some(window) = window else {
            return;
        };
        window.wishes = false;
        let id = window.id;
        if self.filling().is_some_and(|filling| filling.id == id) {
            self.stop_filling();
        }
        self.answer(id, toplevel);
    }

    /// It gets an answer, whatever that is.
    fn answer(&mut self, id: Id, toplevel: &ToplevelSurface) {
        let told = self.fit_window(id);
        if !told && toplevel.is_initial_configure_sent() {
            toplevel.send_configure();
        }
        self.stale = true;
    }

    /// You click a window whose app asked before.
    pub fn grant_wish(&mut self, id: Id) {
        let wishes = self.window(id).map(|window| self.root(window));
        if let Some(window) = wishes.filter(|w| w.wishes && matches!(w.spot, Spot::Wall(_))) {
            self.begin_filling(window.id);
        }
    }
}

/// How it looks.
impl App {
    /// The dialogs of the window that fills the screen. They are in front of a screen
    /// that you cannot step back from, as at the desk.
    pub fn dialogs_on_screen(&self) -> Vec<Leaf> {
        let Some(filling) = self.filling() else {
            return Vec::new();
        };
        let dialogs = self.hung().filter(|w| w.id != filling.id && self.fills(w));
        let leaf = |window: &AppWindow| Leaf {
            quad: self.face(window).quad(),
            texture: window.picture.as_ref().and_then(Flat::id),
            framed: true,
        };
        dialogs.map(leaf).collect()
    }

    /// All there is to draw while you see nothing but that window.
    pub fn filling_contents(&self) -> Contents {
        let mut contents = Contents {
            light: self.light(),
            outside: true,
            ..Contents::default()
        };
        let Some(window) = self.filling() else {
            return contents;
        };
        // Far beyond the edges of the view.
        let place = self.place(window);
        let black = Place {
            size: place.size * 10.0,
            ..place
        };
        contents.props.fill(&black, rgb(0x000000));
        contents.screens.push((
            self.face(window).quad(),
            window.picture.as_ref().and_then(Flat::id),
        ));
        contents.leaves = self.dialogs_on_screen();
        for member in self.hung().filter(|w| self.fills(w)) {
            contents
                .leaves
                .extend(self.menu_leaves(member, self.camera.at));
        }
        self.beeper_contents(&mut contents);
        self.walkman_contents(&mut contents, &self.camera);
        contents
    }
}
