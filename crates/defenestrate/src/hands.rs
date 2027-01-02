//! Switching what you hold, with the wheel or by looking into your bag, and
//! using it.

use crate::{
    app::{App, Id, Subject},
    render::{Contents, Leaf, Sign, cozy, gun, hands as draw, lens, surface::Flat},
    sound::Noise,
};
use defenestrate_world::{
    bag::Bag,
    gun::{Grip, Gun},
    hands::{Item, along, items},
    lens::{Lens, Pose},
    room::Quad,
    workspace::Workspace,
};
use glam::{Vec2, vec2};

const KEY_ESC: u32 = 1;
pub const KEY_1: u32 = 2;
pub const KEY_5: u32 = 6;
const KEY_0: u32 = 11;
const KEY_TAB: u32 = 15;
const KEY_ENTER: u32 = 28;
const KEY_SPACE: u32 = 57;
const KEY_KEYPAD_ENTER: u32 = 96;

/// Seconds for the bag to swing round from behind you.
const SWING: f32 = 0.3;

fn workspace_gun(workspace: Workspace) -> String {
    format!("Workspace gun {}", workspace.number())
}

pub struct OpenBag {
    bag: Bag,
    /// Which of the things in it you point at.
    picked: Option<usize>,
    /// All has come to rest, and the mouse is on something or not.
    settled: bool,
}

impl OpenBag {
    /// Where this lies.
    pub fn quad_of(&self, item: Item) -> Option<Quad> {
        let mut things = self.bag.things.iter();
        let index = things.position(|thing| thing.item == item)?;
        Some(self.bag.quad(index, None))
    }
}

impl App {
    /// Do what the thing in your hands does.
    pub fn use_item(&mut self) {
        if !self.walking() {
            return;
        }
        if self.trash.in_hand() {
            return self.put_can_back();
        }
        match self.hands.held() {
            Item::Gun(_) => self.fire(),
            Item::Tablet => self.raise_tablet(),
            Item::Rolodex => self.open_rolodex(),
            Item::Buds => self.use_buds(),
            Item::Window(id) => self.raise_window(id),
            Item::Thermos => self.use_thermos(),
            Item::Map => self.open_map(),
            Item::Clipboard => self.open_clipboard(),
            Item::File(id) => self.open_held(id),
            Item::Lens(_) => self.hold_up(),
            Item::Matches => self.use_matches(),
            Item::Keepsake(_) => self.hold_up(),
        }
    }

    /// Switch to something you have with you.
    pub fn take(&mut self, item: Item) {
        if item == self.hands.held() {
            return;
        }
        self.hands.take(item);
        if matches!(item, Item::Window(_)) {
            self.sounds.play(Noise::PickUp);
        }
        self.cut_short();
        // A window says what to do with it for as long as you hold it.
        self.notice = None;
        match item {
            Item::Gun(Gun::Home) => self.notice("Portal gun: right-click opens a way home"),
            Item::Gun(Gun::Workspace(workspace)) => {
                let name = workspace_gun(workspace);
                self.notice(format!("{name}: right-click opens the way there"));
            }
            Item::Tablet => self.notice("Tablet: right-click to type"),
            Item::Rolodex => {
                self.find_rolodex();
                self.notice("Rolodex: right-click to open an app");
            }
            Item::Buds => self.say_buds(),
            Item::Thermos => self.say_thermos(),
            Item::Map => self.notice("Map: right-click to unfold it"),
            Item::Clipboard => {
                self.look_after_files();
                self.notice("Clipboard: right-click to flip through it");
            }
            Item::Lens(lens) => {
                let name = lens.name();
                self.notice(format!("Right-click to look through the {name}"));
            }
            Item::Matches => self.notice("Matches: click to strike one"),
            Item::Keepsake(id) => {
                if let Some(name) = self.keepsake_name(id) {
                    self.notice(format!(
                        "{name}: click a cabinet to save it, right-click to hold it up"
                    ));
                }
            }
            Item::Window(id) => self.touched(id),
            Item::File(id) => {
                if let Some(name) = self.file_name(id) {
                    let text =
                        format!("{name}: click a cabinet to drop it, right-click to open it");
                    self.notice(text);
                }
            }
        }
        self.stale = true;
    }

    /// A number key, while you walk, takes the gun for that workspace if you
    /// have it.
    pub fn draw_gun(&mut self, code: u32) {
        let workspace = (KEY_1..=KEY_5).contains(&code).then(|| code - KEY_1 + 1);
        let workspace = workspace.and_then(Workspace::numbered);
        if let Some(workspace) = workspace.filter(|w| self.guns.contains(w)) {
            self.take(Item::Gun(Gun::Workspace(workspace)));
        }
    }

    fn with_you(&self) -> Vec<Item> {
        let matches = self.matches.taken();
        items(&self.guns, self.optics.taken(), matches, &self.belongings())
    }

    /// The wheel turned, and no app or drawer wants it.
    pub fn turn_wheel(&mut self, y: f64) {
        let in_bag = self.focus.on() == Some(&Subject::Bag);
        if y == 0.0 || !(in_bag || self.walking()) || self.reading() {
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
            self.put_can_back();
            self.take(along(&self.with_you(), self.hands.held(), by));
        }
    }

    pub fn open_bag(&mut self) {
        self.sounds.play(Noise::BagOpen);
        self.find_rolodex();
        self.look_after_files();
        self.tosses += 1;
        let things: Vec<_> = (self.with_you().into_iter())
            .map(|item| (item, self.shape(item)))
            .collect();
        let newest = self.newest();
        let mut bag = Bag::open(&self.camera, things, newest, self.tosses);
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
            KEY_SPACE => self.jiggle(),
            KEY_1..=KEY_0 => {
                let digit = Some((code - KEY_1 + 1) % 10);
                let things = self.bag.iter().flat_map(|open| &open.bag.things);
                let index = things
                    .map(|thing| thing.item.digit())
                    .position(|d| d == digit);
                if index.is_some() {
                    self.take_out(index);
                }
            }
            _ => {}
        }
    }

    /// Shake the bag, so that everything ends up somewhere else.
    fn jiggle(&mut self) {
        self.sounds.play(Noise::BagJiggle);
        if let Some(open) = &mut self.bag {
            open.bag.jiggle();
            open.picked = None;
            open.settled = false;
        }
        self.stale = true;
    }

    /// The button that does the same: its middle and its size, on the screen.
    fn jiggle_button(&self) -> (Vec2, Vec2) {
        let view = self.view_size();
        let height = self.caption(String::new()).height();
        let size = vec2(9.0, 1.8) * height;
        let middle = view - vec2(size.x / 2.0 + height, height * 2.0);
        (middle.round(), size)
    }

    /// What it looks like.
    pub fn jiggle_sign(&self) -> Sign {
        let (middle, _) = self.jiggle_button();
        Sign {
            centre: middle.extend(0.0),
            paper: if self.at_button() {
                cozy::HIGHLIGHT
            } else {
                cozy::CREAM
            },
            ink: cozy::INK,
            ..self.caption("Jiggle (Space)".into())
        }
    }

    pub fn at_button(&self) -> bool {
        let (middle, size) = self.jiggle_button();
        let off = (self.cursor * self.view_size() - middle).abs();
        off.cmple(size / 2.0).all()
    }

    /// Something falls into the bag while you look.
    pub fn drop_in(&mut self, item: Item) {
        let shape = self.shape(item);
        if let Some(open) = &mut self.bag {
            open.bag.add(item, shape);
            self.sounds.play(Noise::BagIn);
        }
    }

    /// Only these windows and files are still in it.
    pub fn empty_bag(&mut self, have: &[Item]) {
        let Some(open) = &mut self.bag else {
            return;
        };
        let count = open.bag.things.len();
        open.bag.things.retain(|thing| match thing.item {
            Item::Window(_) | Item::File(_) | Item::Keepsake(_) => have.contains(&thing.item),
            _ => true,
        });
        if open.bag.things.len() != count {
            open.picked = None;
            open.settled = false;
        }
    }

    pub fn renumber_in_bag(&mut self, from: Id, to: Id) {
        let Some(open) = &mut self.bag else {
            return;
        };
        let things = &mut open.bag.things;
        things.retain(|thing| thing.item != Item::Window(to));
        for thing in things {
            if thing.item == Item::Window(from) {
                thing.item = Item::Window(to);
            }
        }
    }

    /// Where a window lies in the open bag.
    pub fn lying_quad(&self, id: Id) -> Option<Quad> {
        self.bag.as_ref()?.quad_of(Item::Window(id))
    }

    /// The thing in the bag under the mouse.
    fn under_mouse(&self) -> Option<usize> {
        let open = self.bag.as_ref()?;
        if open.bag.jiggling() || self.at_button() {
            return None;
        }
        let way = self.camera.through(self.cursor, self.view_size());
        open.bag.pointed(way, open.picked)
    }

    pub fn point_in_bag(&mut self) {
        if self.focus.on() == Some(&Subject::Bag) && !self.reading() {
            let under = self.under_mouse();
            if let Some(open) = &mut self.bag {
                open.picked = under;
            }
        }
    }

    pub fn click_in_bag(&mut self) {
        if self.at_button() {
            self.sounds.play(Noise::Button);
            return self.jiggle();
        }
        let under = self.under_mouse();
        self.take_out(under);
    }

    /// Open the folder of the file under the mouse. You go on looking once it shuts.
    pub fn return_from_bag(&mut self) {
        let under = self.under_mouse();
        let open = self.bag.as_ref();
        let thing = open.zip(under).and_then(|(b, i)| b.bag.things.get(i));
        if let Some(Item::File(id)) = thing.map(|thing| thing.item) {
            self.open_held(id);
        }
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
            open.bag.advance(dt);
        }
        let lies = |open: &OpenBag| !open.settled && !open.bag.jiggling();
        if looking && !self.focus.gliding() && self.bag.as_ref().is_some_and(lies) {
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
                .is_some_and(|b| b.bag.behind > 0.0 || !b.settled || b.bag.moving())
    }

    pub fn bag_caption(&self) -> Option<String> {
        let open = self.bag.as_ref()?;
        let news = self.notice.as_ref().map(|(text, _)| text.clone());
        if self.reading() {
            return news.or_else(|| self.folder_hint());
        }
        let Some(index) = open.picked else {
            if news.is_some() {
                return news;
            }
            return Some("Pick something, or Space to jiggle".into());
        };
        let item = open.bag.things.get(index)?.item;
        let name = match item {
            Item::Gun(Gun::Home) => "Portal gun".into(),
            Item::Gun(Gun::Workspace(workspace)) => workspace_gun(workspace),
            Item::Tablet => "Tablet".into(),
            Item::Rolodex => "Rolodex".into(),
            Item::Buds if self.buds.worn() => "Ear buds, in your ears".into(),
            Item::Buds => "Ear buds".into(),
            Item::Thermos => self.thermos_name(),
            Item::Map => "Map".into(),
            Item::Clipboard => "Clipboard".into(),
            Item::Lens(Lens::Camera) => "Camera".into(),
            Item::Lens(Lens::Camcorder) => "Camcorder".into(),
            Item::Matches => "Matches".into(),
            Item::Keepsake(id) => self.keepsake_name(id)?,
            Item::Window(id) => self.name_of(id)?,
            Item::File(id) => {
                let name = self.file_name(id)?;
                return Some(format!("{name}. Right-click to open its folder"));
            }
        };
        Some(match item.digit() {
            Some(digit) => format!("{digit}. {name}"),
            None => name,
        })
    }

    pub fn bag_contents(&self, contents: &mut Contents) {
        let Some(OpenBag { bag, picked, .. }) = &self.bag else {
            return;
        };
        draw::bag(&mut contents.props, bag);
        let looking = self.focus.on() == Some(&Subject::Bag);
        if looking {
            contents.captions.push(self.jiggle_sign());
        }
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
                Item::Gun(which) => gun::gun(m, &Grip::lying(&quad), which, false),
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
                Item::Buds => self.lying_buds(contents, &quad),
                Item::Thermos => self.lying_thermos(contents, &quad),
                Item::Map => self.lying_map(contents, &quad),
                Item::Clipboard => self.lying_clipboard(contents, &quad),
                Item::Lens(lens) => {
                    let runs = self.camcorder_lit(lens);
                    lens::lens(m, &Pose::lying(lens, &quad), lens, runs);
                }
                Item::Matches => self.lying_matches(contents, &quad),
                Item::Window(_) | Item::File(_) | Item::Keepsake(_) => {
                    self.show_carried(contents, thing.item, quad);
                }
            }
            if *picked == Some(index) && looking {
                draw::outline(&mut contents.props, &quad);
            }
        }
    }
}
