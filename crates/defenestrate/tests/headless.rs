//! Runs the real program without a display, with a real terminal in it.
//!
//! These need a working EGL and foot. `nix develop` and the flake's check have
//! both. Elsewhere the tests skip themselves, unless
//! DEFENESTRATE_REQUIRE_HEADLESS is set.

mod little_app;

use std::{
    env,
    fs::{self, File},
    io::BufReader,
    path::Path,
    process::Command,
};

const SIZE: (u32, u32) = (800, 500);

/// Run `steps`; false if this machine cannot run the test.
fn run(room: &Path, extra: &[&str], steps: &str) -> bool {
    let output = Command::new(env!("CARGO_BIN_EXE_defenestrate"))
        .arg(room)
        .args(["--headless", "--size", &format!("{}x{}", SIZE.0, SIZE.1)])
        .args(extra)
        .args(["--do", steps])
        // A plain shell, whatever the machine's own is set up to do.
        .env("SHELL", "/bin/sh")
        .output()
        .unwrap();
    if output.status.success() {
        return true;
    }
    let error = String::from_utf8_lossy(&output.stderr);
    let missing = error.contains("EGL without a display") || error.contains("no terminal called");
    if missing && env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_none() {
        eprintln!("skipped: {error}");
        return false;
    }
    panic!("{error}");
}

struct Picture(Vec<u8>);

impl Picture {
    fn open(path: &Path) -> Picture {
        let decoder = png::Decoder::new(BufReader::new(File::open(path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height), SIZE);
        Picture(pixels)
    }

    /// The share of pixels that `matches`, given red, green and blue.
    fn share(&self, matches: impl Fn(u8, u8, u8) -> bool) -> f32 {
        let pixels = self.0.chunks(4);
        let all = pixels.len() as f32;
        pixels.filter(|p| matches(p[0], p[1], p[2])).count() as f32 / all
    }

    fn red(&self) -> f32 {
        self.share(is_red)
    }

    /// The most red pixels in any one row, and in any one column.
    fn red_extent(&self) -> (usize, usize) {
        let red: Vec<bool> = self.0.chunks(4).map(|p| is_red(p[0], p[1], p[2])).collect();
        let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
        let row = |y: usize| (0..w).filter(|x| red[y * w + x]).count();
        let column = |x: usize| (0..h).filter(|y| red[y * w + x]).count();
        (
            (0..h).map(row).max().unwrap(),
            (0..w).map(column).max().unwrap(),
        )
    }
}

fn is_red(r: u8, g: u8, b: u8) -> bool {
    r > 190 && g < 30 && b < 30
}

/// Snapped, a window's pixels are the screen's pixels: the 660 by 420 window
/// covers exactly that many.
#[test]
fn snapping_is_pixel_for_pixel() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = tmp.path().join("shot.png");
    let steps = format!(
        "windows 1; wait 300; look -90 0; click; wait 600; screenshot {}",
        shot.display()
    );
    let terminal = "foot --config=/dev/null --override=colors-dark.background=ff0000";
    if run(tmp.path(), &["--terminal", terminal], &steps) {
        assert_eq!(Picture::open(&shot).red_extent(), (660, 420));
    }
}

#[test]
fn draws_a_room() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir(tmp.path().join("src")).unwrap();
    let shot = tmp.path().join("shot.png");
    let steps = format!("screenshot {}", shot.display());
    if !run(tmp.path(), &["--no-terminal"], &steps) {
        return;
    }
    let picture = Picture::open(&shot);
    let wood = picture.share(|r, g, b| r > 140 && r > g && g > b);
    let door = picture.share(|r, g, b| g > r.saturating_add(30) && g > b);
    assert!(wood > 0.4, "only {wood} of it is wood");
    assert!(door > 0.005, "only {door} of it is door");
    let opaque = picture.0.chunks(4).all(|p| p[3] == 255);
    assert!(opaque, "the desktop outside would show through");
}

/// Typing reaches the terminal, and what the terminal shows reaches the
/// picture: snapped, standing, and not at all after releasing.
#[test]
fn types_into_a_terminal_on_the_wall() {
    let tmp = tempfile::tempdir().unwrap();
    // `red` turns the whole terminal red.
    let red = "#!/bin/sh\nprintf '\\033[41m\\033[2J'\n";
    fs::write(tmp.path().join("red"), red).unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        // Turn to the terminal, which hangs to the left of the middle.
        "windows 1; wait 500; look -90 0; click; wait 500;
         type echo $PWD > proof; key enter; type sh red; key enter; wait 500;
         screenshot {}; key right-ctrl; wait 500; screenshot {};
         type wads; wait 100;
         shift-click; type echo standing > standing; key enter; wait 300; screenshot {}",
        shot("snapped.png").display(),
        shot("released.png").display(),
        shot("standing.png").display(),
    );
    let colours = "colors-dark.regular1=ff0000";
    let terminal = format!("foot --config=/dev/null --override={colours}");
    if !run(tmp.path(), &["--terminal", &terminal], &steps) {
        return;
    }

    let read = |name: &str| fs::read_to_string(shot(name)).unwrap();
    let room = tmp.path().canonicalize().unwrap();
    assert_eq!(read("proof").trim(), room.to_str().unwrap());
    assert_eq!(read("standing").trim(), "standing");

    let snapped = Picture::open(&shot("snapped.png")).red();
    let released = Picture::open(&shot("released.png")).red();
    let standing = Picture::open(&shot("standing.png")).red();
    assert!(snapped > 0.3, "snapped, only {snapped} is terminal");
    assert!(released > 0.01, "released, only {released} is terminal");
    assert!(released < snapped / 3.0, "releasing did not step back");
    assert!((standing - released).abs() < 0.02, "standing moved you");
}

const FOOT: &str = "foot --config=/dev/null";

/// Through a door by clicking, then out and in again by walking backwards.
/// Holding the key down does not take you through twice. Windows stay in the
/// room they were opened in, and programs start in the room you are in.
#[test]
fn goes_through_doors_and_back() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a");
    fs::create_dir(&a).unwrap();
    let steps = format!(
        "wait 200; look -191 23; click; room {a}; windows 0;
         key t; windows 1; wait 300; look -90 0; click; wait 500;
         type pwd > proof; key enter; wait 300; key right-ctrl; wait 500;
         look 90 0; key s 3000; room {top}; windows 0;
         key s 300; room {a}; windows 1",
        a = a.display(),
        top = tmp.path().display(),
    );
    if !run(tmp.path(), &["--terminal", FOOT, "--no-terminal"], &steps) {
        return;
    }
    let proof = fs::read_to_string(a.join("proof")).unwrap();
    assert_eq!(Path::new(proof.trim()), a.canonicalize().unwrap());
}

/// A directory made while you stand in the room gets a door that works, and
/// one that is deleted under you puts you in the room above.
#[test]
fn keeps_up_with_the_disk() {
    let tmp = tempfile::tempdir().unwrap();
    let new = tmp.path().join("new");
    let steps = format!(
        "windows 1; wait 300; look -90 0; click; wait 500;
         type mkdir new; key enter; wait 600; key right-ctrl; wait 500;
         look 90 0; look -191 23; click; room {new};
         key t; windows 1; wait 300; look -90 0; click; wait 500;
         type rmdir ../new; key enter; room {top}; windows 2",
        new = new.display(),
        top = tmp.path().display(),
    );
    if run(tmp.path(), &["--terminal", FOOT], &steps) {
        assert!(!new.exists());
    }
}

/// A portal leads to its target, whose way out is its own parent and not the
/// room you came from. A broken one leads nowhere.
#[test]
fn portals_lead_to_their_targets() {
    let tmp = tempfile::tempdir().unwrap();
    let start = tmp.path().join("start");
    let far = tmp.path().join("over/there");
    fs::create_dir(&start).unwrap();
    fs::create_dir_all(&far).unwrap();
    std::os::unix::fs::symlink(&far, start.join("jump")).unwrap();
    let steps = format!(
        "wait 200; look 151 23; click; room {}; wait 200; key s 3000; room {}",
        far.display(),
        tmp.path().join("over").display(),
    );
    run(&start, &["--no-terminal"], &steps);

    fs::remove_file(start.join("jump")).unwrap();
    std::os::unix::fs::symlink("/nowhere/at/all", start.join("jump")).unwrap();
    let steps = format!(
        "wait 200; look 151 23; click; wait 900; room {}",
        start.display()
    );
    run(&start, &["--no-terminal"], &steps);
}

fn make_dirs(room: &Path, count: usize) {
    for i in 0..count {
        fs::create_dir_all(room.join(format!("d{i}"))).unwrap();
    }
}

/// Aim at the lift from the entrance and step in.
const STEP_IN: &str = "look -191 0; click; wait 500";

/// Down by typing a name, up by walking backwards, and on to the next one. At
/// the board, the keys that walk and open terminals are only letters.
#[test]
fn rides_the_lift() {
    let tmp = tempfile::tempdir().unwrap();
    let top = tmp.path();
    make_dirs(top, 9);
    let steps = format!(
        "wait 200; {STEP_IN}; type wasdteq; wait 100; key esc; type D7; key enter;
         room {d7}; windows 0; key s 3000; room {top};
         key s 300; wait 500; key down; key enter; room {d8}",
        d7 = top.join("d7").display(),
        d8 = top.join("d8").display(),
        top = top.display(),
    );
    run(top, &["--terminal", FOOT, "--no-terminal"], &steps);

    // Out again without going anywhere, and T is back to opening terminals.
    let steps = format!(
        "wait 200; {STEP_IN}; key esc; wait 500; key t; windows 1; room {}",
        top.display()
    );
    run(top, &["--terminal", FOOT, "--no-terminal"], &steps);
}

/// More symlinks than fit on the walls go in the lift. One leads to its target,
/// and a broken one nowhere.
#[test]
fn the_lift_goes_to_portals() {
    let tmp = tempfile::tempdir().unwrap();
    let start = tmp.path().join("start");
    let far = tmp.path().join("over/there");
    make_dirs(&start, 2);
    fs::create_dir_all(&far).unwrap();
    for name in ["la", "lb", "lc"] {
        std::os::unix::fs::symlink(&far, start.join(name)).unwrap();
    }
    std::os::unix::fs::symlink("/nowhere/at/all", start.join("lost")).unwrap();
    let steps = format!(
        "wait 200; {STEP_IN}; type lost; key enter; wait 1500; room {};
         key esc; type lb; key enter; room {}; key s 3000; room {}",
        start.display(),
        far.display(),
        tmp.path().join("over").display(),
    );
    run(&start, &["--no-terminal"], &steps);
}

/// A seventh directory swaps the doors for a lift around you. Windows stay.
#[test]
fn a_lift_appears_when_the_doors_run_out() {
    let tmp = tempfile::tempdir().unwrap();
    make_dirs(tmp.path(), 6);
    let steps = format!(
        "windows 1; wait 300; look -90 0; click; wait 500;
         type mkdir new; key enter; wait 600; key right-ctrl; wait 500;
         look -101 0; click; wait 500; type new; key enter; room {}; windows 0",
        tmp.path().join("new").display(),
    );
    run(tmp.path(), &["--terminal", FOOT], &steps);
}

/// Clicking a folder in the cabinet hands that file to the opener.
#[test]
fn opens_a_file_from_the_cabinet() {
    let tmp = tempfile::tempdir().unwrap();
    let room = tmp.path().join("room");
    fs::create_dir(&room).unwrap();
    for n in 10..25 {
        fs::write(room.join(format!("{n}.txt")), "").unwrap();
    }
    let proof = tmp.path().join("proof");
    let opener = tmp.path().join("opener");
    let script = format!("#!/bin/sh\necho \"$1\" > '{}'\n", proof.display());
    fs::write(&opener, script).unwrap();
    let steps = "wait 200; look 219 43; click; wait 600; click; wait 500";
    let opener = format!("sh {}", opener.display());
    if !run(&room, &["--no-terminal", "--opener", &opener], steps) {
        return;
    }
    let opened = fs::read_to_string(proof).unwrap();
    let opened = Path::new(opened.trim());
    assert_eq!(opened.parent(), Some(&*room.canonicalize().unwrap()));
    assert!(opened.exists(), "{} is not a file", opened.display());
}

/// Not a test: this very program, run again as an app by the tests below.
#[test]
#[ignore = "the app the other tests open"]
fn little_app() {
    if let Some(log) = env::var_os("LITTLE_APP_LOG") {
        let stubborn = env::var_os("LITTLE_APP_STUBBORN").is_some();
        little_app::run(File::create(log).unwrap(), stubborn);
    }
}

/// Run `steps` with the little app on the wall. Returns its log.
fn with_little_app(tmp: &Path, stubborn: bool, steps: &str) -> Option<Vec<String>> {
    let log = tmp.join("log");
    let app = tmp.join("app");
    let script = format!(
        "#!/bin/sh\nexport LITTLE_APP_LOG='{}' {}\nexec '{}' --exact --ignored little_app\n",
        log.display(),
        if stubborn {
            "LITTLE_APP_STUBBORN=1"
        } else {
            ""
        },
        env::current_exe().unwrap().display(),
    );
    fs::write(&app, script).unwrap();
    let room = tmp.join("room");
    fs::create_dir_all(room.join("a")).unwrap();
    let terminal = format!("sh {}", app.display());
    let ran = run(&room, &["--terminal", &terminal], steps);
    ran.then(|| {
        let log = fs::read_to_string(log).unwrap();
        log.lines().map(str::to_owned).collect()
    })
}

fn is_blue(r: u8, g: u8, b: u8) -> bool {
    b > 190 && r < 30 && g < 30
}

fn is_green(r: u8, g: u8, b: u8) -> bool {
    g > 190 && r < 30 && b < 30
}

const SCREEN: f32 = (SIZE.0 * SIZE.1) as f32;

/// A menu shows at full sharpness, takes clicks, and closes when you click
/// beside it or let go of the window.
#[test]
fn menus_open_and_take_clicks() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; click; wait 500;
         click; wait 200; screenshot {}; look 100 60; click; wait 200;
         click; wait 200; look -60 -60; click; wait 200;
         click; wait 200; key right-ctrl; wait 500; screenshot {}",
        shot("menu.png").display(),
        shot("after.png").display(),
    );
    let Some(log) = with_little_app(tmp.path(), false, &steps) else {
        return;
    };
    let menu = Picture::open(&shot("menu.png")).share(is_green) * SCREEN;
    // Less a corner under the mouse pointer.
    assert!(
        (29_800.0..=30_000.0).contains(&menu),
        "{menu} pixels of menu"
    );
    assert_eq!(Picture::open(&shot("after.png")).share(is_green), 0.0);
    assert_eq!(
        log,
        [
            "click on Some(Window)",
            "click on Some(Menu)",
            "click on Some(Window)",
            "click on Some(Window)",
            "click on Some(Window)",
            "key 97 on Some(Menu)",
            "menu dismissed",
        ]
    );
}

/// A dialog opens in front of its window with the keyboard, and hands it back
/// on closing. A click moves between the two.
#[test]
fn dialogs_take_the_keyboard_and_give_it_back() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = tmp.path().join("dialog.png");
    let steps = format!(
        "windows 1; wait 300; look -90 0; click; wait 500;
         type d; windows 2; wait 500; screenshot {}; type a;
         look 220 0; click; wait 500; type b;
         look -220 0; click; wait 500; type d; wait 500; type c; wait 200",
        shot.display(),
    );
    let Some(log) = with_little_app(tmp.path(), false, &steps) else {
        return;
    };
    // At full size, 300 by 200, less the mouse pointer.
    let dialog = Picture::open(&shot).red() * SCREEN;
    assert!((59_500.0..=60_000.0).contains(&dialog), "{dialog} pixels");
    let keys: Vec<_> = log.iter().filter(|l| l.starts_with("key")).collect();
    assert_eq!(
        keys,
        [
            "key 32 on Some(Window)",
            "key 30 on Some(Dialog)",
            "key 48 on Some(Window)",
            "key 32 on Some(Dialog)",
            "key 46 on Some(Window)",
        ]
    );
}

/// Off the wall, through a door, and up in the next room.
#[test]
fn carries_a_window_to_another_room() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("room/a");
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; key e; wait 100; screenshot {};
         look 90 0; look -191 23; click; room {a}; windows 1; wait 100;
         key e; wait 200; screenshot {};
         key s 3000; room {}; windows 0",
        shot("held.png").display(),
        shot("hung.png").display(),
        tmp.path().join("room").display(),
        a = a.display(),
    );
    if with_little_app(tmp.path(), false, &steps).is_none() {
        return;
    }
    let held = Picture::open(&shot("held.png")).share(is_blue);
    let hung = Picture::open(&shot("hung.png")).share(is_blue);
    assert!((0.05..0.2).contains(&held), "holding {held}");
    assert!((0.01..0.3).contains(&hung), "hung {hung}");
}

/// What you carry rides along, out of the way while you are at the board.
#[test]
fn carries_a_window_in_the_lift() {
    let tmp = tempfile::tempdir().unwrap();
    let room = tmp.path().join("room");
    make_dirs(&room, 8);
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; key e; look -101 0; click; wait 700;
         screenshot {}; type d3; key enter; room {}; windows 1; wait 300; screenshot {}",
        shot("board.png").display(),
        room.join("d3").display(),
        shot("held.png").display(),
    );
    if with_little_app(tmp.path(), false, &steps).is_none() {
        return;
    }
    assert_eq!(Picture::open(&shot("board.png")).share(is_blue), 0.0);
    let held = Picture::open(&shot("held.png")).share(is_blue);
    assert!((0.05..0.2).contains(&held), "holding {held}");
}

/// Q asks the app to close, and a click on the real window throws what you
/// carry. An app with something to ask keeps its window, back on the wall.
#[test]
fn throws_windows_out() {
    for stubborn in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let shot = tmp.path().join("shot.png");
        let steps = if stubborn {
            format!(
                "windows 1; wait 300; look -90 0; key e; wait 100; look 383 0; click;
                 windows 2; wait 200; look -230 0; screenshot {}; key e; key q; windows 0",
                shot.display()
            )
        } else {
            format!(
                "windows 1; wait 300; look -90 0; key q; windows 0; screenshot {};
                 wait 1200; click",
                shot.display()
            )
        };
        let Some(log) = with_little_app(tmp.path(), stubborn, &steps) else {
            return;
        };
        let asked = log.iter().filter(|l| *l == "asked to close Window");
        assert_eq!(asked.count(), if stubborn { 2 } else { 1 });
        let picture = Picture::open(&shot);
        assert!(picture.share(is_blue) > 0.01, "nothing in the air");
        assert_eq!(picture.red() > 0.005, stubborn, "dialog");
    }
}
