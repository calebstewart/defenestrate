//! Switching what you hold, with the wheel or by looking into your bag, and
//! using it.

use crate::{
    app::{App, Id, Subject},
    render::{Contents, Leaf, backing, gun, hands as draw, leaf_edge, porch, surface::Flat},
};
use defenestrate_world::{
    bag::Bag,
    gun::Grip,
    hands::{Item, along, items},
};
use glam::vec2;

const KEY_ESC: u32 = 1;
const KEY_1: u32 = 2;
const KEY_9: u32 = 10;
const KEY_TAB: u32 = 15;
const KEY_ENTER: u32 = 28;
const KEY_KEYPAD_ENTER: u32 = 96;

/// Seconds for the bag to swing round from behind you.
const SWING: f32 = 0.3;

pub struct OpenBag {
    bag: Bag,
    /// Which of the things in it you point at.
    picked: Option<usize>,
    /// The view has come to rest, and the mouse is on something or not.
    settled: bool,
}

impl App {
    /// Do what the thing in your hands does.
    pub fn use_item(&mut self) {
        if !self.walking() {
            return;
        }
        match self.hands.held() {
            Item::Gun => self.fire(),
            Item::Key => self.take_key(),
            Item::Tablet => self.raise_tablet(),
            Item::Rolodex => self.open_rolodex(),
            Item::Window => {}
        }
    }

    /// Switch to something you have with you.
    pub fn take(&mut self, item: Item) {
        if item == self.hands.held() {
            return;
        }
        self.hands.take(item);
        self.cut_short();
        // A window says what to do with it for as long as you hold it.
        self.notice = None;
        match item {
            Item::Gun => self.notice("Portal gun: right-click opens a way home"),
            Item::Key => self.notice("Key: right-click to lock"),
            Item::Tablet => self.notice("Tablet: right-click to type"),
            Item::Rolodex => {
                self.find_rolodex();
                self.notice("Rolodex: right-click to open an app");
            }
            Item::Window => {}
        }
        self.stale = true;
    }

    fn with_you(&self) -> &'static [Item] {
        items(self.carried().is_some())
    }

    /// The wheel turned, and no app or drawer wants it.
    pub fn turn_wheel(&mut self, y: f64) {
        let in_bag = self.focus.on() == Some(&Subject::Bag);
        if y == 0.0 || !(in_bag || self.walking()) {
            return;
        }
        let by = self.hands.turn(y);
        if by == 0 {
            return;
        }
        if let Some(open) = self.bag.as_mut().filter(|_| in_bag) {
            let count = open.bag.things.len() as isize;
            let from = open
                .picked
                .map_or(if by > 0 { -1 } else { 0 }, |i| i as isize);
            open.picked = Some((from + by).rem_euclid(count) as usize);
        } else if self.walking() {
            self.take(along(self.with_you(), self.hands.held(), by));
        }
    }

    /// You do not carry a window any more. The next thing comes up from below.
    pub fn lose_window(&mut self) {
        if self.hands.lose_window() {
            self.arms.lower(true, f32::INFINITY);
        }
    }

    /// A window can stop being yours without closing, as when its app makes it
    /// another's dialog.
    pub fn check_hands(&mut self) {
        if self.carried().is_none() {
            self.lose_window();
        }
    }

    pub fn open_bag(&mut self) {
        let window = self.carried_shape();
        self.find_rolodex();
        self.tosses += 1;
        let mut bag = Bag::open(&self.camera, self.with_you(), window, self.tosses);
        bag.behind = 1.0;
        self.focus.snap(Subject::Bag, &self.camera, bag.view());
        self.bag = Some(OpenBag {
            bag,
            picked: None,
            settled: false,
        });
        self.cursor = vec2(0.5, 0.5);
        self.stale = true;
    }

    pub fn bag_key(&mut self, code: u32) {
        match code {
            KEY_ESC | KEY_TAB => self.release(),
            KEY_ENTER | KEY_KEYPAD_ENTER => {
                let picked = self.bag.as_ref().and_then(|open| open.picked);
                self.take_out(picked);
            }
            KEY_1..=KEY_9 => {
                let index = (code - KEY_1) as usize;
                if index < self.with_you().len() {
                    self.take_out(Some(index));
                }
            }
            _ => {}
        }
    }

    /// The thing in the bag under the mouse.
    fn under_mouse(&self) -> Option<usize> {
        let open = self.bag.as_ref()?;
        let way = self.camera.through(self.cursor, self.view_size());
        open.bag.pointed(way, open.picked)
    }

    pub fn point_in_bag(&mut self) {
        if self.focus.on() == Some(&Subject::Bag) {
            let under = self.under_mouse();
            if let Some(open) = &mut self.bag {
                open.picked = under;
            }
        }
    }

    pub fn click_in_bag(&mut self) {
        let under = self.under_mouse();
        self.take_out(under);
    }

    /// Look up again, with this in your hands if it is anything.
    fn take_out(&mut self, index: Option<usize>) {
        let open = self.bag.as_ref();
        let item = open.zip(index).and_then(|(b, i)| b.bag.things.get(i));
        if let Some(item) = item.map(|thing| thing.item) {
            // It may have closed while you looked for it.
            if self.with_you().contains(&item) {
                self.take(item);
            }
            self.release();
        }
    }

    /// Move the bag on by `dt` seconds.
    pub fn rummage(&mut self, dt: f32) {
        let looking = self.focus.on() == Some(&Subject::Bag);
        if let Some(open) = &mut self.bag {
            let by = if looking { -dt } else { dt } / SWING;
            open.bag.behind = (open.bag.behind + by).clamp(0.0, 1.0);
        }
        if looking && !self.focus.gliding() && self.bag.as_ref().is_some_and(|b| !b.settled) {
            let under = self.under_mouse();
            if let Some(open) = &mut self.bag {
                open.settled = true;
                open.picked = open.picked.or(under);
            }
        }
        self.bag.take_if(|open| !looking && open.bag.behind >= 1.0);
    }

    pub fn rummaging(&self) -> bool {
        self.hands.changing()
            || self
                .bag
                .as_ref()
                .is_some_and(|b| b.bag.behind > 0.0 || !b.settled)
    }

    pub fn bag_caption(&self) -> Option<String> {
        let open = self.bag.as_ref()?;
        let Some(index) = open.picked else {
            return Some("Pick something, or Esc to look up".into());
        };
        let name = match open.bag.things.get(index)?.item {
            Item::Gun => "Portal gun".into(),
            Item::Key => "Key".into(),
            Item::Tablet => "Tablet".into(),
            Item::Rolodex => "Rolodex".into(),
            Item::Window => self.carried_name()?,
        };
        Some(format!("{}. {name}", index + 1))
    }

    /// The key in your hand. Everything else has a place of its own.
    pub fn hands_contents(&self, contents: &mut Contents) {
        if self.hands.shown() == Item::Key && !self.arms.away() {
            let (key, scale) = self.arms.hold_key(&self.camera);
            porch::key(&mut contents.props, &key, scale, 0);
        }
    }

    pub fn bag_contents(&self, contents: &mut Contents) {
        let Some(OpenBag { bag, picked, .. }) = &self.bag else {
            return;
        };
        draw::bag(&mut contents.props, bag);
        let looking = self.focus.on() == Some(&Subject::Bag);
        for (index, thing) in bag.things.iter().enumerate() {
            // You took that one out.
            if !looking && thing.item == self.hands.held() {
                continue;
            }
            let quad = bag.quad(index, *picked);
            let picture = |id: Option<Id>| {
                let window = id.and_then(|id| self.window(id));
                window.and_then(|w| w.picture.as_ref()).and_then(Flat::id)
            };
            let m = &mut contents.props;
            match thing.item {
                Item::Gun => gun::gun(m, &Grip::lying(&quad), false),
                Item::Key => draw::lying_key(m, &quad),
                Item::Tablet => {
                    let texture = picture(self.on_tablet().map(|w| w.id));
                    draw::tablet(m, &quad, self.screen_size(), texture.is_none());
                    contents.leaves.push(Leaf {
                        quad,
                        texture,
                        framed: false,
                    });
                }
                Item::Rolodex => self.lying_rolodex(contents, &quad),
                Item::Window => match self.carried_face() {
                    Some(face) => {
                        backing(m, &quad, leaf_edge(&quad));
                        contents.faces.push((quad, face));
                    }
                    None => contents.leaves.push(Leaf {
                        quad,
                        texture: picture(self.carried()),
                        framed: true,
                    }),
                },
            }
            if *picked == Some(index) && looking {
                draw::outline(&mut contents.props, &quad);
            }
        }
    }
}
