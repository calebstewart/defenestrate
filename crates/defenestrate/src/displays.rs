//! The displays besides the one you look through. Each has a monitor on the desk
//! at home and shows the same as that: the lawn, or a window that fills it.
//!
//! Where they come from is up to the backend, which says when one is plugged in,
//! changes or goes, and takes the pictures.

use crate::{
    app::{App, Id, Subject},
    doze::DARK,
    render::{
        display::{Sheet, Show, flat},
        mesh::Colour,
        surface::Flat,
    },
    ticks,
    windows::{AppWindow, Spot},
};
use anyhow::Result;
use defenestrate_world::{
    hands::Item,
    home::{MOST, Screen, screens},
    monitor::Monitor,
    outlook::Outlook,
    room::Place,
};
use glam::{Vec2, vec2};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// A display's number, for as long as it is plugged in. You see another, which
/// changes when one before it goes.
pub type DisplayId = u32;

/// How long a display has to stay as it is before its window follows.
const CHANGED: Duration = Duration::from_millis(500);
/// How long after its last picture a display still sets the pace of its window.
const AWAKE: Duration = Duration::from_millis(100);

struct Display {
    id: DisplayId,
    /// Its picture's size in pixels.
    view: (i32, i32),
    /// What its window goes by, which follows a little later.
    monitor: Monitor,
    /// What it seems to have become, and since when.
    moving: Option<(Monitor, Instant)>,
    /// Its monitor on the desk, if there is room for one.
    screen: Option<Screen>,
    outlook: Outlook,
    /// What the last picture showed, and when that was.
    shown: Option<Show>,
    drawn: Option<Instant>,
}

#[derive(Default)]
pub struct Displays {
    /// From left to right.
    all: Vec<Display>,
    next: DisplayId,
    /// What went while you were locked out.
    news: Vec<String>,
}

impl Displays {
    fn get(&self, id: DisplayId) -> Option<&Display> {
        self.all.iter().find(|display| display.id == id)
    }

    pub fn ids(&self) -> Vec<DisplayId> {
        self.all.iter().map(|display| display.id).collect()
    }

    /// The number you see. The one you look through is the first.
    pub fn number(&self, id: DisplayId) -> usize {
        let index = self.all.iter().position(|display| display.id == id);
        index.map_or(0, |index| index + 2)
    }

    /// And back.
    pub fn numbered(&self, number: usize) -> Option<DisplayId> {
        Some(self.all.get(number.checked_sub(2)?)?.id)
    }

    /// The monitors on the desk.
    pub fn screens(&self) -> impl Iterator<Item = (DisplayId, Screen)> {
        let all = self.all.iter();
        all.filter_map(|display| Some((display.id, display.screen?)))
    }

    /// The screen of this one's monitor.
    pub fn place(&self, id: DisplayId) -> Option<Place> {
        Some(self.get(id)?.screen?.place)
    }

    pub fn monitor(&self, id: DisplayId) -> Option<Monitor> {
        self.get(id).map(|display| display.monitor)
    }

    /// What there is to tell now that you are back in.
    pub fn news(&mut self) -> Vec<String> {
        std::mem::take(&mut self.news)
    }

    /// What there is to see behind any window on it, in a picture of this size.
    pub fn lawn(&self, id: DisplayId) -> Option<((i32, i32), Outlook)> {
        self.get(id).map(|display| (display.view, display.outlook))
    }

    /// What the last picture showed.
    #[cfg(test)]
    pub fn shown(&self, id: DisplayId) -> Option<&Show> {
        self.get(id)?.shown.as_ref()
    }

    /// Whether this one sets the pace of its window by itself.
    fn awake(&self, id: DisplayId) -> bool {
        let drawn = self.get(id).and_then(|display| display.drawn);
        drawn.is_some_and(|at| ticks::since(at) < AWAKE)
    }

    /// Put the monitors on the desk.
    fn arrange(&mut self) {
        let sizes: Vec<Vec2> = self.all.iter().map(|d| d.monitor.size).collect();
        let screens = screens(&sizes);
        let lower = screens.iter().filter(|screen| !screen.upper).count();
        for (index, display) in self.all.iter_mut().enumerate() {
            display.screen = screens.get(index).copied();
            display.outlook = match display.screen {
                Some(screen) if screen.upper => {
                    Outlook::new(index - lower, screens.len() - lower, true)
                }
                Some(_) => Outlook::new(index, lower, false),
                None => Outlook::default(),
            };
        }
    }
}

/// Plugging in and out.
impl App {
    pub fn plug(&mut self, view: (i32, i32), scale: f32) -> DisplayId {
        let displays = &mut self.displays;
        let id = displays.next;
        displays.next += 1;
        displays.all.push(Display {
            id,
            view,
            monitor: Monitor::new(view, scale),
            moving: None,
            screen: None,
            outlook: Outlook::default(),
            shown: None,
            drawn: None,
        });
        displays.arrange();
        if displays.all.len() == MOST + 1 {
            self.say(format!(
                "The desk has room for {MOST} monitors. Any more displays only show the lawn"
            ));
        }
        self.keep_snapped();
        self.stale = true;
        id
    }

    /// It is gone. Its window goes to your bag.
    pub fn unplug(&mut self, id: DisplayId) {
        let number = self.displays.number(id);
        if number == 0 {
            return;
        }
        let on = self.on_display(id);
        let name = on.and_then(|on| self.name_of(on));
        if self
            .focused()
            .is_some_and(|w| self.display_of(w) == Some(id))
        {
            self.release();
        }
        if let Some(on) = on {
            self.salvage(on);
        }
        self.displays.all.retain(|display| display.id != id);
        self.displays.arrange();
        self.scene.forget_display(id);
        self.keep_snapped();
        self.say(match name {
            Some(name) => format!("Display {number} is gone. {name} is in your bag"),
            None => format!("Display {number} is gone"),
        });
        self.stale = true;
    }

    /// Have a window with you that was on a display, wherever you are.
    fn salvage(&mut self, id: Id) {
        let here = self.room.id.clone();
        self.pack_card(id);
        let family: Vec<Id> = (self.windows.iter())
            .filter(|w| self.root(w).id == id)
            .map(|w| w.id)
            .collect();
        for window in &mut self.windows {
            if family.contains(&window.id) {
                window.room = here.clone();
                window.changed = true;
                window.seen = true;
            }
        }
        self.carry(id);
        let item = Item::Window(id);
        if self.outside() {
            // The bag shows it once you are back.
        } else if self.focus.on() == Some(&Subject::Bag) {
            self.drop_in(item);
        } else {
            self.fall_in(item);
        }
    }

    /// It has this many pixels now, and this scale.
    pub fn display_is(&mut self, id: DisplayId, view: (i32, i32), scale: f32) {
        let mut all = self.displays.all.iter_mut();
        let Some(display) = all.find(|display| display.id == id) else {
            return;
        };
        display.view = view;
        let monitor = Monitor::new(view, scale);
        if monitor == display.monitor {
            display.moving = None;
        } else if display.moving.is_none_or(|(to, _)| to != monitor) {
            display.moving = Some((monitor, ticks::now()));
        }
    }

    /// Let windows and monitors follow displays that have changed for good.
    pub fn settle_displays(&mut self) {
        let mut changed = false;
        for display in &mut self.displays.all {
            let done = |(_, since): &mut (Monitor, Instant)| ticks::since(*since) >= CHANGED;
            if let Some((monitor, _)) = display.moving.take_if(done) {
                display.monitor = monitor;
                changed = true;
            }
        }
        if changed {
            self.displays.arrange();
            self.fit_windows();
            self.keep_snapped();
            self.stale = true;
        }
    }

    pub fn displays_settling(&self) -> bool {
        self.displays.all.iter().any(|d| d.moving.is_some())
    }

    /// Say it now, or once you are back in. Nobody on the porch may read it.
    fn say(&mut self, news: String) {
        if self.outside() {
            self.displays.news.push(news);
        } else {
            self.notice(news);
        }
    }
}

/// What is on them.
impl App {
    /// The window on a display, or the card that waits there for one.
    pub fn on_display(&self, id: DisplayId) -> Option<Id> {
        let window = self.windows.iter().find(|w| w.spot == Spot::Display(id));
        window.map(|w| w.id).or_else(|| self.card_on_display(id))
    }

    /// The display that a window, or the one it is a dialog of, is on.
    pub fn display_of(&self, window: &AppWindow) -> Option<DisplayId> {
        match self.root(window).spot {
            Spot::Display(id) => Some(id),
            _ => None,
        }
    }

    /// Whether what is on a display would be another picture by now.
    pub fn display_waits(&self, id: DisplayId) -> bool {
        let Some(display) = self.displays.get(id) else {
            return false;
        };
        let mut windows = self.windows.iter();
        (!self.outside() && windows.any(|w| w.changed && self.display_of(w) == Some(id)))
            || display.shown.as_ref() != Some(&self.show(display))
    }

    pub fn draw_display(&mut self, id: DisplayId) -> Result<()> {
        self.frame_display(id, true)
    }

    /// The same without the drawing, for when nobody looks.
    pub fn skip_display(&mut self, id: DisplayId) -> Result<()> {
        self.frame_display(id, false)
    }

    fn frame_display(&mut self, id: DisplayId, draws: bool) -> Result<()> {
        self.fit_windows();
        self.picture_windows()?;
        let Some(display) = self.displays.get(id) else {
            return Ok(());
        };
        let show = self.show(display);
        self.plain = self.outside();
        if draws {
            let gl = self.renderer.with_context(Arc::clone)?;
            self.scene.show(&gl, id, &show)?;
        }
        if let Some(display) = self.displays.all.iter_mut().find(|d| d.id == id) {
            display.shown = Some(show);
            display.drawn = Some(ticks::now());
        }
        Ok(())
    }

    /// That picture is on its way: its window may draw the next.
    pub fn display_done(&mut self, id: DisplayId) {
        if !self.outside() {
            let on = |w: &&AppWindow| self.display_of(w) == Some(id);
            self.send_frames(self.windows.iter().filter(on));
        }
        self.popups.cleanup();
    }

    /// Whether a window hears from its display when to draw.
    pub fn paced(&self, window: &AppWindow) -> bool {
        self.display_of(window)
            .is_some_and(|id| self.displays.awake(id))
    }

    /// How dark it is on every display but the first. Out on the porch or asleep
    /// there is nothing to see, whatever may be there.
    fn dark(&self) -> Option<Colour> {
        if self.outside() {
            return Some(self.plain_dark());
        }
        if let Some(open) = self.doze.lids() {
            return Some(Colour(DARK, 1.0 - open));
        }
        self.dusk().or_else(|| self.blackness())
    }

    fn show(&self, display: &Display) -> Show {
        let size = vec2(display.view.0 as f32, display.view.1 as f32);
        let mut show = Show {
            size: display.view,
            outlook: display.outlook,
            dark: self.dark(),
            ..Show::default()
        };
        // Then it is the same with a window as without, and at any time.
        let hidden = show.black();
        if !hidden {
            show.light = self.light();
        }
        let on = self.on_display(display.id).filter(|_| !hidden);
        let Some(on) = on else {
            return show;
        };
        let dense = display.monitor.sharpest();
        let usual = display.monitor.filled();
        // How large something is, and where, if it is in the middle.
        let fitted = |pixels: Vec2, by: f32| {
            let drawn = (pixels * dense).round();
            // It may be cut off by less than one of the app's pixels.
            let fits = (size / drawn).min_element();
            let fits = if (drawn - size).max_element() < dense {
                1.0
            } else {
                fits
            };
            let shown = drawn * fits * by;
            (((size - shown) / 2.0).trunc(), shown)
        };
        if let Some(face) = self.face_of(on) {
            let shape = self.window(on).filter(|w| w.picture.is_some());
            let (from, shown) = fitted(shape.map_or(usual, AppWindow::pixels), 1.0);
            show.faces.push((flat(from, shown), face));
            return show;
        }
        let Some(root) = self.window(on) else {
            return show;
        };
        let focused = self.focused().map(|w| w.id);
        let family = self.windows.iter().filter(|w| self.root(w).id == on);
        for window in family {
            let own = window.id == on;
            // The same share of its window as on the desk.
            let by = if own {
                1.0
            } else {
                self.metres_per_pixel(window) / self.metres_per_pixel(root)
            };
            let pixels = window.pixels();
            let (from, shown) = fitted(pixels, by);
            let Some(picture) = &window.picture else {
                continue;
            };
            show.sheets.extend(sheet(picture, from, shown, !own));
            for menu in &window.menus {
                let drawn = |x: i32, y: i32| (vec2(x as f32, y as f32) * dense).round();
                let scale = shown / (pixels * dense).round();
                let at = drawn(menu.at.loc.x, menu.at.loc.y) * scale;
                let size = drawn(menu.at.size.w, menu.at.size.h) * scale;
                show.sheets
                    .extend(sheet(&menu.picture, from + at, size, false));
            }
            if focused == Some(window.id) {
                show.pointer = Some(from + self.cursor * shown);
            }
        }
        show
    }
}

fn sheet(picture: &Flat, from: Vec2, size: Vec2, framed: bool) -> Option<Sheet> {
    Some(Sheet {
        quad: flat(from, size),
        texture: picture.id()?,
        version: picture.version(),
        framed,
    })
}
