//! Where windows hang, the menus and dialogs that come with them, and picking
//! them up, hanging them elsewhere and throwing them out.

use crate::{
    app::{Aimed, App, Id, Subject},
    desk::ON_GLASS,
    displays::DisplayId,
    launcher::{Cargo, framed},
    luggage::Place as Placing,
    render::{FRAME, HANG, Leaf, leaf_edge, surface},
    sound::Noise,
    tablet, ticks,
    x11::Behind,
};
use defenestrate_world::{
    aim::{Hit, aim, along},
    carry::{Flight, IN_FRONT},
    hands::Item,
    monitor::{metres_per_pixel, shrunk, shrunk_to_fill},
    room::{HEIGHT, Place},
    workspace::RoomId,
};
use glam::{Vec2, Vec3, vec2};
use smithay::{
    desktop::{
        PopupKind, PopupManager, PopupUngrabStrategy, Window, utils::bbox_from_surface_tree,
    },
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel::State,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Rectangle, SERIAL_COUNTER, Size},
    wayland::{
        compositor::with_states,
        shell::xdg::{ToplevelSurface, XdgToplevelSurfaceData},
    },
};
use std::time::{Duration, Instant};

/// How long an app has to close before its window is hung up again.
const PATIENCE: Duration = Duration::from_millis(1500);
/// How far menus stand out from their window, and from each other: enough to
/// clear its frame.
const MENU: f32 = 0.08;
const MENU_STEP: f32 = 0.01;
/// How far a dialog stands out from a monitor, which you sit close to.
const OFF_SCREEN: f32 = 0.03;

/// Where a window is in its room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    /// In one of the room's spots, by number. Past the last they start over, in
    /// front of what hangs there.
    Wall(usize),
    /// A dialog, in front of the window it belongs to.
    Over(Id),
    /// In your hands if they hold it, and else in your bag. A prompt may still be
    /// on its way to your hands.
    Carried,
    /// On the tablet.
    Tablet,
    /// On a display, and on its monitor at home.
    Display(DisplayId),
}

pub struct AppWindow {
    pub id: Id,
    /// The process it belongs to.
    pub pid: Option<u32>,
    /// The room it is in.
    pub room: RoomId,
    pub spot: Spot,
    pub window: Window,
    pub picture: Option<surface::Flat>,
    /// The last picture before the app took it down, as most do on closing.
    last: Option<surface::Flat>,
    /// The size of the latest picture, in the window's pixels. Until there is
    /// one, the size we asked for.
    size: Vec2,
    /// What we told its app last.
    told: Told,
    /// Its app would like to be fullscreen, and has yet to hear that it is. On a
    /// display of its own it stays so for as long as its app likes.
    pub wishes: bool,
    /// It only asks something, and is as large as it likes, as dialogs are.
    pub prompt: bool,
    /// Its menus, the lowest first.
    pub menus: Vec<Menu>,
    /// The app has drawn since the pictures were made.
    pub changed: bool,
    pub opened: Instant,
    /// It has had something to show.
    pub seen: bool,
    /// When you last had it in front of you to type in.
    pub used: Instant,
    /// When you asked for it yourself.
    pub asked: Option<Instant>,
    /// The room it was opened from, if that is another.
    pub from: Option<RoomId>,
    /// When we asked it to close.
    pub thrown: Option<Instant>,
    /// Its app has not answered since we last asked whether it is there.
    pub silent: bool,
    /// Its app needs X11, so it comes from the satellite.
    pub behind: Option<Behind>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Told {
    /// The size we asked for, unless it chooses.
    size: Option<Vec2>,
    /// How densely to draw.
    scale: f32,
    fullscreen: bool,
}

pub struct Menu {
    surface: WlSurface,
    /// In the window's pixels, from the top left of the window proper.
    pub at: Rectangle<i32, Logical>,
    pub picture: surface::Flat,
}

impl AppWindow {
    pub fn toplevel(&self) -> &ToplevelSurface {
        self.window.toplevel().expect("we only make Wayland ones")
    }

    pub fn title(&self) -> String {
        self.own_title().unwrap_or_else(|| "That window".into())
    }

    /// What its app calls it.
    pub fn own_title(&self) -> Option<String> {
        with_states(self.toplevel().wl_surface(), |states| {
            let data = states.data_map.get::<XdgToplevelSurfaceData>()?;
            data.lock().ok()?.title.clone()
        })
    }

    /// Its size in its own pixels, never zero. While the app shows nothing, that
    /// of its last picture, or the size we asked for.
    pub fn pixels(&self) -> Vec2 {
        let size = self.window.geometry().size;
        if size.is_empty() {
            self.size
        } else {
            vec2(size.w as f32, size.h as f32)
        }
    }

    /// Ask it to be this large, in its own pixels, or let it choose, and say whether that
    /// is all of a screen.
    fn ask_size(&self, size: Option<Vec2>, fullscreen: bool) {
        let toplevel = self.toplevel();
        toplevel.with_pending_state(|state| {
            state.size = size.map(|size| (size.x as i32, size.y as i32).into());
            // Tiled windows fill their size exactly, with no rounded corners.
            for edge in EDGES {
                if size.is_some() {
                    state.states.set(edge);
                } else {
                    state.states.unset(edge);
                }
            }
            if fullscreen {
                state.states.set(State::Fullscreen);
            } else {
                state.states.unset(State::Fullscreen);
            }
        });
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }

    /// Everything the mouse can reach: the window and its menus, in the
    /// window's (0, 0) to (1, 1) coordinates.
    fn reach(&self) -> (Vec2, Vec2) {
        let pixels = self.pixels();
        self.menus
            .iter()
            .fold((Vec2::ZERO, Vec2::ONE), |(a, b), menu| {
                let from = vec2(menu.at.loc.x as f32, menu.at.loc.y as f32);
                let size = vec2(menu.at.size.w as f32, menu.at.size.h as f32);
                (a.min(from / pixels), b.max((from + size) / pixels))
            })
    }
}

/// The part of a popup that is not shadow. Apps may leave it unsaid.
fn proper(popup: &PopupKind) -> Rectangle<i32, Logical> {
    let said = popup.geometry();
    if said.is_empty() {
        bbox_from_surface_tree(popup.wl_surface(), (0, 0))
    } else {
        said
    }
}

impl App {
    pub fn window(&self, id: Id) -> Option<&AppWindow> {
        self.windows.iter().find(|w| w.id == id)
    }

    pub fn window_mut(&mut self, id: Id) -> Option<&mut AppWindow> {
        self.windows.iter_mut().find(|w| w.id == id)
    }

    /// The windows in this room, on the walls or in your hands.
    pub fn here(&self) -> impl Iterator<Item = &AppWindow> {
        self.windows.iter().filter(|w| w.room == self.room.id)
    }

    /// The windows to see on this room's walls.
    pub fn hung(&self) -> impl Iterator<Item = &AppWindow> {
        self.here().filter(|window| {
            let drawn = window.picture.is_some() || matches!(window.spot, Spot::Wall(_));
            drawn && !matches!(self.root(window).spot, Spot::Carried | Spot::Tablet)
        })
    }

    /// The window a dialog belongs to in the end, or a window itself.
    pub fn root<'a>(&'a self, window: &'a AppWindow) -> &'a AppWindow {
        let mut at = window;
        // Bounded, in case an app manages to make a circle.
        for _ in 0..16 {
            match at.spot {
                Spot::Over(parent) => match self.window(parent) {
                    Some(parent) => at = parent,
                    None => break,
                },
                _ => break,
            }
        }
        at
    }

    fn is_taken(&self, room: &RoomId, slot: usize) -> bool {
        let gate = self.gate.as_ref().filter(|gate| gate.room == *room);
        let wanted = Spot::Wall(slot);
        let behind = if *room == self.room.id {
            slot % self.room.slots.len().max(1)
        } else {
            slot
        };
        gate.is_some_and(|gate| gate.covers.contains(&behind))
            || self.is_promised(room, wanted)
            || self
                .windows
                .iter()
                .any(|w| w.room == *room && w.spot == wanted)
    }

    /// The first spot in a room that no window has taken. If all of this one's
    /// are, it is in front of the window you look at.
    pub fn free_slot(&self, room: &RoomId) -> usize {
        let first = (0..)
            .find(|slot| !self.is_taken(room, *slot))
            .expect("there are more numbers than windows");
        if *room == self.room.id && first >= self.room.slots.len() {
            self.hanging_spot().0
        } else {
            first
        }
    }

    /// Hang nothing in front of another window here while there is a spot free.
    /// A room has fewer once its lift goes.
    pub fn tidy(&mut self) {
        let here = self.room.id.clone();
        for index in 0..self.windows.len() {
            let window = &self.windows[index];
            let extra = matches!(window.spot, Spot::Wall(slot) if slot >= self.room.slots.len());
            if window.room == here && extra {
                let slot = self.free_slot(&here);
                if slot < self.room.slots.len() {
                    self.windows[index].spot = Spot::Wall(slot);
                }
            }
        }
        self.move_cards(|app, slot| {
            let free = app.free_slot(&app.room.id);
            (slot >= app.room.slots.len() && free < app.room.slots.len()).then_some(free)
        });
        self.close_ranks();
    }

    /// Something left the wall: what hung in front of it moves back.
    pub fn close_ranks(&mut self) {
        let here = self.room.id.clone();
        let count = self.room.slots.len();
        if count == 0 {
            return;
        }
        let back = |app: &App, slot: usize| {
            let nearer = (1..).map_while(|by| slot.checked_sub(by * count));
            nearer.take_while(|slot| !app.is_taken(&here, *slot)).last()
        };
        // The one furthest back goes first.
        let mut hung: Vec<(usize, usize)> = (self.windows.iter().enumerate())
            .filter(|(_, w)| w.room == here)
            .filter_map(|(index, w)| match w.spot {
                Spot::Wall(slot) => Some((slot, index)),
                _ => None,
            })
            .collect();
        hung.sort();
        for (slot, index) in hung {
            if let Some(slot) = back(self, slot) {
                self.windows[index].spot = Spot::Wall(slot);
            }
        }
        self.move_cards(back);
    }

    /// A numbered spot, however many the room has.
    pub fn slot(&self, slot: usize) -> Place {
        let slots = &self.room.slots;
        if slots.is_empty() {
            // On the roof nothing hangs.
            return self.room.outside;
        }
        let in_front = slot / slots.len();
        slots[slot % slots.len()].raised(in_front as f32 * 0.15)
    }

    /// Where a window hangs, at the size the app chose to be.
    pub fn place(&self, window: &AppWindow) -> Place {
        let root = self.root(window);
        let mut place = self.spot_of(root);
        let mut depth = 0;
        let mut at = window;
        while at.id != root.id && depth < 16 {
            depth += 1;
            match at.spot {
                Spot::Over(parent) => at = self.window(parent).unwrap_or(root),
                _ => break,
            }
        }
        let step = match root.spot {
            _ if self.fills(root) => OFF_SCREEN,
            Spot::Display(_) => OFF_SCREEN,
            _ => IN_FRONT,
        };
        place = place.raised(depth as f32 * step);
        place.size = window.pixels() * self.metres_per_pixel(window);
        place
    }

    /// The spot this hangs in, or would. Not for dialogs.
    fn spot_of(&self, root: &AppWindow) -> Place {
        match root.spot {
            Spot::Wall(slot) => self.slot(slot),
            // As you see it once it is raised.
            Spot::Tablet | Spot::Carried => tablet::SCREEN,
            Spot::Display(id) => match self.displays.place(id) {
                Some(place) => place.raised(ON_GLASS),
                None => self.slot(0),
            },
            Spot::Over(_) => self.slot(0),
        }
    }

    /// The size in metres of something this many app pixels large, in a spot of
    /// size `spot` on a wall.
    pub fn hung_size(&self, spot: Vec2, pixels: Vec2) -> Vec2 {
        pixels * metres_per_pixel(spot, self.monitor.window(), pixels)
    }

    /// The size a window should have in this spot, in app pixels. On a display it
    /// fills that, and anywhere else it is the same.
    pub fn usual(&self, spot: Spot) -> Vec2 {
        let display = match spot {
            Spot::Display(id) => self.displays.monitor(id),
            _ => None,
        };
        display.map_or_else(|| self.monitor.window(), |monitor| monitor.filled())
    }

    /// How densely a window draws: pixels per app pixel.
    pub fn scale_of(&self, window: &AppWindow) -> f32 {
        if let Some(screen) = self.filled_by(window) {
            return screen.sharpest();
        }
        let display = self
            .display_of(window)
            .and_then(|id| self.displays.monitor(id));
        display.map_or(self.scale, |monitor| monitor.sharpest())
    }

    /// Tell apps whose windows should be another size, or drawn at another scale,
    /// than they were told.
    pub fn fit_windows(&mut self) {
        for index in 0..self.windows.len() {
            self.fit(index);
        }
    }

    /// The same for one. True if there was anything to tell.
    pub fn fit_window(&mut self, id: Id) -> bool {
        let index = self.windows.iter().position(|w| w.id == id);
        index.is_some_and(|index| self.fit(index))
    }

    fn fit(&mut self, index: usize) -> bool {
        let window = &self.windows[index];
        let scale = self.scale_of(window);
        let fullscreen = self.is_fullscreen(window);
        let filled = self.filled_by(window).map(|screen| screen.filled());
        let size = match window.spot {
            // Dialogs choose their own size.
            Spot::Over(_) => None,
            _ if window.prompt && filled.is_none() => None,
            spot => Some(filled.unwrap_or_else(|| self.usual(spot))),
        };
        let told = Told {
            size,
            scale,
            fullscreen,
        };
        let before = window.told;
        if before == told {
            return false;
        }
        // The satellite goes by the scale it knows when it hears of a size, and
        // leaves an X11 window as it is until then.
        let denser = before.scale != scale;
        if denser {
            self.announce_scale(window);
        }
        if (before.size, before.fullscreen) != (size, fullscreen) {
            window.ask_size(size, fullscreen);
        } else if denser && window.behind.is_some() {
            window.toplevel().send_configure();
        }
        let window = &mut self.windows[index];
        window.told = told;
        window.changed = true;
        self.stale = true;
        true
    }

    /// How large one of a window's pixels is where it hangs. A dialog goes by
    /// its window, so that their text is alike, if it then fits the spot.
    pub fn metres_per_pixel(&self, window: &AppWindow) -> f32 {
        let root = self.root(window);
        let (spot, usual) = (self.spot_of(root).size, self.usual(root.spot));
        let of = |window: &AppWindow| metres_per_pixel(spot, usual, window.pixels());
        let largest = of(root).min(of(window));
        if self.fills(root) {
            // Nor may it be larger than that, as there is nowhere else to see it.
            let fits = (root.pixels() / window.pixels()).min_element();
            return largest.min(of(root) * fits);
        }
        largest
    }

    /// What you look at while you type in a window. On the tablet, in your hands, at the
    /// desk and while it fills the screen that is never a dialog itself, but always what it
    /// belongs to.
    pub fn faced<'a>(&'a self, window: &'a AppWindow) -> &'a AppWindow {
        let root = self.root(window);
        match root.spot {
            _ if self.fills(root) => root,
            Spot::Tablet | Spot::Carried | Spot::Display(_) => root,
            _ => window,
        }
    }

    /// How many real pixels a window covers once you have snapped to it.
    pub fn seen_pixels(&self, window: &AppWindow) -> Vec2 {
        let (faced, scale) = (self.faced(window), self.scale_of(window));
        let smaller = self.metres_per_pixel(window) / self.metres_per_pixel(faced);
        let drawn = faced.pixels() * scale;
        let shrunk = if self.fills(faced) {
            shrunk_to_fill(drawn, scale, self.view_size())
        } else {
            shrunk(drawn, self.view_size())
        };
        window.pixels() * scale * smaller * shrunk
    }

    /// The window's face, which hangs a little off the wall.
    pub fn face(&self, window: &AppWindow) -> Place {
        let place = self.place(window);
        let root = self.root(window);
        if self.faced(window).id != window.id {
            // You cannot step back from a screen to see a dialog sharply, so
            // that is smaller by as much as it is nearer.
            let screen = self.face(root);
            let eye = self.facing(root).at;
            let by = (place.centre - self.spot_of(root).centre).dot(place.normal());
            let size = place.size;
            let mut face = Place { size, ..screen };
            if self.fills(root) {
                // On whole pixels: in the middle it may be half of one off.
                let scale = self.scale_of(root);
                let drawn = |window: &AppWindow| (window.pixels() * scale).round();
                let odd = (drawn(root) - drawn(window)).rem_euclid(Vec2::splat(2.0));
                let half = odd.round() % 2.0 * 0.5 * screen.size / drawn(root);
                face.centre += screen.right() * half.x - Vec3::Y * half.y;
            }
            return face.nearer(eye, by);
        }
        match root.spot {
            Spot::Display(_) => place,
            _ => place.raised(HANG),
        }
    }

    pub fn add_window(&mut self, toplevel: ToplevelSurface, pid: Option<u32>) {
        let here = self.room.id.clone();
        let behind = self.x11.is_satellite(pid).then(Behind::new);
        // Whose that is we hear later.
        let pid = pid.filter(|_| behind.is_none());
        let from = pid.and_then(|pid| self.room_of(pid));
        let Placing {
            card,
            room,
            spot,
            asked,
        } = self.place_for(pid, &from, self.next_id);
        let window = AppWindow {
            id: self.next_id,
            pid,
            room,
            spot,
            window: Window::new_wayland_window(toplevel),
            picture: None,
            last: None,
            size: self.monitor.window(),
            told: Told {
                size: Some(self.monitor.window()),
                scale: self.scale,
                fullscreen: false,
            },
            wishes: false,
            prompt: false,
            menus: Vec::new(),
            changed: false,
            opened: ticks::now(),
            seen: false,
            used: ticks::now(),
            asked,
            from: from.filter(|from| *from != here),
            thrown: None,
            silent: false,
            behind,
        };
        let id = window.id;
        self.next_id += 1;
        // The same wherever it goes, but for a display of its own.
        window.ask_size(Some(self.monitor.window()), false);
        self.windows.push(window);
        if let Some(card) = card {
            self.claim(card, id);
        }
    }

    /// A window says it is another's dialog: hang it in front, at whatever size
    /// it likes. It may say so long after it opened.
    pub fn adopt(&mut self, dialog: &ToplevelSurface) {
        let find = |surface: &WlSurface| {
            let mut windows = self.windows.iter();
            windows.position(|w| w.toplevel().wl_surface() == surface)
        };
        let Some(child) = find(dialog.wl_surface()) else {
            return;
        };
        let Some(parent) = dialog.parent().as_ref().and_then(find) else {
            return;
        };
        let (id, room) = (self.windows[parent].id, self.windows[parent].room.clone());
        // Never in front of itself, however roundabout.
        if self.root(&self.windows[parent]).id == self.windows[child].id {
            return;
        }
        // An app that runs already may ask you something first.
        let own = self.windows[child].id;
        if !self.give_back(own) {
            self.drop_card(own);
        }
        self.mistook(own);
        if self.focused().is_some_and(|w| self.root(w).id == own) {
            // It goes where you may not be.
            self.release();
        }
        // Its own dialogs come along.
        let family: Vec<Id> = (self.windows.iter())
            .filter(|w| self.root(w).id == own)
            .map(|w| w.id)
            .collect();
        for window in &mut self.windows {
            if family.contains(&window.id) {
                window.room = room.clone();
            }
        }
        let window = &mut self.windows[child];
        let hung = matches!(window.spot, Spot::Wall(_));
        let late = window.seen && window.picture.is_some();
        window.spot = Spot::Over(id);
        window.told.size = None;
        window.told.fullscreen = false;
        window.wishes = false;
        window.ask_size(None, false);
        if hung {
            self.close_ranks();
        }
        self.no_news(own);
        self.stale = true;
        if late {
            self.asks_over(own, id);
        }
    }

    /// Make new pictures of what changed.
    pub fn picture_windows(&mut self) -> anyhow::Result<()> {
        let mut opened = Vec::new();
        let mut moved = false;
        let seen = |w: &AppWindow| w.room == self.room.id || self.display_of(w).is_some();
        let looks: Vec<Option<f32>> = (self.windows.iter())
            .map(|w| seen(w).then(|| self.scale_of(w)))
            .collect();
        for (window, scale) in self.windows.iter_mut().zip(looks) {
            // Out of sight they rest.
            let Some(scale) = scale.filter(|_| std::mem::take(&mut window.changed)) else {
                continue;
            };
            let old = window.picture.take();
            let new = old.is_none();
            let surface = window.toplevel().wl_surface().clone();
            let geometry = window.window.geometry();
            let look = surface::Look {
                scale,
                opaque: true,
            };
            if geometry.is_empty() {
                window.last = old.or(window.last.take());
            } else {
                window.picture =
                    surface::flatten(&mut self.renderer, &surface, geometry, look, old)?;
                window.size = window.pixels();
            }
            if new && window.picture.is_some() {
                opened.push(window.id);
            }

            let mut old = std::mem::take(&mut window.menus);
            let before: Vec<_> = old.iter().map(|m| (m.surface.clone(), m.at)).collect();
            let popups: Vec<_> = PopupManager::popups_for_surface(&surface).collect();
            // Smithay lists the topmost first.
            for (popup, location) in popups.iter().rev() {
                let geometry = proper(popup);
                let same = old.iter().position(|m| m.surface == *popup.wl_surface());
                let old = same.map(|i| old.swap_remove(i).picture);
                let look = surface::Look {
                    opaque: false,
                    ..look
                };
                let picture =
                    surface::flatten(&mut self.renderer, popup.wl_surface(), geometry, look, old)?;
                // The location is that of the part that is not shadow, if the
                // app said which part that is.
                let said = !popup.geometry().is_empty();
                let offset = if said { (0, 0).into() } else { geometry.loc };
                if let Some(picture) = picture {
                    window.menus.push(Menu {
                        surface: popup.wl_surface().clone(),
                        at: Rectangle::new(*location + offset, geometry.size),
                        picture,
                    });
                }
            }
            let after = window.menus.iter().map(|m| (&m.surface, m.at));
            moved |= !after.eq(before.iter().map(|(surface, at)| (surface, *at)));
        }
        for id in opened {
            self.opened(id);
        }
        if moved {
            // Menus come and go under a mouse that has not moved.
            self.point();
        }
        Ok(())
    }

    /// A window has something to show for the first time.
    pub fn opened(&mut self, id: Id) {
        if self.is_unsure(id) {
            return;
        }
        let carded = self.has_card(id);
        if let Some(window) = self.window_mut(id)
            && !std::mem::replace(&mut window.seen, true)
            && window.spot == Spot::Carried
            && !carded
        {
            return self.arrived(id);
        }
        if self.window(id).is_some_and(|w| w.spot == Spot::Tablet) {
            if self.focus.on() == Some(&Subject::Raised) {
                self.select(id, Vec2::splat(0.5), true);
            }
            return;
        }
        if let Some(Spot::Over(parent)) = self.window(id).map(|w| w.spot) {
            self.asks_over(id, parent);
        }
    }

    /// You see this dialog in front of that window from now on.
    fn asks_over(&mut self, id: Id, parent: Id) {
        if self.window(parent).is_some_and(|w| w.thrown.is_some()) {
            // It would like a word before it goes.
            if self.packing() {
                self.stay_for(parent);
            } else if self.shutting() {
                self.stay_on_for(parent);
            } else {
                self.not_thrown(parent);
            }
        }
        if self.focused().is_some_and(|w| w.id == parent) {
            self.select(id, Vec2::splat(0.5), !self.focus.snapped());
        }
    }

    pub fn close_window(&mut self, toplevel: &ToplevelSurface) {
        let gone = |w: &AppWindow| w.toplevel() == toplevel;
        let Some(index) = self.windows.iter().position(gone) else {
            return;
        };
        let id = self.windows[index].id;
        if self.focused().is_some_and(|w| w.id == id) {
            match self.windows[index].spot {
                Spot::Over(parent) if self.window(parent).is_some() => {
                    let standing = !self.focus.snapped();
                    self.select(parent, Vec2::splat(0.5), standing);
                }
                _ => self.release(),
            }
        }

        let held = self.in_hand() == Some(id);
        let window = &self.windows[index];
        let (carried, title) = (window.spot == Spot::Carried, window.title());
        let coming = self.is_coming_up(id);
        // By now the app may have taken its picture down, and its size with it.
        let from = match window.spot {
            Spot::Wall(_) | Spot::Display(_) => {
                let place = Place {
                    size: window.size
                        * metres_per_pixel(
                            self.spot_of(window).size,
                            self.usual(window.spot),
                            window.size,
                        ),
                    ..self.face(window)
                };
                Some(match window.spot {
                    // A monitor has a frame of its own.
                    Spot::Display(_) => (place.quad(), framed(0.0)),
                    _ => (place.quad(), framed(FRAME)),
                })
            }
            Spot::Carried => {
                let size = if self.has_card(id) {
                    self.shape_of(id)
                } else {
                    window.size
                };
                let quad = if held {
                    Some(self.arms.hold(&self.camera, size))
                } else {
                    self.bagged_quad(id, size)
                        .filter(|_| window.seen && !coming)
                };
                quad.map(|quad| (quad, framed(leaf_edge(&quad))))
            }
            // The screen only goes dark.
            Spot::Tablet | Spot::Over(_) => None,
        };
        // An app may try a window before it opens the real one.
        let waits = window.thrown.is_none() && self.give_back(id);
        let face = self.take_face(id);
        let window = self.windows.remove(index);
        if carried && !waits {
            self.lose_window(id);
            if !held && window.seen && !self.outside() {
                self.notice(format!("{title} closed"));
            }
        }
        let picture = window.picture.or(window.last).map(Cargo::Window);
        if window.room == self.room.id
            && !waits
            && let (Some((from, build)), Some(cargo)) = (from, picture.or(face.map(Cargo::Card)))
        {
            // One that you threw is as loud from anywhere.
            self.sounds.throw(if window.thrown.is_some() {
                0.0
            } else {
                self.camera.at.distance(from.centre)
            });
            self.flights
                .push((Flight::new(from, build, &self.room), cargo));
        }
        self.close_ranks();
        // Dialogs outlive their window only by an app's mistake, or if that is another's.
        for index in 0..self.windows.len() {
            if self.windows[index].spot == Spot::Over(id) {
                if carried || self.windows[index].room == RoomId::Roof {
                    let orphan = &mut self.windows[index];
                    orphan.seen = true;
                    let id = orphan.id;
                    self.carry(id);
                    continue;
                }
                if self.windows[index].room == RoomId::Servers {
                    // No windows hang there.
                    let id = self.windows[index].id;
                    self.carry(id);
                    continue;
                }
                let slot = self.free_slot(&self.windows[index].room);
                self.windows[index].spot = Spot::Wall(slot);
            }
        }
        self.stale = true;
    }

    /// Take the window under the crosshair off the wall.
    pub fn pick_up(&mut self, id: Id) {
        self.stale = true;
        if self.pick_up_card(id) {
            self.sounds.play(Noise::PickUp);
            self.close_ranks();
            return;
        }
        let Some(window) = self.window(id) else {
            return;
        };
        // A dialog goes wherever its window does.
        let root = self.root(window).id;
        if let Some(window) = self.window_mut(root) {
            window.seen = true;
            self.sounds.play(Noise::PickUp);
            self.grab(root);
            self.close_ranks();
        }
    }

    /// Where the window in your hands would go, and the spot that is.
    pub fn hanging_spot(&self) -> (usize, Place) {
        let room = &self.room.id;
        let free = |slot| self.is_taken(room, slot);
        let slot = self.room.free_spot(&self.camera, free);
        // Only if a portal takes up all of the room.
        let slot = slot.unwrap_or(0);
        (slot, self.slot(slot))
    }

    /// Hang up what you hold, or put it on a monitor if you aim at one.
    pub fn put_down(&mut self) {
        if let Some(id) = self.in_hand() {
            match self.aimed() {
                _ if self.room.is_roof() => self.notice("There is no wall up here to hang it on"),
                Some(Aimed::Display(display)) => self.put_on_display(id, display),
                _ => self.hang_up(id),
            }
        }
    }

    /// Hang up a window you have with you. On the roof it stays in your hands.
    pub fn hang_up(&mut self, id: Id) {
        self.stale = true;
        if self.room.is_roof() {
            let window = self.window(id);
            if window.is_none_or(|w| w.spot == Spot::Carried) {
                self.take(Item::Window(id));
            }
            return;
        }
        if self.room.slots.is_empty() {
            self.sounds.play(Noise::Refused);
            return self.notice("No windows hang in here");
        }
        let (slot, place) = self.hanging_spot();
        if self.put_down_card(id, Spot::Wall(slot)) {
            self.hear(Noise::Hang, place.centre);
            return;
        }
        let window = self.window_mut(id).filter(|w| w.spot == Spot::Carried);
        if let Some(window) = window {
            window.spot = Spot::Wall(slot);
            // Its app may never have shown a thing.
            window.seen = true;
            self.hear(Noise::Hang, place.centre);
            self.lose_window(id);
        }
    }

    /// What you carry, and what is on your tablet, comes along to another room, dialogs and all.
    pub fn bring_along(&mut self, room: &RoomId) {
        let coming: Vec<Id> = self
            .windows
            .iter()
            .filter(|w| matches!(self.root(w).spot, Spot::Carried | Spot::Tablet))
            .map(|w| w.id)
            .collect();
        for window in &mut self.windows {
            if coming.contains(&window.id) {
                window.room = room.clone();
            }
        }
    }

    /// Ask an app to close a window. It flies out once the app agrees.
    pub fn throw_out(&mut self, id: Id) {
        if self.throw_out_card(id) {
            return;
        }
        if let Some(window) = self.window_mut(id) {
            window.toplevel().send_close();
            window.thrown = Some(ticks::now());
        }
    }

    /// The app would rather keep this one open.
    fn not_thrown(&mut self, id: Id) {
        let Some(window) = self.window_mut(id) else {
            return;
        };
        window.thrown = None;
        let title = window.title();
        self.hang_up(id);
        self.notice(format!("{title} is not ready to go"));
    }

    /// Move on what is in the air. Call every frame.
    pub fn fly(&mut self, dt: f32) {
        self.flights.retain_mut(|(flight, _)| flight.advance(dt));
        if self.shutting() {
            // Then they get longer.
            return;
        }
        let late = |w: &&AppWindow| w.thrown.is_some_and(|at| ticks::since(at) > PATIENCE);
        let late: Vec<Id> = self.windows.iter().filter(late).map(|w| w.id).collect();
        for id in late {
            self.not_thrown(id);
        }
    }

    /// Whether anything needs another frame soon.
    pub fn flying(&self) -> bool {
        self.arms.swinging()
            || !self.flights.is_empty()
            || self.windows.iter().any(|w| w.thrown.is_some())
    }

    /// Pictures that hang on no wall: menus, and windows you hold.
    pub fn leaves(&self) -> Vec<Leaf> {
        let mut leaves = Vec::new();
        leaves.extend(self.dialogs_on_screen());
        for window in self.hung() {
            leaves.extend(self.menu_leaves(window, self.camera.at));
        }
        leaves
    }

    /// A window's open menus, as seen from `eye`.
    pub fn menu_leaves(&self, window: &AppWindow, eye: Vec3) -> impl Iterator<Item = Leaf> {
        // In whole pixels as drawn, or a menu would lie between those of the
        // picture.
        let scale = self.scale_of(window);
        let drawn = move |x: i32, y: i32| (vec2(x as f32, y as f32) * scale).round();
        let face = self.face(window);
        let pixels = (window.pixels() * scale).round();
        window.menus.iter().enumerate().map(move |(i, menu)| {
            let from = drawn(menu.at.loc.x, menu.at.loc.y);
            let size = drawn(menu.at.size.w, menu.at.size.h);
            let place = Place {
                centre: face.point((from + size / 2.0) / pixels),
                size: face.size * size / pixels,
                ..face
            };
            Leaf {
                quad: place.nearer(eye, MENU + MENU_STEP * i as f32).quad(),
                texture: menu.picture.id(),
                framed: false,
            }
        })
    }

    /// The focused window with its parent and dialogs, and where they hang.
    fn family(&self) -> Vec<(Id, Place)> {
        let Some(focused) = self.focused() else {
            return Vec::new();
        };
        let root = self.root(focused).id;
        self.here()
            .filter(|w| w.picture.is_some() && self.root(w).id == root)
            .map(|w| (w.id, self.face(w)))
            .collect()
    }

    /// How far the mouse may go, in the focused window's coordinates: over its
    /// menus, its dialogs and its parent.
    pub fn mouse_limits(&self) -> (Vec2, Vec2) {
        let Some(focused) = self.focused() else {
            return (Vec2::ZERO, Vec2::ONE);
        };
        let (own, eye) = (self.face(focused), self.eye().at);
        let away = |place: &Place| (eye - place.centre).dot(place.normal());
        let full = self.fills(focused);
        self.family()
            .iter()
            .filter(|(id, _)| *id != focused.id)
            .fold(focused.reach(), |(a, b), (_, place)| {
                let mut half = place.size / own.size / 2.0;
                if full {
                    // As far as you see it reach past the nearer one, and a little short
                    // of the edge of the screen, or it would miss.
                    half *= away(&own) / away(place) * 0.998;
                }
                (a.min(0.5 - half), b.max(0.5 + half))
            })
    }

    /// The parent or dialog the mouse is over, when that is not the focused
    /// window itself.
    pub fn relative_under_mouse(&self) -> Option<(Id, Vec2)> {
        let focused = self.focused()?;
        let family = self.family();
        let eye = self.eye().at;
        let way = self.face(focused).point(self.cursor) - eye;
        let hit = along(eye, way, family.iter().map(|f| f.1))?;
        let (id, _) = family[hit.index];
        (id != focused.id).then_some((id, hit.uv))
    }

    /// The window under the crosshair.
    pub fn aimed_window(&self) -> Option<(Id, Hit)> {
        let hung = self.hung().map(|w| (w.id, self.face(w)));
        let cards = self.waiting_here().into_iter();
        let cards = cards.map(|(id, place)| (id, place.raised(HANG)));
        let all: Vec<_> = hung.chain(cards).collect();
        let hit = aim(&self.camera, all.iter().map(|(_, place)| *place))?;
        Some((all[hit.index].0, hit))
    }

    /// Where a menu may go: what you see when snapped to its window, less the
    /// floor and ceiling. In the window's pixels.
    pub fn menu_space(&self, window: &AppWindow) -> Rectangle<i32, Logical> {
        let size = window.window.geometry().size;
        let screen = self.filled_by(window).or_else(|| {
            let display = self.display_of(window)?;
            self.displays.monitor(display)
        });
        if let Some(monitor) = screen {
            // All of that, but nothing beyond: it would not show there.
            let all: Size<i32, Logical> = (monitor.size.x as i32, monitor.size.y as i32).into();
            let from = ((size.w - all.w) / 2, (size.h - all.h) / 2);
            return Rectangle::new(from.into(), all);
        }
        // As much of the wall as you see then, in the window's pixels.
        let seen = self.view_size() * window.pixels() / self.seen_pixels(window);
        let view: Size<i32, Logical> = (seen.x as i32, seen.y as i32).into();
        let middle = self.place(window).centre.y;
        let (above, below) = if matches!(self.root(window).spot, Spot::Tablet | Spot::Carried) {
            // It has the whole picture to itself.
            (view.h, view.h)
        } else {
            let pixel = self.metres_per_pixel(window);
            let (above, below) = ((HEIGHT - middle) / pixel, middle / pixel);
            (above as i32, below as i32)
        };
        let up = above.min(view.h / 2);
        let down = below.min(view.h / 2);
        Rectangle::new(
            ((size.w - view.w) / 2, size.h / 2 - up).into(),
            (view.w, up + down).into(),
        )
    }

    /// Close any open menus and take back the mouse and keyboard from them.
    pub fn dismiss_menus(&mut self) {
        let Some(mut menu) = self.menu.take() else {
            return;
        };
        menu.ungrab(PopupUngrabStrategy::All);
        let (keyboard, pointer) = (self.keyboard.clone(), self.pointer.clone());
        let time = self.time().as_millis() as u32;
        keyboard.unset_grab(self);
        pointer.unset_grab(self, SERIAL_COUNTER.next_serial(), time);
    }
}

const EDGES: [State; 4] = [
    State::TiledLeft,
    State::TiledRight,
    State::TiledTop,
    State::TiledBottom,
];
