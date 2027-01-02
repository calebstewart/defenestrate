//! The clipboard in your bag: what apps copy and paste, and what you hold.

use super::*;
use crate::{
    app::{Id, Subject},
    clipboard::presses::Does,
    little_app::Closing,
    render::{clipboard::Shows, rolodex::Face},
};
use defenestrate_world::{clipboard::Spot as At, lens::Lens};
use std::process::{Command, Stdio};

const TEXT: &str = "text/plain;charset=utf-8";

/// With this many apps, which hang on the wall.
fn with_apps(count: usize) -> World {
    let mut world = World::at_home().open();
    open_apps(&mut world, count);
    world
}

fn open_apps(world: &mut World, count: usize) {
    for n in 1..=count {
        world.steps(&format!("key t; windows {n}; wait 500; key e; wait 500"));
    }
}

impl World {
    /// Something real happens, on a thread of ours or of an app.
    fn wait(&mut self, what: &str, is: impl Fn(&World) -> bool) {
        wait_for(what, || {
            self.frame();
            is(self) || {
                std::thread::yield_now();
                false
            }
        });
    }

    fn number_of(&self, app: usize) -> Id {
        self.stage.app.windows[app].id
    }

    /// Type in the window of this app.
    fn type_in(&mut self, app: usize) {
        let id = self.number_of(app);
        self.stage.app.release();
        self.stage.app.select(id, Vec2::splat(0.5), true);
        self.pass(ms(50));
        assert_eq!(self.stage.app.focused().map(|w| w.id), Some(id));
    }

    fn cue_app(&mut self, app: usize, what: &str) {
        self.stage.troupe.apps[app].cue(what);
        self.pass(ms(50));
    }

    fn log_of(&self, app: usize) -> Vec<String> {
        self.stage.troupe.apps[app].log()
    }

    /// Have it copy this, and wait for the page.
    fn copies(&mut self, app: usize, text: &str) {
        self.type_in(app);
        self.cue_app(app, &format!("copy {TEXT} {text}"));
        self.wait("a page", |world| world.on_top() == text);
    }

    /// What this app gets if it pastes that.
    fn pastes(&mut self, app: usize, kind: &str) -> String {
        self.type_in(app);
        let before = self.log_of(app).len();
        self.cue_app(app, &format!("paste {kind}"));
        let says = |line: &String| line.starts_with("pasted") || line.starts_with("nothing");
        let said = |world: &World| {
            let log = world.log_of(app);
            log[before..].iter().find(|line| says(line)).cloned()
        };
        self.wait("it to paste", |world| said(world).is_some());
        let line = said(self).unwrap();
        let line = line
            .strip_prefix(&format!("pasted {kind} "))
            .unwrap_or(&line);
        line.trim_matches('"').to_owned()
    }

    fn pages(&self) -> Vec<String> {
        self.stage.app.page_names()
    }

    /// The first page, or nothing.
    fn on_top(&self) -> String {
        self.pages().into_iter().next().unwrap_or_default()
    }

    /// Whether an app answers for the last copy.
    fn live(&self) -> bool {
        self.stage.app.clipboard.live.is_some()
    }

    /// Hold up the clipboard, whatever you do now.
    fn lift_clipboard(&mut self) {
        self.stage.app.release();
        self.stage.app.take(Item::Clipboard);
        self.pass(ms(700));
        self.steps("right-click");
        self.until("it to be up", |w| w.stage.app.clipboard_up());
    }

    fn point_to(&mut self, on: Vec2) {
        let app = &mut self.stage.app;
        let by = (on - app.cursor) * app.view_size();
        app.input(Event::Motion {
            x: by.x.into(),
            y: by.y.into(),
        });
        self.frame();
    }

    fn click_at(&mut self, spot: At) {
        self.point_to(self.stage.app.at_spot(spot));
        self.click();
        self.pass(ms(400));
    }

    /// Press the button beneath what you hold up, which has to say this.
    fn press(&mut self, does: Does, says: &str) {
        let (at, said) = self.stage.app.at_press(does).expect("no such button");
        assert_eq!(said, says);
        self.point_to(at);
        self.click();
    }

    /// What is on all the pages you see.
    fn sheets(&self) -> Vec<Shows> {
        let faces = self.seen().1.faces.into_iter();
        let pages = faces.filter_map(|(_, face)| match face {
            Face::Copied(page) => Some(page.shows),
            _ => None,
        });
        pages.collect()
    }

    /// Put the first file of this room in your bag.
    fn pocket(&mut self) -> u32 {
        let app = &mut self.stage.app;
        app.release();
        app.open_cabinet();
        app.open_folder(0);
        app.pocket();
        app.release();
        self.pass(ms(900));
        self.stage.app.parcels.ids().last().expect("no file")
    }

    fn take_out(&mut self, item: Item) {
        self.stage.app.take(item);
        self.pass(ms(700));
        assert_eq!(self.stage.app.hands.held(), item);
    }
}

#[test]
fn every_copy_is_a_page_and_any_page_can_be_pasted() {
    alone(|| {
        let mut world = with_apps(2);
        world.type_in(0);
        world.cue_app(0, &format!("copy {TEXT} one text/html <b>one</b>"));
        world.wait("a page", |world| world.on_top() == "one");
        world.copies(0, "two");
        assert!(world.live(), "it was taken from its app");
        assert_eq!(world.pages(), ["two", "one"]);
        assert_eq!(world.pastes(1, TEXT), "two");
        let log = world.log_of(0);
        assert_eq!(log.last().unwrap(), &format!("gave {TEXT}"));

        world.lift_clipboard();
        world.steps("key down; wait 300; key enter; wait 400");
        assert_eq!(world.pages(), ["one", "two"]);
        assert!(!world.stage.app.at_clipboard(), "it is still up");
        assert!(!world.live());
        assert_eq!(world.pastes(1, "text/html"), "<b>one</b>");
        assert_eq!(world.pastes(0, "UTF8_STRING"), "one");
        let log = world.log_of(0);
        assert!(log.contains(&"its copy is no longer wanted".into()));
        // Pasting it makes no page.
        assert_eq!(world.pages().len(), 2);
        // The same again comes back on top.
        world.copies(1, "two");
        assert_eq!(world.pages(), ["two", "one"]);
    });
}

#[test]
fn a_page_outlives_its_app() {
    alone(|| {
        let mut world = with_apps(2);
        world.copies(0, "kept");
        world.stage.troupe.apps[0].kill();
        world.wait("the page to take over", |world| !world.live());
        // The other window is the only one left.
        world.wait("it to close", |world| world.stage.app.windows.len() == 1);
        let id = world.number_of(0);
        world.stage.app.select(id, Vec2::splat(0.5), true);
        world.pass(ms(50));
        world.cue_app(1, &format!("paste {TEXT}"));
        let line = format!("pasted {TEXT} {:?}", "kept");
        world.wait("it to paste", |world| world.log_of(1).contains(&line));
    });
}

/// What an app copied that needs X11 is on offer as long as the satellite is there, which has
/// nothing to give once the app is not.
#[test]
fn a_page_outlives_the_last_window_of_an_x11_app() {
    alone(|| {
        let mut world = World::at_home().open();
        world.stage.troupe.manner.closing = Closing::Lingers;
        world.stage.app.x11.stand_in(super::x11::server());
        world.steps("key t; wait 1200; windows 1; key e; wait 500");
        world.copies(0, "kept");
        world.stage.app.release();
        let toplevel = world.stage.app.windows[0].toplevel().clone();
        toplevel.send_close();
        world.wait("it to close", |world| world.stage.app.windows.is_empty());
        assert!(!world.live());
        assert_eq!(world.pages(), ["kept"]);
    });
}

/// A program that closes to the tray still has what it copied, which may be a secret.
#[test]
fn an_x11_app_without_a_window_keeps_its_copy_until_it_ends() {
    alone(|| {
        let mut world = World::at_home().open();
        world.stage.troupe.manner.closing = Closing::Lingers;
        world.stage.app.x11.stand_in(super::x11::server());
        world.steps("key t; wait 1200; windows 1; key e; wait 500");
        world.copies(0, "below");
        world.cue_app(
            0,
            &format!("copy {TEXT} pa55 x-kde-passwordManagerHint secret"),
        );
        let mut process = Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        world.stage.app.windows[0].pid = Some(process.id());
        world.stage.app.release();
        let toplevel = world.stage.app.windows[0].toplevel().clone();
        toplevel.send_close();
        world.wait("it to close", |world| world.stage.app.windows.is_empty());
        world.pass(ms(500));
        assert!(world.live() && world.stage.app.clipboard.secret);
        drop(process.stdin.take());
        world.wait("it to end", |world| !world.live());
        assert!(!world.stage.app.clipboard.secret);
        assert_eq!(world.on_top(), "below");
        process.wait().unwrap();
    });
}

/// What we cannot read stays with the app that has it, and the page says so.
#[test]
fn a_copy_that_says_nothing_to_us_is_still_the_one_you_paste() {
    alone(|| {
        let mut world = with_apps(2);
        world.copies(0, "before");
        world.type_in(0);
        world.cue_app(0, "copy text/uri-list https://calebstew.art");
        world.wait("a page", |world| world.on_top() == "Something");
        assert!(world.live());
        let link = world.pastes(1, "text/uri-list");
        assert_eq!(link, "https://calebstew.art");
        // There is a picture, and no words.
        let empty = place().join("empty");
        fs::write(&empty, "").unwrap();
        world.type_in(0);
        let copy = format!("copy {TEXT} @{} image/png picture", empty.display());
        world.cue_app(0, &copy);
        world.wait("the picture", |world| world.on_top() == "Picture");
        assert!(world.live());
        assert_eq!(world.pastes(1, "image/png"), "picture");
        assert_eq!(world.pages(), ["Picture", "before"]);
    });
}

/// You would rather have the last page than what an app has copied and does not show yet.
#[test]
fn the_top_page_can_be_picked_while_a_copy_has_none() {
    alone(|| {
        let mut world = with_apps(2);
        world.copies(0, "before");
        world.cue_app(0, "mute");
        world.cue_app(0, &format!("copy {TEXT} slow"));
        assert!(world.live());
        world.lift_clipboard();
        world.steps("key enter; wait 400");
        assert!(!world.live());
        assert_eq!(world.pastes(1, TEXT), "before");
    });
}

#[test]
fn a_secret_is_never_read_and_gets_no_page() {
    alone(|| {
        let mut world = with_apps(2);
        world.copies(0, "below");
        let secret = format!("copy {TEXT} pa55 x-kde-passwordManagerHint secret");
        let before = world.log_of(0).len();
        world.cue_app(0, &secret);
        assert!(world.stage.app.clipboard.secret);
        assert_eq!(world.pages(), ["below"]);
        world.lift_clipboard();
        assert_eq!(world.sheets(), [Shows::Secret]);
        // You can look at the others, but not get back to it.
        world.steps("key down; wait 300; key up; wait 300");
        assert!(!world.sheets().contains(&Shows::Secret));
        world.steps("key esc; wait 300");
        let log = world.log_of(0)[before..].to_vec();
        assert!(!log.iter().any(|line| line.starts_with("gave")), "{log:?}");
        // Whoever pastes it still gets it, from its app.
        assert_eq!(world.pastes(1, TEXT), "pa55");
        // Its app takes it back.
        world.type_in(0);
        world.cue_app(0, "copy");
        world.wait("it to go", |world| !world.stage.app.clipboard.secret);
        assert_eq!(world.pastes(1, TEXT), "below");
    });
}

#[test]
fn an_app_that_hangs_holds_nobody_up() {
    alone(|| {
        let mut world = with_apps(2);
        world.stage.app.clipboard.patience = ms(100);
        world.type_in(0);
        world.cue_app(0, "mute");
        world.cue_app(0, &format!("copy {TEXT} never"));
        world.wait("it to give up", |world| world.on_top() == "Text");
        world.lift_clipboard();
        let [Shows::Note { says, .. }] = &world.sheets()[..] else {
            panic!("{:?}", world.sheets());
        };
        assert!(says[0].contains("did not say"), "{says:?}");
        world.steps("key esc; wait 300");
        // One that pastes and never reads.
        let large = place().join("large");
        fs::write(&large, "x".repeat(1 << 20)).unwrap();
        world.type_in(1);
        world.cue_app(1, &format!("copy {TEXT} @{}", large.display()));
        world.wait("a page", |world| world.on_top().starts_with("xxx"));
        assert_eq!(
            world.pages().len(),
            1,
            "what only its app had is still there"
        );
        world.lift_clipboard();
        world.stage.app.take_over();
        world.type_in(0);
        world.cue_app(0, &format!("ask {TEXT}"));
        let to = place().join("pasted");
        world.pastes(0, &format!("{TEXT} {}", to.display()));
        assert_eq!(fs::metadata(to).unwrap().len(), 1 << 20);
    });
}

#[test]
fn what_you_only_mark_is_no_copy() {
    alone(|| {
        let mut world = with_apps(1);
        world.type_in(0);
        world.cue_app(0, "mark marked");
        world.copies(0, "copied");
        assert_eq!(world.pages(), ["copied"]);
    });
}

/// Locked out nobody sees it, and nobody gets a page. What is copied meanwhile gets its own once
/// you are back.
#[test]
fn a_locked_computer_shows_and_pastes_nothing() {
    alone(|| {
        let mut world = World::at_home().locked().open();
        open_apps(&mut world, 1);
        world.copies(0, "mine");
        world.stage.app.take_over();
        world.pass(ms(50));
        world.lift_clipboard();
        world.steps("lock now; wait 2500");
        assert!(world.stage.app.outside() && world.sheets().is_empty());
        world.cue_app(0, &format!("paste {TEXT}"));
        let nothing = format!("pasted {TEXT} \"\"");
        world.wait("nothing", |world| world.log_of(0).contains(&nothing));
        world.cue_app(0, "slip later");
        assert_eq!(world.pages(), ["mine"]);
        world.steps(&format!("type {WORD}; key enter; wait 3000"));
        assert!(!world.stage.app.outside());
        world.wait("its page", |world| world.on_top() == "later");
        assert!(!world.stage.app.at_clipboard());
    });
}

/// `wl-copy` has no window.
#[test]
fn a_program_without_a_window_copies_too() {
    alone(|| {
        let mut world = with_apps(1);
        world.stage.app.release();
        world.cue_app(0, "slip told");
        world.wait("a page", |world| world.on_top() == "told");
    });
}

#[test]
fn flipping_through_it_changes_nothing_until_you_pick_a_page() {
    alone(|| {
        let mut world = World::at_home().open();
        for n in 0..12 {
            world.steps(&format!("copies foot | page {n}"));
        }
        let all = world.pages();
        assert_eq!(all[0], "page 11");
        for lower in ["key esc", "right-click", "key g", "key right-ctrl"] {
            world.lift_clipboard();
            world.steps("scroll 1; wait 300; key down; wait 300");
            assert!(world.sheets().len() == 1, "{lower}");
            world.steps(&format!("{lower}; wait 400"));
            assert!(!world.stage.app.at_clipboard(), "{lower}");
            assert_eq!(world.pages(), all, "{lower}");
        }
        // Beside it.
        world.lift_clipboard();
        world.point_to(vec2(0.02, 0.5));
        world.click();
        world.pass(ms(400));
        assert!(!world.stage.app.at_clipboard());
        assert_eq!(world.pages(), all);

        world.lift_clipboard();
        world.click_at(At::Flag(3));
        assert!(world.stage.app.at_clipboard());
        world.click_at(At::Page);
        assert!(!world.stage.app.at_clipboard());
        assert_eq!(world.on_top(), "page 8");
        world.lift_clipboard();
        world.steps("key delete; wait 300; key end; wait 400; key delete; wait 300; key esc");
        let pages = world.pages();
        assert_eq!(pages.len(), 10);
        assert_eq!((&*pages[0], &*pages[9]), ("page 11", "page 1"));
    });
}

/// A file you hold is pasted as itself. Nothing happens to it on disk, and giving it back is
/// still a matter of two right clicks.
#[test]
fn a_file_in_your_hands_can_be_pasted() {
    alone(|| {
        let file = home().canonicalize().unwrap().join("taxes.txt");
        fs::write(&file, "42").unwrap();
        let mut world = with_apps(1);
        let id = world.pocket();
        world.take_out(Item::File(id));
        world.steps("right-click; wait 300");
        assert_eq!(world.stage.app.focus.on(), Some(&Subject::Folder));
        world.press(Does::Copy, "Add to clipboard");
        world.pass(ms(100));
        let pressed = world.stage.app.at_press(Does::Copy).unwrap();
        assert_eq!(pressed.1, "On your clipboard");
        assert_eq!(world.pages(), ["taxes.txt"]);
        world.steps("key esc; wait 300");
        assert_eq!(world.stage.app.file_in_hand(), Some(id), "it was let go of");
        for how in ["right-click", "key g"] {
            world.steps(&format!("{how}; wait 300; {how}; wait 500"));
            assert!(world.stage.app.file_in_hand().is_none(), "{how}");
            assert!(world.stage.app.walking(), "{how}");
            let id = world.pocket();
            world.take_out(Item::File(id));
        }
        world.steps("right-click; wait 300");
        world.press(Does::Return, "Put it back");
        assert_eq!(world.stage.app.parcels.ids().count(), 0);
        let uri = format!("file://{}", file.display());
        assert_eq!(world.pastes(0, "text/uri-list"), format!("{uri}\\r\\n"));
        assert_eq!(world.pastes(0, TEXT), file.display().to_string());
        let gnome = world.pastes(0, "x-special/gnome-copied-files");
        assert_eq!(gnome, format!("copy\\n{uri}"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "42");
        assert_eq!(fs::read_dir(home()).unwrap().count(), 1);
    });
}

#[test]
fn in_the_bag_a_folder_opens_over_it() {
    alone(|| {
        fs::write(home().join("a"), "").unwrap();
        let mut world = World::at_home().open();
        let id = world.pocket();
        world.steps("key tab; wait 700");
        world.stage.app.open_held(id);
        world.pass(ms(300));
        world.press(Does::Copy, "Add to clipboard");
        assert_eq!(world.pages(), ["a"]);
        world.steps("scroll 1; key esc; wait 200");
        let app = &world.stage.app;
        assert!(!app.reading() && app.focus.on() == Some(&Subject::Bag));
        assert!(app.parcels.has(id));
        world.stage.app.open_held(id);
        world.pass(ms(300));
        world.steps("right-click; wait 300");
        let app = &world.stage.app;
        assert!(!app.parcels.has(id) && app.focus.on() == Some(&Subject::Bag));
        assert!(home().join("a").exists());
    });
}

#[test]
fn a_page_follows_a_file_you_move_and_knows_when_it_is_gone() {
    alone(|| {
        let dir = home().canonicalize().unwrap();
        fs::create_dir(dir.join("sub")).unwrap();
        fs::write(dir.join("a"), "").unwrap();
        let mut world = World::at_home().open();
        let id = world.pocket();
        world.take_out(Item::File(id));
        world.steps("right-click; wait 300");
        world.press(Does::Copy, "Add to clipboard");
        world.steps("key esc; wait 300");
        world.click_on(Target::Door);
        world.arrive(&dir.join("sub"));
        world.stage.app.use_file(id, &Aimed::Cabinet);
        world.wait("it to move", |w| !w.stage.app.parcels.has(id));
        assert!(dir.join("sub/a").exists());
        world.lift_clipboard();
        let below = |world: &World| match &world.sheets()[..] {
            [Shows::Files { below, gone, .. }] => (below.clone(), *gone),
            other => panic!("{other:?}"),
        };
        assert_eq!(below(&world), ("In ~/sub".into(), false));
        assert!(!world.stage.app.clipboard.history.pages[0].what.is_gone());
        world.steps("key esc; wait 400");
        fs::remove_file(dir.join("sub/a")).unwrap();
        world.lift_clipboard();
        // That is found out on a thread.
        world.wait("it to be missed", |world| below(world).1);
        assert_eq!(below(&world).0, "No longer in ~/sub");
        // There is nothing to paste.
        world.steps("key enter; wait 300");
        assert!(world.stage.app.at_clipboard());
        assert!(world.notice().contains("nothing left"));
    });
}

#[test]
fn a_photo_can_be_pasted_before_it_is_saved() {
    alone(|| {
        let mut world = with_apps(1);
        world.stage.app.use_dresser(Lens::Camera);
        world.pass(ms(700));
        world.steps("right-click; wait 400; click; wait 1500; right-click; wait 400");
        let id = world.stage.app.keepsakes.ids().next().expect("no photo");
        world.take_out(Item::Keepsake(id));
        world.steps("right-click; wait 400");
        assert!(world.stage.app.at_print());
        world.press(Does::Copy, "Add to clipboard");
        assert_eq!(world.pages(), ["Photo of ~"]);
        // Beside it.
        world.point_to(vec2(0.02, 0.5));
        world.click();
        world.pass(ms(400));
        assert!(!world.stage.app.at_print() && world.stage.app.walking());
        assert!(world.stage.app.unsaved().is_some(), "it is not saved yet");
        let to = place().join("pasted.png");
        world.pastes(0, &format!("image/png {}", to.display()));
        let file = fs::read(&to).unwrap();
        assert!(file.starts_with(b"\x89PNG"));
        let side = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap());
        assert_eq!((side(16), side(20)), (800, 500));
    });
}

/// A tape needs a name to be pasted, for as long as its page is there.
#[test]
fn a_tape_is_pasted_as_a_file() {
    alone(|| {
        let mut world = World::at_home().with("--tapes raw").open();
        open_apps(&mut world, 1);
        world.stage.app.use_dresser(Lens::Camcorder);
        world.pass(ms(700));
        world.steps("right-click; wait 400; click; wait 1000; click");
        world.wait("the tape", |w| w.stage.app.keepsakes.ids().next().is_some());
        world.steps("right-click; wait 400");
        let id = world.stage.app.keepsakes.ids().next().unwrap();
        world.take_out(Item::Keepsake(id));
        world.steps("right-click; wait 400");
        world.press(Does::Copy, "Add to clipboard");
        world.wait("a page", |world| world.on_top() == "Tape of ~");
        let said = world.stage.app.at_press(Does::Copy).unwrap().1;
        assert_eq!(said, "On your clipboard");
        world.steps("key esc; wait 400");
        let file = PathBuf::from(world.pastes(0, TEXT));
        assert!(file.starts_with(place().join("cache")), "{file:?}");
        assert!(file.to_str().unwrap().ends_with(".mp4"));
        assert!(fs::metadata(&file).unwrap().len() > 0);
        assert!(world.stage.app.unsaved().is_some());
        // Again, after something else: whoever pasted it finds it where it was.
        world.copies(0, "else");
        world.stage.app.release();
        world.take_out(Item::Keepsake(id));
        world.steps("right-click; wait 400");
        world.press(Does::Copy, "Add to clipboard");
        world.wait("its page", |world| world.on_top() == "Tape of ~");
        world.steps("key esc; wait 400");
        assert_eq!(world.pages(), ["Tape of ~", "else"]);
        assert!(file.exists());
        assert_eq!(PathBuf::from(world.pastes(0, TEXT)), file);
        world.lift_clipboard();
        world.steps("key delete; wait 300; key esc; wait 300");
        assert!(!file.exists());
        assert_eq!(world.pastes(0, TEXT), "else");
    });
}
