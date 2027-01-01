//! Runs the real program without a display, with a real terminal in it.
//!
//! These need a working EGL and foot. `nix develop` and the flake's check have
//! both. Elsewhere the tests skip themselves, unless
//! DEFENESTRATE_REQUIRE_HEADLESS is set.

#![expect(clippy::disallowed_methods, reason = "the program runs by real time")]

mod little_app;
mod little_x11_app;
mod notifier;

use little_app::{Closing, Setup};
use notifier::Notifier;
use std::{
    env,
    fs::{self, File},
    io::BufReader,
    path::Path,
    process::Command,
    sync::{Condvar, Mutex},
    thread,
    time::Duration,
};

const SIZE: (u32, u32) = (800, 500);
/// The display tests pretend to be on, unless they name another, and the size
/// windows have on it: one that fits the picture.
const DISPLAY: &str = "990x630";
const WINDOW_SIZE: (usize, usize) = (656, 416);

/// Run `steps`; false if this machine cannot run the test.
fn run(room: &Path, extra: &[&str], steps: &str) -> bool {
    run_from(Some(room), None, extra, steps)
}

/// The same, with a home directory of your own. You start in `room`, or if
/// there is none, at the front door.
fn run_from(room: Option<&Path>, home: Option<&Path>, extra: &[&str], steps: &str) -> bool {
    run_with(room, home, &[], extra, steps)
}

/// Leave to run the program. Too many at once, and the apps in them take longer
/// than the steps wait.
struct Turn;

static RUNNING: Mutex<usize> = Mutex::new(0);
static DONE: Condvar = Condvar::new();

impl Turn {
    fn wait() -> Turn {
        let most = thread::available_parallelism().map_or(1, usize::from);
        let running = RUNNING.lock().unwrap();
        *DONE
            .wait_while(running, |running| *running >= most)
            .unwrap() += 1;
        Turn
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *RUNNING.lock().unwrap() -= 1;
        DONE.notify_one();
    }
}

fn run_with(
    room: Option<&Path>,
    home: Option<&Path>,
    set: &[(&str, std::path::PathBuf)],
    extra: &[&str],
    steps: &str,
) -> bool {
    let mut command = Command::new(env!("CARGO_BIN_EXE_defenestrate"));
    // Never your real home, nor your real trash.
    let nobody = tempfile::tempdir().unwrap();
    command.env("HOME", home.unwrap_or(nobody.path()));
    command.env("XDG_DATA_HOME", nobody.path().join("share"));
    command.env("XDG_CACHE_HOME", nobody.path().join("cache"));
    command.envs(set.iter().map(|(name, value)| (name, value)));
    // There are only so many names for sockets in one directory.
    let sockets = tempfile::tempdir().unwrap();
    command.env("XDG_RUNTIME_DIR", sockets.path());
    // Drawing without a GPU would take a thread for every core, each time.
    command.env("LP_NUM_THREADS", "1");
    let named = extra.contains(&"--display");
    let display = ["--display", DISPLAY].into_iter().filter(|_| !named);
    let turn = Turn::wait();
    let output = command
        .args(room)
        .args([
            "--headless",
            "--clock",
            "steps",
            "--size",
            &format!("{}x{}", SIZE.0, SIZE.1),
        ])
        .args(display)
        .args(extra)
        .args(["--do", steps])
        // A plain shell, whatever the machine's own is set up to do.
        .env("SHELL", "/bin/sh")
        .output()
        .unwrap();
    drop(turn);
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
        let (picture, size) = Picture::sized(path);
        assert_eq!(size, SIZE);
        picture
    }

    /// One that may be of another display.
    fn sized(path: &Path) -> (Picture, (u32, u32)) {
        let decoder = png::Decoder::new(BufReader::new(File::open(path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        (Picture(pixels), (info.width, info.height))
    }

    /// The share of pixels that `matches`, given red, green and blue.
    fn share(&self, matches: impl Fn(u8, u8, u8) -> bool) -> f32 {
        let pixels = self.0.chunks(4);
        let all = pixels.len() as f32;
        pixels.filter(|p| matches(p[0], p[1], p[2])).count() as f32 / all
    }

    /// The same, of the lower right, where you hold a window.
    fn held(&self, matches: impl Fn(u8, u8, u8) -> bool) -> f32 {
        self.part((0.6, 0.65), (1.0, 1.0), matches)
    }

    /// And of the corner that your bag shows up in.
    fn corner(&self, matches: impl Fn(u8, u8, u8) -> bool) -> f32 {
        self.part((0.0, 0.85), (0.2, 1.0), matches)
    }

    fn part(&self, from: (f32, f32), to: (f32, f32), matches: impl Fn(u8, u8, u8) -> bool) -> f32 {
        let (w, h) = (SIZE.0 as f32, SIZE.1 as f32);
        let mut part = Vec::new();
        for y in (from.1 * h) as usize..(to.1 * h) as usize {
            let row = y * SIZE.0 as usize;
            let (a, b) = (row + (from.0 * w) as usize, row + (to.0 * w) as usize);
            part.extend_from_slice(&self.0[a * 4..b * 4]);
        }
        Picture(part).share(matches)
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

/// The front of the bag.
fn is_leather(r: u8, g: u8, b: u8) -> bool {
    r.abs_diff(0x8a) < 6 && g.abs_diff(0x56) < 6 && b.abs_diff(0x36) < 6
}

fn is_red(r: u8, g: u8, b: u8) -> bool {
    r > 190 && g < 30 && b < 30
}

/// Snapped, a window's pixels are the screen's pixels: a window covers
/// exactly as many as it has.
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
        assert_eq!(Picture::open(&shot).red_extent(), WINDOW_SIZE);
    }
}

/// The same where the display's scale is not whole, on a wall and on the tablet.
#[test]
fn a_fractional_scale_is_pixel_for_pixel() {
    let red = "foot --config=/dev/null --override=colors-dark.background=ff0000";
    let tablet = format!("wait 200; {TABLET}; windows 1; wait 2000");
    std::thread::scope(|scope| {
        for (display, seen) in [
            // Windows of 328 by 208.
            ("750x480@1.5", (492, 312)),
            // Of 656 by 416, which only fit if drawn at 1.125.
            ("1485x945@1.5", (738, 468)),
        ] {
            for (extra, steps) in [
                (None, "windows 1; wait 300; look -90 0; click; wait 600"),
                (Some("--no-terminal"), tablet.as_str()),
            ] {
                scope.spawn(move || {
                    let tmp = tempfile::tempdir().unwrap();
                    let shot = tmp.path().join("shot.png");
                    let mut args = vec!["--display", display, "--terminal", red];
                    args.extend(extra);
                    let steps = format!("{steps}; screenshot {}", shot.display());
                    if run(tmp.path(), &args, &steps) {
                        assert_eq!(
                            Picture::open(&shot).red_extent(),
                            seen,
                            "{display} {extra:?}"
                        );
                    }
                });
            }
        }
    });
}

/// From a window too large for the picture you stand back until it fits.
#[test]
fn a_window_larger_than_the_picture_still_fits() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = tmp.path().join("shot.png");
    let steps = format!(
        "windows 1; wait 300; look -90 0; click; wait 600; screenshot {}",
        shot.display()
    );
    let terminal = "foot --config=/dev/null --override=colors-dark.background=ff0000";
    let extra = ["--display", "1920x1080", "--terminal", terminal];
    if run(tmp.path(), &extra, &steps) {
        let (w, h) = Picture::open(&shot).red_extent();
        // 1280 by 720, at 95% of the picture's width.
        assert!(w.abs_diff(760) <= 2 && h.abs_diff(427) <= 2, "{w} by {h}");
    }
}

/// An app that takes its picture down does not move you.
#[test]
fn the_view_stays_when_a_window_goes_blank() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = tmp.path().join("shot.png");
    let steps = format!(
        "windows 1; wait 300; look -90 0; click; wait 600; type h; wait 800; screenshot {}",
        shot.display()
    );
    if with_little_app(tmp.path(), false, &steps).is_some() {
        let dark = |r, g, b| (r, g, b) == (0x16, 0x18, 0x1d);
        let dark = Picture::open(&shot).share(dark) * SCREEN;
        let all = (WINDOW_SIZE.0 * WINDOW_SIZE.1) as f32;
        assert!((all * 0.98..=all).contains(&dark), "{dark} of {all}");
    }
}

/// On a tablet too large for the picture, the mouse is as quick over a dialog as
/// over its window.
#[test]
fn the_mouse_keeps_its_pace_on_a_shrunk_tablet() {
    let tmp = tempfile::tempdir().unwrap();
    // The dialog is 300 wide, but you see it at 178. Go 100 from its middle.
    let steps = format!(
        "wait 200; look 77 90; {TABLET}; windows 1; wait 600; type d; windows 2; wait 500;
         look 100 0; click; wait 300; type a; wait 200"
    );
    let extra = ["--no-terminal", "--display", "1920x1080"];
    if let Some(log) = little_app_with(tmp.path(), Some("room"), false, &extra, &steps) {
        assert!(log.iter().any(|l| l == "key 30 on Some(Window)"), "{log:?}");
    }
}

/// Wherever a window goes, its app hears of one size only.
#[test]
fn a_window_keeps_its_size_wherever_it_hangs() {
    let tmp = tempfile::tempdir().unwrap();
    let sizes = tmp.path().join("sizes");
    let script = format!("export LITTLE_APP_SIZES='{}'", sizes.display());
    fs::write(tmp.path().join("set"), script).unwrap();
    let steps = format!(
        "windows 1; wait 300; look -90 0; key e; wait 300; look 160 0; key e; wait 500; click;
         wait 500; key right-ctrl; wait 500; key e; wait 300; look -70 0; look -191 23; click;
         room {}; wait 300; key e; wait 500; windows 1",
        tmp.path().join("room/a").display()
    );
    if with_little_app(tmp.path(), false, &steps).is_some() {
        let mut sizes: Vec<_> = fs::read_to_string(&sizes)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        sizes.dedup();
        assert_eq!(sizes, [format!("{}x{}", WINDOW_SIZE.0, WINDOW_SIZE.1)]);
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
/// Open a terminal, which comes to your hands.
const ASK: &str = "key t; windows 1; wait 700";

/// Through a door by clicking, then out and in again by walking backwards.
/// Holding the key down does not take you through twice. Windows stay in the
/// room you hang them in, and programs start in the room you are in.
#[test]
fn goes_through_doors_and_back() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a");
    fs::create_dir(&a).unwrap();
    let steps = format!(
        "wait 200; look -191 23; click; room {a}; windows 0;
         {ASK}; look -90 0; key e; click; wait 500;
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
         {ASK}; look -90 0; key e; click; wait 500;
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
        "wait 200; look 660 23; click; room {}; wait 200; key s 3000; room {}",
        far.display(),
        tmp.path().join("over").display(),
    );
    run(&start, &["--no-terminal"], &steps);

    fs::remove_file(start.join("jump")).unwrap();
    std::os::unix::fs::symlink("/nowhere/at/all", start.join("jump")).unwrap();
    let steps = format!(
        "wait 200; look 660 23; click; wait 900; room {}",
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

/// Clicking a folder in the cabinet opens that, and another click hands its file
/// to the opener.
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
    let steps = "wait 200; look 219 43; click; wait 600; click; wait 400; click; wait 500";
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
        let closing = match env::var("LITTLE_APP_CLOSING").as_deref() {
            Err(_) => Closing::Quits,
            Ok("asks") => Closing::Asks,
            Ok("hangs") => Closing::Hangs,
            Ok("naps") => Closing::Naps,
            Ok("asks late") => Closing::AsksLate,
            Ok(other) => panic!("{other}?"),
        };
        let path = |name| env::var_os(name).map(std::path::PathBuf::from);
        let file = |name| path(name).map(|path| File::create(path).unwrap());
        let late = env::var("LITTLE_APP_LATE").map_or(0, |ms| ms.parse().unwrap());
        let parent = path("LITTLE_APP_PARENT").map(|parent| {
            let name = fs::read_to_string(parent).unwrap();
            (name, Duration::from_millis(late))
        });
        let setup = Setup {
            closing,
            asked: path("LITTLE_APP_ASKED"),
            frames: file("LITTLE_APP_FRAMES"),
            sizes: file("LITTLE_APP_SIZES"),
            plays: path("LITTLE_APP_PLAYS").is_some(),
            fills: path("LITTLE_APP_FILLS").is_some(),
            handle: path("LITTLE_APP_HANDLE"),
            prompt: env::var("LITTLE_APP_PROMPT").ok(),
            parent,
        };
        little_app::run(File::create(log).unwrap(), setup);
    }
}

#[test]
#[ignore = "the app that needs X11, which the other tests open"]
fn little_x11_app() {
    if let Some(log) = env::var_os("LITTLE_X11_LOG") {
        little_x11_app::run(File::create(log).unwrap());
    }
}

/// Run `steps` with the little app on the wall. Returns its log.
fn with_little_app(tmp: &Path, stubborn: bool, steps: &str) -> Option<Vec<String>> {
    with_little_app_and_home(tmp, None, stubborn, steps)
}

/// The same, with `tmp/HOME` for a home directory.
fn with_little_app_and_home(
    tmp: &Path,
    home: Option<&str>,
    stubborn: bool,
    steps: &str,
) -> Option<Vec<String>> {
    little_app_with(tmp, home, stubborn, &[], steps)
}

/// The same, but it only opens once you raise the tablet, and on that.
fn with_little_app_on_tablet(tmp: &Path, stubborn: bool, steps: &str) -> Option<Vec<String>> {
    little_app_with(tmp, Some("room"), stubborn, &["--no-terminal"], steps)
}

fn little_app_with(
    tmp: &Path,
    home: Option<&str>,
    stubborn: bool,
    extra: &[&str],
    steps: &str,
) -> Option<Vec<String>> {
    let home = home.map(|home| tmp.join(home));
    let log = tmp.join("log");
    let app = tmp.join("app");
    let script = format!(
        "#!/bin/sh\n[ -e '{0}/set' ] && . '{0}/set'\nexport LITTLE_APP_LOG='{1}' {2}\nexec '{3}' --exact --ignored little_app\n",
        tmp.display(),
        log.display(),
        if stubborn {
            "LITTLE_APP_CLOSING=asks"
        } else {
            ""
        },
        env::current_exe().unwrap().display(),
    );
    fs::write(&app, script).unwrap();
    let room = tmp.join("room");
    fs::create_dir_all(room.join("a")).unwrap();
    let terminal = format!("sh {}", app.display());
    let extra = [&["--terminal", &terminal], extra].concat();
    let ran = run_from(Some(&room), home.as_deref(), &extra, steps);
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
         click; menus 1; screenshot {}; look 100 60; click; menus 0;
         click; menus 1; look -60 -60; click; menus 0;
         click; menus 1; key right-ctrl; wait 500; screenshot {}",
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

/// The beeper covers no menu that hangs below its window, and is back after it.
#[test]
fn the_beeper_makes_way_for_a_menu() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 3500; look -90 0; click; wait 700; look -60 86; click; menus 1;
         wait 500; screenshot {}; look 50 40; click; menus 0; wait 500; screenshot {}",
        shot("menu.png").display(),
        shot("after.png").display(),
    );
    // So near that you do not see the floor, where menus end.
    let extra = ["--display", "870x540"];
    if little_app_with(tmp.path(), None, false, &extra, &steps).is_none() {
        return;
    }
    let (menu, after) = ["menu.png", "after.png"]
        .map(|name| Picture::open(&shot(name)))
        .into();
    // It reaches down to where the beeper is, and all of it shows.
    assert!(menu.part((0.2, 0.96), (0.6, 1.0), is_green) > 0.1);
    let green = menu.share(is_green) * SCREEN;
    assert!((29_600.0..=30_000.0).contains(&green), "{green}");
    assert_eq!(menu.share(is_top), 0.0);
    assert!(after.share(is_top) > 0.003);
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

/// The little app on the wall, and another that is like `set` says. That waits until X
/// in the first one lets it name its window if it wants to, and for two seconds if not.
fn with_another(desk: &Desk, set: &str) -> String {
    let handle = desk.path("handle").display().to_string();
    let wait = if set.contains("LITTLE_APP_PARENT") {
        format!("until [ -e '{handle}' ]; do sleep 0.05; done")
    } else {
        "sleep 2".into()
    };
    let script = format!(
        "({wait}; {}) &\n{}",
        little("other", desk, set),
        little("log", desk, &format!("LITTLE_APP_HANDLE='{handle}'")),
    );
    desk.terminal("both", &script)
}

/// What runs the little app in a script.
fn little(log: &str, desk: &Desk, set: &str) -> String {
    format!(
        "export LITTLE_APP_LOG='{}' {set}; exec '{}' --exact --ignored little_app",
        desk.path(log).display(),
        env::current_exe().unwrap().display(),
    )
}

/// The keys that one of them got.
fn keys(desk: &Desk, log: &str) -> Vec<String> {
    let mut lines = desk.lines(log);
    lines.retain(|line| line.starts_with("key"));
    lines
}

/// A dialog can be of another app's window, as file pickers are. It hangs on that and
/// has the keyboard if you type there, also if it only says so later.
#[test]
fn a_dialog_hangs_on_another_apps_window() {
    // The last one is in your hands until then, and the one before it in your bag.
    let cases = [
        ("picker", "0"),
        ("picker", "1500"),
        ("gcr-prompter", "1500"),
    ];
    each(&cases, |(name, late)| {
        let desk = Desk::new();
        let of = format!(
            "LITTLE_APP_PROMPT={name} LITTLE_APP_LATE={late} LITTLE_APP_PARENT='{}'",
            desk.path("handle").display()
        );
        let terminal = with_another(&desk, &of);
        let steps = format!(
            "windows 1; wait 300; look -90 0; click; wait 500; type x; windows 2; type a;
             wait 2500; screenshot {}; type b; type d; windows 1; type c; wait 200",
            desk.path("dialog.png").display(),
        );
        if !desk.run(&["--terminal", &terminal], &steps) {
            return;
        }
        let picture = desk.picture("dialog.png");
        let dialog = picture.red() * SCREEN;
        assert!((59_500.0..=60_000.0).contains(&dialog), "{dialog} pixels");
        // Below the window, whose frame looks alike.
        assert_eq!(picture.part((0.0, 0.93), (0.2, 1.0), is_leather), 0.0);
        assert_eq!(picture.part((0.93, 0.5), (1.0, 1.0), is_red), 0.0);
        let early = if *late == "0" {
            "key 30 on Some(Prompt)"
        } else {
            "key 30 on Some(Window)"
        };
        let mut keys = [keys(&desk, "log"), keys(&desk, "other")].concat();
        keys.sort();
        let mut wanted = [
            "key 45 on Some(Window)",
            early,
            "key 48 on Some(Prompt)",
            "key 32 on Some(Prompt)",
            "key 46 on Some(Window)",
        ];
        wanted.sort();
        assert_eq!(keys, wanted, "{name} {late}");
    });
}

const PROMPT: &str = "LITTLE_APP_PROMPT=gcr-prompter";
/// Of what you hold, the window itself is this much of the lower right at least.
const IN_HAND: f32 = 0.05;

/// A prompt that says nothing of a window comes to your hands, and what you held goes
/// into the bag. It gets no keys before you raise it.
#[test]
fn a_prompt_comes_to_your_hands() {
    let desk = Desk::new();
    let terminal = with_another(&desk, PROMPT);
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "windows 1; wait 300; look -90 0; key e; windows 2; wait 700; screenshot {};
         type b; key g; wait 600; screenshot {}; type a; type d; windows 1; wait 2500;
         screenshot {}",
        shot("held.png"),
        shot("raised.png"),
        shot("after.png"),
    );
    if !desk.run(&["--terminal", &terminal], &steps) {
        return;
    }
    let held = desk.picture("held.png");
    assert!(held.held(is_red) > IN_HAND && held.held(is_blue) == 0.0);
    assert!(held.corner(is_blue) > 0.01 && held.corner(is_red) == 0.0);
    // As sharp as on a wall, and as large as it likes.
    assert_eq!(desk.picture("raised.png").red_extent(), (300, 200));
    assert_eq!(
        keys(&desk, "other"),
        ["key 30 on Some(Prompt)", "key 32 on Some(Prompt)"]
    );
    let after = desk.picture("after.png");
    assert!(after.red() == 0.0 && after.corner(is_blue) > 0.01);
}

/// It waits if you hold up something else, and never types over you.
#[test]
fn a_prompt_leaves_you_typing() {
    each(&["click", "key e; wait 300; key g"], |begin| {
        let desk = Desk::new();
        let terminal = with_another(&desk, PROMPT);
        let shot = |name| desk.path(name).display().to_string();
        let steps = format!(
            "windows 1; wait 300; look -90 0; {begin}; windows 2; wait 500; type a;
             screenshot {}; key right-ctrl; wait 900; screenshot {};
             right-click; wait 500; type b; wait 200",
            shot("typing.png"),
            shot("held.png"),
        );
        if !desk.run(&["--terminal", &terminal], &steps) {
            return;
        }
        assert!(desk.picture("typing.png").share(is_blue) > 0.3, "{begin}");
        let held = desk.picture("held.png");
        assert!(held.held(is_red) > IN_HAND, "{begin}");
        assert_eq!(held.corner(is_red), 0.0, "{begin}");
        assert_eq!(keys(&desk, "log")[0], "key 30 on Some(Window)", "{begin}");
        assert_eq!(keys(&desk, "other"), ["key 48 on Some(Prompt)"], "{begin}");
    });
}

/// Nobody sees it from the porch. You have it in your hands once you are back.
#[test]
fn a_prompt_waits_while_you_are_locked_out() {
    let desk = Desk::new();
    let terminal = with_another(&desk, &format!("{PROMPT}; sleep 2"));
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "windows 1; {LOCK}; wait 1000; screenshot {}; windows 2; wait 300; screenshot {};
         {UNLOCK}; wait 700; screenshot {}",
        shot("before.png"),
        shot("opened.png"),
        shot("back.png"),
    );
    if !desk.run(&["--terminal", &terminal], &steps) {
        return;
    }
    assert!(same(&desk.path("before.png"), &desk.path("opened.png")));
    assert!(desk.picture("back.png").held(is_red) > IN_HAND);
}

/// One that is there before your first terminal does not take that one's place.
#[test]
fn a_prompt_is_not_taken_for_a_terminal() {
    let desk = Desk::new();
    // On its own, as if the bus had started it.
    let script = format!(
        "( ({}) & )\nsleep 2\n{}",
        little("other", &desk, PROMPT),
        little("log", &desk, ""),
    );
    let terminal = desk.terminal("late", &script);
    let steps = format!(
        "windows 1; wait 500; windows 2; wait 700; screenshot {}",
        desk.path("shot.png").display()
    );
    if !desk.run(&["--terminal", &terminal], &steps) {
        return;
    }
    let picture = desk.picture("shot.png");
    assert!(picture.held(is_red) > IN_HAND && picture.share(is_blue) > 0.005);
    assert_eq!(picture.corner(is_leather), 0.0);
}

/// Any window can be used from your hands, with its menus and dialogs. Those stay in
/// front of it when you lower it.
#[test]
fn a_window_is_raised_in_your_hands() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; key e; wait 300; look 167 90; right-click; wait 600;
         click; menus 1; screenshot {}; look 100 60; click; menus 0; look -60 -60;
         type d; windows 2; wait 500; screenshot {}; type a;
         look 220 0; click; wait 300; type b; key right-ctrl; wait 600; screenshot {};
         key g; wait 500; type c; key right-ctrl; wait 500; look -167 -90; key e; wait 500;
         screenshot {}",
        shot("menu.png").display(),
        shot("dialog.png").display(),
        shot("lowered.png").display(),
        shot("hung.png").display(),
    );
    let Some(log) = with_little_app(tmp.path(), false, &steps) else {
        return;
    };
    let menu = Picture::open(&shot("menu.png")).share(is_green) * SCREEN;
    assert!((29_800.0..=30_000.0).contains(&menu), "{menu} of menu");
    let dialog = Picture::open(&shot("dialog.png")).red() * SCREEN;
    assert!((59_500.0..=60_000.0).contains(&dialog), "{dialog} pixels");
    let lowered = Picture::open(&shot("lowered.png"));
    assert!(lowered.held(is_blue) > 0.03 && lowered.held(is_red) > 0.01);
    let hung = Picture::open(&shot("hung.png"));
    assert!(hung.red() > 0.0 && hung.held(is_red) == 0.0);
    let keys: Vec<_> = log.iter().filter(|l| l.starts_with("key")).collect();
    assert_eq!(
        keys,
        [
            "key 32 on Some(Window)",
            "key 30 on Some(Dialog)",
            "key 48 on Some(Window)",
            "key 97 on Some(Window)",
            "key 46 on Some(Dialog)",
            "key 97 on Some(Dialog)",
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
        assert_eq!(picture.red() > 0.003, stubborn, "dialog");
    }
}

/// It turns over in the air, so that you see its back, and once it has left you see it
/// only through the real window, which opens for it and shuts again.
#[test]
fn what_you_throw_goes_out_through_the_opening() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; key e; wait 300; look 335 0; key w 900; look 60 0;
         wait 300; key q; windows 0; wait 380; screenshot {}; wait 200; screenshot {};
         wait 3000; screenshot {}",
        shot("back.png").display(),
        shot("out.png").display(),
        shot("after.png").display()
    );
    if with_little_app(tmp.path(), false, &steps).is_none() {
        return;
    }
    let picture = |name| Picture::open(&shot(name));
    let plywood = |r: u8, g: u8, b: u8| {
        // In any shade.
        let of = |part: u8, colour: f32| part as f32 / colour;
        let (r, g, b) = (of(r, 201.0), of(g, 154.0), of(b, 104.0));
        r < 1.05 && r > 0.55 && (r - g).abs() < 0.02 && (r - b).abs() < 0.02
    };
    let [back, out, after] = ["back.png", "out.png", "after.png"].map(picture);
    // Between the cabinet's plant and the sun.
    let seen = |p: &Picture| p.part((0.3, 0.3), (0.55, 0.6), plywood);
    let (seen, wall) = (seen(&back), seen(&after));
    assert!(seen > wall + 0.1, "{seen} of its back, and {wall} without");

    // All that is different is in the opening: the window, and the open halves. Lower
    // down there are your hands and the caption.
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    let (mut changed, mut least, mut most) = (0, (w, h), (0, 0));
    for (i, (a, b)) in out.0.chunks(4).zip(after.0.chunks(4)).enumerate() {
        let (x, y) = (i % w, i / w);
        if a != b && y < 315 {
            changed += 1;
            least = (least.0.min(x), least.1.min(y));
            most = (most.0.max(x), most.1.max(y));
        }
    }
    assert!(changed > 1000, "{changed} pixels");
    assert!(
        least.0 >= OPENING.0.0
            && least.1 >= OPENING.0.1
            && most.0 <= OPENING.1.0
            && most.1 <= OPENING.1.1,
        "from {least:?} to {most:?}"
    );
}

/// Where the real window is in those pictures.
const OPENING: ((usize, usize), (usize, usize)) = ((350, 115), (526, 360));

/// Fire at the bare wall ahead of the entrance.
const FIRE: &str = "look 60 0; right-click; wait 600";
/// From the entrance of the home room, go back through the foyer's portal.
const WAY_BACK: &str = "look 1128 0; click";

/// Home and back by clicking, then home by walking into a wall and falling
/// through the floor. Firing at home closes nothing, and no portal is ever on
/// the disk.
#[test]
fn the_portal_gun_takes_you_home_and_back() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    // A child of home, whose own door you must not come out of.
    let far = home.join("far");
    fs::create_dir_all(&far).unwrap();
    let extra = ["--no-terminal"];
    let go = |steps: String| run_from(Some(&far), Some(&home), &extra, &steps);
    let (at_home, away) = (home.display(), far.display());
    let ran = go(format!(
        "wait 200; {FIRE}; click; room {at_home}; right-click; wait 500;
         {WAY_BACK}; room {away}; wait 200; key g; wait 600; room {away}"
    ));
    if !ran {
        return;
    }
    go(format!("wait 200; {FIRE}; key w 3000; room {at_home}"));
    go(format!(
        "wait 200; look 0 300; right-click; wait 600; key w 2000; room {at_home}"
    ));
    // The graphics driver keeps a hidden cache at home.
    let names = |dir: &Path| {
        let entries = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name());
        let mut names: Vec<_> = entries.collect();
        names.retain(|name| !name.as_encoded_bytes().starts_with(b"."));
        names
    };
    assert!(names(&far).is_empty());
    assert_eq!(names(&home), ["far"]);
}

/// If the directory you fired from goes while you are at home, so does the
/// portal, and you stay where you are.
#[test]
fn a_portal_to_a_deleted_directory_closes() {
    let tmp = tempfile::tempdir().unwrap();
    let (home, far) = (tmp.path().join("home"), tmp.path().join("far"));
    fs::create_dir(&home).unwrap();
    fs::create_dir(&far).unwrap();
    let steps = format!(
        "windows 1; wait 300; look -90 0; click; wait 500;
         type cd / && sleep 4 && rmdir {away}; key enter; key right-ctrl; wait 500;
         look 90 0; {FIRE}; click; room {at_home}; wait 4000;
         {WAY_BACK}; wait 800; room {at_home}; key w 400; room {at_home}",
        away = far.display(),
        at_home = home.display(),
    );
    if run_from(Some(&far), Some(&home), &["--terminal", FOOT], &steps) {
        assert!(!far.exists());
    }
}

/// What you carry comes along through the portal.
#[test]
fn a_window_goes_home_with_you() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    fs::create_dir(&home).unwrap();
    let steps = format!(
        "windows 1; wait 300; {FIRE}; look -150 0; key e; look 150 0; click;
         room {}; windows 1; key e; wait 200; {WAY_BACK}; room {}; windows 0",
        home.display(),
        tmp.path().join("room").display(),
    );
    with_little_app_and_home(tmp.path(), Some("home"), false, &steps);
}

/// From the entrance of the home room, take the second gun off the rack and
/// turn back.
const TAKE_2: &str = "wait 200; look -487 -56; wait 100; click; wait 700; look 487 56";
/// The same for the third.
const TAKE_3: &str = "wait 200; look -487 -33; wait 100; click; wait 700; look 487 33";
/// Through the portal you just shot into the second workspace.
const INTO_2: &str = "click; workspace 2; wait 200";
/// From where you arrive in a workspace.
const WAY_OUT: &str = "look 1428 0; click";
/// Home again by the way out, from a portal shot with `FIRE`, to the second
/// row of the rack.
const TO_THE_RACK: &str = "look 270 -27; wait 100";

/// Run `steps` from the entrance of a home with `far/deep` in it.
fn at_home(terminal: &str, steps: &str) -> Option<tempfile::TempDir> {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    fs::create_dir_all(home.join("far/deep")).unwrap();
    let extra = ["--no-terminal", "--terminal", terminal];
    let steps = steps.replace("HOME", home.to_str().unwrap());
    run_from(Some(&home), Some(&home), &extra, &steps).then_some(tmp)
}

/// A window in a workspace is there when you come back, also if you put the
/// gun on the rack meanwhile. Programs there start in your home.
#[test]
fn a_workspace_keeps_its_windows() {
    let steps = format!(
        "{TAKE_2}; {FIRE}; {INTO_2}; windows 0; {ASK}; key e; wait 700; windows 1;
         click; wait 500; type pwd > proof; key enter; wait 300; key right-ctrl; wait 500;
         {WAY_OUT}; room HOME; windows 0; wait 300;
         {TO_THE_RACK}; click; wait 300; key 2; right-click; wait 700;
         click; wait 700; look -270 27; right-click; wait 700; {INTO_2}; windows 1"
    );
    let Some(tmp) = at_home(FOOT, &steps) else {
        return;
    };
    let home = tmp.path().join("home").canonicalize().unwrap();
    let proof = fs::read_to_string(home.join("proof")).unwrap();
    assert_eq!(Path::new(proof.trim()), home);
}

/// With its gun on the rack there is no way into a workspace.
#[test]
fn a_gun_on_the_rack_is_not_in_your_hands() {
    // Take it and put it back, then try to draw it. The home gun does nothing
    // at home.
    let steps = "wait 200; look -487 -56; wait 100; click; wait 700; click; wait 700;
                 look 487 56; key 2; wait 500; look 60 0; right-click; wait 700; click;
                 wait 1500; room HOME";
    at_home(FOOT, steps);
}

/// From one workspace into another, and out of that to the directory you were
/// in before both. If that is gone, to the nearest one above it.
#[test]
fn workspaces_lead_back_to_the_last_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let far = home.join("far");
    let deep = far.join("deep");
    let go = |middle: &str, end: &Path| {
        fs::create_dir_all(&deep).unwrap();
        // The portal gun home, both guns, back, and in with the second.
        let steps = format!(
            "wait 200; {FIRE}; click; room {home}; {TAKE_2}; {TAKE_3}; {WAY_BACK}; room {deep};
             wait 300; key 2; wait 500; right-click; wait 700; {INTO_2};
             key 3; wait 500; {FIRE}; click; workspace 3; wait 200; {middle}
             {WAY_OUT}; room {end}",
            home = home.display(),
            deep = deep.display(),
            end = end.display(),
        );
        let extra = ["--no-terminal", "--terminal", FOOT];
        run_from(Some(&deep), Some(&home), &extra, &steps)
    };
    if !go("", &deep) {
        return;
    }
    let remove = format!(
        "{ASK}; key e; wait 700; click; wait 500; type rmdir far/deep; key enter; wait 500;
         key right-ctrl; wait 500;"
    );
    go(&remove, &far);
    assert!(!deep.exists());
}

/// Its own gun fizzles in a workspace, and the portal gun takes you home.
#[test]
fn a_workspace_has_no_way_to_itself() {
    let steps = format!(
        "{TAKE_2}; {FIRE}; {INTO_2}; {FIRE}; click; wait 1500; workspace 2;
         scroll -1; wait 500; right-click; wait 700; click; room HOME"
    );
    at_home(FOOT, &steps);
}

/// An app in a workspace you left is not asked to draw. Logging out asks it
/// all the same, and it can keep you in.
#[test]
fn an_app_in_a_workspace_rests_until_you_log_out() {
    let tmp = tempfile::tempdir().unwrap();
    let frames = tmp.path().join("frames");
    let steps = format!(
        "{TAKE_2}; {FIRE}; {INTO_2}; {ASK}; key e; wait 700; {WAY_OUT}; room {}; wait 3000",
        tmp.path().join("room").display()
    );
    let script = format!("export LITTLE_APP_FRAMES='{}'", frames.display());
    fs::write(tmp.path().join("set"), script).unwrap();
    let before = ["--no-terminal"];
    let Some(_) = little_app_with(tmp.path(), Some("room"), true, &before, &steps) else {
        return;
    };
    let seen = fs::metadata(&frames).unwrap();
    assert!(seen.len() > 10, "only {} frames", seen.len());
    let rested = seen.modified().unwrap().elapsed().unwrap();
    assert!(rested.as_millis() > 2500, "rested for {rested:?}");

    let steps = format!("{steps}; look 48 10; click; wait 7000; windows 0");
    let log = little_app_with(tmp.path(), Some("room"), true, &before, &steps).unwrap();
    let asked = log.iter().filter(|l| *l == "asked to close Window");
    assert_eq!(asked.count(), 1);
}

/// With no directory named, you start at the front door. Turn round.
const TO_THE_DOOR: &str = "wait 200; look 1428 0";

#[test]
fn the_front_door_logs_you_out_unless_you_step_back() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    fs::create_dir(&home).unwrap();
    let go = |steps: &str| {
        let steps = format!("{TO_THE_DOOR}; {steps}");
        run_from(None, Some(&home), &["--no-terminal"], &steps)
    };
    if !go("click; wait 1000; logged-out") {
        return;
    }
    go("key w 700; logged-out");
    // Anything after logging out is an error, so this shows that you stay. And
    // that you can still leave later.
    go("key w 700; key s 400; wait 2500; key t; look 0 0; click; logged-out");
}

/// Logging out closes the apps. One with something to ask keeps you in, be it
/// here or in another room.
#[test]
fn logging_out_asks_the_apps_first() {
    let asked = |log: &[String]| log.iter().filter(|l| *l == "asked to close Window").count();
    // From the entrance, through the arch.
    const LEAVE: &str = "look 1428 0; click";
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let tmp = tempfile::tempdir().unwrap();
            let steps = format!("windows 1; wait 300; {LEAVE}; wait 1000; logged-out");
            let log = with_little_app_and_home(tmp.path(), Some("room"), false, &steps);
            assert!(log.is_none_or(|log| asked(&log) == 1));
        });
        scope.spawn(|| {
            let tmp = tempfile::tempdir().unwrap();
            let steps = format!("windows 1; wait 300; {LEAVE}; windows 2; wait 1000; windows 2");
            let log = with_little_app_and_home(tmp.path(), Some("room"), true, &steps);
            assert!(log.is_none_or(|log| asked(&log) == 1));
        });
        scope.spawn(|| {
            let tmp = tempfile::tempdir().unwrap();
            let home = tmp.path().join("home");
            fs::create_dir(&home).unwrap();
            let steps = format!(
                "windows 1; wait 300; {FIRE}; click; room {}; {LEAVE}; wait 7000; windows 0",
                home.display()
            );
            let log = with_little_app_and_home(tmp.path(), Some("home"), true, &steps);
            assert!(log.is_none_or(|log| asked(&log) == 1));
        });
    });
}

/// From the entrance of the home room: into bed, and to Sleep.
const TO_SLEEP: &str = "look 475 116; click; wait 900; look 0 -40; click";

/// Choosing Sleep locks. The clock wakes you, and you stand beside the bed.
#[test]
fn choosing_to_sleep_locks() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look 475 116; click; wait 900; look 0 -40; screenshot {};
         click; wait 3000; key esc; wait 600; key esc; click; screenshot {}; screenshot 2 {};
         {UNLOCK}; wait 600; screenshot {}; screenshot 2 {}; windows 1",
        shot("lying.png").display(),
        shot("asleep.png").display(),
        shot("dark-2.png").display(),
        shot("awake.png").display(),
        shot("lit-2.png").display(),
    );
    let Some(log) = little_app_with(tmp.path(), Some("room"), false, &MONITOR, &steps) else {
        return;
    };
    let white = Picture::open(&shot("lying.png")).share(|r, g, b| r.min(g).min(b) > 250);
    assert!(white > 0.02, "no sign to click");
    assert!(black(&shot("asleep.png")) > 0.6, "you are up");
    assert!(black(&shot("awake.png")) < 0.1, "you never woke up");
    let there = |name| Picture::sized(&shot(name)).0;
    let black = |r: u8, g: u8, b: u8| r.max(g).max(b) < 40;
    assert_eq!(there("dark-2.png").share(black), 1.0);
    assert!(there("lit-2.png").share(is_grass) > 0.3);
    assert!(!log.iter().any(|line| line.contains("close")), "{log:?}");
}

/// Until your eyes are shut you can still get up, and a click does not stop
/// them. Awake again, you do not lie in bed but stand there.
#[test]
fn you_can_think_again_before_you_sleep() {
    let cases = [
        ("wait 200; key esc; wait 1500", false),
        ("wait 200; key right-ctrl; wait 1500", false),
        ("wait 200; click; key a; wait 1500", true),
        ("wait 1500; key esc; wait 300", true),
    ];
    each(&cases, |(then, asleep)| {
        let desk = Desk::new();
        let (room, shot) = (desk.path("room"), desk.path("shot.png"));
        let steps = format!(
            "wait 300; {TO_SLEEP}; {then}; screenshot {}",
            shot.display()
        );
        if run_from(Some(&room), Some(&room), &["--no-terminal"], &steps) {
            assert_eq!(black(&shot) > 0.6, *asleep, "{then}");
        }
    });
}

fn black(shot: &Path) -> f32 {
    Picture::open(shot).share(|r, g, b| r.max(g).max(b) < 40)
}

/// How much of the lawn you see: a lot from up at the window, else hardly any.
fn lawn(shot: &Path) -> f32 {
    Picture::open(shot).share(|r, g, b| {
        let near = |a: u8, b: u8| a.abs_diff(b) < 8;
        near(r, 0x86) && near(g, 0xbe) && near(b, 0x74)
    })
}

/// From the entrance of the home room.
const AT_THE_WINDOW: &str = "look 200 0";
const AT_THE_BUTTON: &str = "look 1571 28";

/// Out of the window it takes two clicks, but not a double click, and you can
/// step back in between. It only pretends: the app is still there.
#[test]
fn jumping_out_of_the_window_only_pretends() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; {AT_THE_WINDOW}; click; wait 100; click; wait 1500; screenshot {};
         key s; wait 800; screenshot {};
         click; wait 900; click; wait 2500; screenshot {}; screenshot 2 {};
         wait 3800; screenshot {}; screenshot 2 {}; windows 1",
        shot("sill.png").display(),
        shot("back.png").display(),
        shot("black.png").display(),
        shot("dark-2.png").display(),
        shot("awake.png").display(),
        shot("lit-2.png").display(),
    );
    let Some(log) = little_app_with(tmp.path(), Some("room"), false, &MONITOR, &steps) else {
        return;
    };
    let seen = lawn(&shot("sill.png"));
    assert!(seen > 0.25, "you are not at the window: {seen}");
    let seen = lawn(&shot("back.png"));
    assert!(seen < 0.1, "you did not step back: {seen}");
    assert!(black(&shot("black.png")) > 0.95, "you did not jump");
    assert!(black(&shot("awake.png")) < 0.1, "you never woke up");
    let there = |name| Picture::sized(&shot(name)).0;
    let black = |r: u8, g: u8, b: u8| r.max(g).max(b) < 40;
    assert_eq!(there("dark-2.png").share(black), 1.0);
    assert!(there("lit-2.png").share(is_grass) > 0.3);
    assert!(!log.iter().any(|line| line.contains("close")), "{log:?}");
}

/// So does the button, and its cover falls shut when you look away.
#[test]
fn the_button_only_pretends() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; {AT_THE_BUTTON}; click; wait 100; click; wait 2500; screenshot {};
         look 300 0; wait 1200; look -300 0; click; wait 2500; screenshot {};
         click; wait 2600; screenshot {}; screenshot 2 {};
         wait 3800; screenshot {}; screenshot 2 {}; windows 1",
        shot("lifted.png").display(),
        shot("again.png").display(),
        shot("black.png").display(),
        shot("dark-2.png").display(),
        shot("awake.png").display(),
        shot("lit-2.png").display(),
    );
    let Some(log) = little_app_with(tmp.path(), Some("room"), false, &MONITOR, &steps) else {
        return;
    };
    let dark = |name| black(&shot(name));
    assert!(dark("lifted.png") < 0.5, "a double click was enough");
    assert!(dark("again.png") < 0.5, "the cover stayed open");
    assert!(dark("black.png") > 0.95, "the button did nothing");
    assert!(dark("awake.png") < 0.1, "you never woke up");
    let there = |name| Picture::sized(&shot(name)).0;
    let black = |r: u8, g: u8, b: u8| r.max(g).max(b) < 40;
    assert_eq!(there("dark-2.png").share(black), 1.0);
    assert!(there("lit-2.png").share(is_grass) > 0.3);
    assert!(!log.iter().any(|line| line.contains("close")), "{log:?}");
}

/// Everything a computer was told that is none.
fn told(log: &Path) -> String {
    let told = fs::read_to_string(log).unwrap();
    told.lines().collect::<Vec<_>>().join(" ")
}

/// How often the little app was asked to close.
fn closings(log: &[String]) -> usize {
    log.iter().filter(|l| *l == "asked to close Window").count()
}

/// Given a computer, both ways out close the apps, and only then turn it off. It
/// stays black after that.
#[test]
fn shutting_down_closes_the_apps_and_then_the_computer() {
    let cases = [
        format!("{AT_THE_WINDOW}; click; wait 900; click"),
        format!("{AT_THE_BUTTON}; click; wait 700; click"),
    ];
    each(&cases, |click| {
        let tmp = tempfile::tempdir().unwrap();
        let path = |name: &str| tmp.path().join(name);
        let (told_to, black_shot) = (path("told"), path("black.png"));
        let extra = ["--power-log", &told_to.display().to_string()];
        let steps = format!(
            "windows 1; wait 300; {click}; windows 0; wait 6000; screenshot {}",
            black_shot.display()
        );
        let log = little_app_with(tmp.path(), Some("room"), false, &extra, &steps);
        if let Some(log) = log {
            assert_eq!(closings(&log), 1, "{click}");
            assert_eq!(told(&told_to), "off", "{click}");
            assert!(black(&black_shot) > 0.95, "you woke up: {click}");
        }
    });
}

/// Whatever is in the way, the computer is not told, or you wake up again, and
/// you are never left in the dark.
#[test]
fn a_shutdown_can_be_called_off() {
    struct Case {
        what: &'static str,
        stubborn: bool,
        steps: &'static str,
        closings: usize,
        told: &'static str,
    }
    let case = |what, stubborn, steps, closings, told| Case {
        what,
        stubborn,
        steps,
        closings,
        told,
    };
    let cases = [
        case("a question", true, "click; windows 2; wait 5000", 1, ""),
        case(
            "no leave",
            false,
            "power refuses A lock; click; wait 5000; windows 1",
            0,
            "",
        ),
        case(
            "no answer",
            false,
            "power mute; click; wait 5000; windows 1",
            0,
            "",
        ),
        case(
            "Esc while it goes dark",
            false,
            "click; windows 0; wait 1000; key esc; wait 4000",
            1,
            "",
        ),
        case(
            "the release key",
            false,
            "click; windows 0; wait 1000; key right-ctrl; wait 4000",
            1,
            "",
        ),
        case(
            "it will not after all",
            false,
            "power fails It is broken; click; windows 0; wait 7000",
            1,
            "off",
        ),
    ];
    each(&cases, |case| {
        let what = case.what;
        let tmp = tempfile::tempdir().unwrap();
        let path = |name: &str| tmp.path().join(name);
        let (told_to, shot) = (path("told"), path("shot.png"));
        let extra = ["--power-log", &told_to.display().to_string()];
        let steps = format!(
            "windows 1; wait 300; {AT_THE_BUTTON}; click; wait 700; {}; screenshot {}",
            case.steps,
            shot.display()
        );
        let log = little_app_with(tmp.path(), Some("room"), case.stubborn, &extra, &steps);
        if let Some(log) = log {
            assert_eq!(closings(&log), case.closings, "{what}: {log:?}");
            assert_eq!(told(&told_to), case.told, "{what}");
            assert!(black(&shot) < 0.5, "in the dark after {what}");
        }
    });
}

/// An app that has hung keeps you in once, and the next time no more.
#[test]
fn a_hung_app_is_left_behind_the_second_time() {
    let again = "wait 1000; look 0 0; click; wait 700; click; wait 8000";
    // One that came to its senses in between gets another warning.
    let cases = [
        ("hangs", "", ""),
        ("hangs", again, "off"),
        ("naps", again, ""),
    ];
    each(&cases, |(closing, again, wanted)| {
        let tmp = tempfile::tempdir().unwrap();
        let told_to = tmp.path().join("told");
        let script = format!("export LITTLE_APP_CLOSING={closing}");
        fs::write(tmp.path().join("set"), script).unwrap();
        let extra = ["--power-log", &told_to.display().to_string()];
        let steps = format!(
            "windows 1; wait 300; {AT_THE_BUTTON}; click; wait 700; click; wait 5500; {again}"
        );
        if little_app_with(tmp.path(), Some("room"), false, &extra, &steps).is_some() {
            assert_eq!(told(&told_to), *wanted, "{closing}");
        }
    });
}

/// It closes its window, and then thinks of something to ask while it goes dark.
#[test]
fn a_window_that_opens_late_keeps_the_computer_on() {
    let tmp = tempfile::tempdir().unwrap();
    let (told_to, shot) = (tmp.path().join("told"), tmp.path().join("shot.png"));
    fs::write(
        tmp.path().join("set"),
        "export LITTLE_APP_CLOSING='asks late'",
    )
    .unwrap();
    let extra = ["--power-log", &told_to.display().to_string()];
    let steps = format!(
        "windows 1; wait 300; {AT_THE_BUTTON}; click; wait 700; click; windows 0; windows 1;
         wait 6000; screenshot {}",
        shot.display()
    );
    if little_app_with(tmp.path(), Some("room"), false, &extra, &steps).is_some() {
        assert_eq!(told(&told_to), "");
        assert!(black(&shot) < 0.5, "you are in the dark");
    }
}

/// Whatever you were about to do, it is off, and the clock is there afterwards.
#[test]
fn closing_the_lid_calls_everything_off() {
    let lid = "power lid; wait 7000";
    let cases = [
        // While it asks whether it may, while the apps close, and in the dark.
        (
            false,
            format!("{AT_THE_BUTTON}; click; wait 700; power mute; click; {lid}"),
        ),
        (
            false,
            format!("{AT_THE_BUTTON}; click; wait 700; click; windows 0; wait 800; {lid}"),
        ),
        (
            false,
            format!("{AT_THE_WINDOW}; click; wait 900; click; windows 0; wait 300; {lid}"),
        ),
        (
            true,
            format!("{AT_THE_BUTTON}; click; wait 700; click; {lid}"),
        ),
    ];
    each(&cases, |(stubborn, steps)| {
        let tmp = tempfile::tempdir().unwrap();
        let (told_to, shot) = (tmp.path().join("told"), tmp.path().join("shot.png"));
        let extra = ["--power-log", &told_to.display().to_string()];
        let steps = format!(
            "windows 1; wait 300; {steps}; screenshot {}",
            shot.display()
        );
        if little_app_with(tmp.path(), Some("room"), *stubborn, &extra, &steps).is_some() {
            assert_eq!(told(&told_to), "ready", "{steps}");
            assert!(clock_shows(&shot), "{steps}");
        }
    });
}

/// Once the computer was told to turn off you cannot think again. If you are locked out
/// then and it stays on, you get up from the bed, not from the lawn.
#[test]
fn locked_out_while_it_turns_off_you_wake_up_in_bed() {
    let cases = [
        format!("{AT_THE_WINDOW}; click; wait 900; click; wait 6000; lock now"),
        format!("{AT_THE_BUTTON}; click; wait 700; click; wait 6000; lock now"),
    ];
    let shots = Mutex::new(Vec::new());
    each(&cases, |before| {
        let tmp = tempfile::tempdir().unwrap();
        let (told_to, shot) = (tmp.path().join("told"), tmp.path().join("shot.png"));
        let log = told_to.display().to_string();
        let extra = ["--no-terminal", "--power-log", &log];
        let steps = format!(
            "wait 300; {before}; wait 300; {UNLOCK}; wait 1000; screenshot {}",
            shot.display()
        );
        if run_from(Some(tmp.path()), Some(tmp.path()), &extra, &steps) {
            assert_eq!(told(&told_to), "off", "{before}");
            shots.lock().unwrap().push(Picture::open(&shot).0);
        }
    });
    if let [one, other] = &shots.into_inner().unwrap()[..] {
        assert!(one == other, "one of them is not beside the bed");
    }
}

/// Logging out as well: you are locked out, and not let in when an app stays.
#[test]
fn closing_the_lid_ends_logging_out() {
    let tmp = tempfile::tempdir().unwrap();
    let (told_to, shot) = (tmp.path().join("told"), tmp.path().join("shot.png"));
    let locked = tmp.path().join("locked.png");
    let extra = ["--power-log", &told_to.display().to_string()];
    // The app has hung, so nothing but patience ends it.
    fs::write(tmp.path().join("set"), "export LITTLE_APP_CLOSING=hangs").unwrap();
    let steps = format!(
        "windows 1; wait 300; look 1428 0; click; wait 2300; power lid; wait 500;
         screenshot {}; wait 7000; screenshot {}",
        locked.display(),
        shot.display()
    );
    if little_app_with(tmp.path(), Some("room"), false, &extra, &steps).is_some() {
        assert!(same(&locked, &shot), "somebody came in");
    }
}

/// Whether the alarm clock is there to see.
fn clock_shows(shot: &Path) -> bool {
    let dial = |r: u8, g: u8, b: u8| (r, g, b) == (0x2b, 0x24, 0x40);
    Picture::open(shot).share(dial) > 0.02
}

/// The bed suspends the computer once you have snored, and nodding off only on
/// battery. Whoever asked, it goes dark before that, and the clock is there after.
#[test]
fn sleeping_suspends_the_computer() {
    let bed = format!("wait 300; {TO_SLEEP}");
    let slept = "sleep ready";
    let cases = [
        (format!("{bed}; wait 6500"), slept, true),
        // Not while the clock is there, but once it has gone.
        (format!("{bed}; wait 3000; key esc; wait 4000"), "", true),
        (
            format!("{bed}; wait 3000; key esc; wait 23500"),
            slept,
            true,
        ),
        (format!("{bed}; wait 2000; {UNLOCK}; wait 5000"), "", false),
        (format!("power refuses A lock; {bed}; wait 6500"), "", false),
        (format!("power restless; {bed}; wait 6500"), slept, true),
        (format!("{LOCK}; wait 5000"), "", false),
        (format!("power battery; {LOCK}; wait 5000"), slept, true),
        ("wait 300; power lid; wait 1000".into(), "ready", true),
    ];
    each(&cases, |(steps, wanted, clock)| {
        let tmp = tempfile::tempdir().unwrap();
        let (told_to, shot) = (tmp.path().join("told"), tmp.path().join("shot.png"));
        let log = told_to.display().to_string();
        let extra = [
            "--no-terminal",
            "--power-log",
            &log,
            "--suspend-after",
            "2s",
        ];
        let steps = format!("{steps}; screenshot {}", shot.display());
        if run_from(Some(tmp.path()), Some(tmp.path()), &extra, &steps) {
            // Again on battery, as nobody touches anything.
            let told = told(&told_to);
            let first = told.split(' ').take(2).collect::<Vec<_>>().join(" ");
            assert_eq!(first, *wanted, "{steps}");
            assert_eq!(clock_shows(&shot), *clock, "{steps}");
        }
    });
}

/// At home too, what you carry goes out of the window and you do not. The next
/// click only takes you up to it.
#[test]
fn throwing_a_window_out_at_home_shuts_nothing_down() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = tmp.path().join("sill.png");
    let steps = format!(
        "windows 1; wait 300; look -59 0; key e; wait 100; look 259 0; click; windows 0;
         wait 1200; click; wait 3000; screenshot {}",
        shot.display()
    );
    let Some(log) = with_little_app_and_home(tmp.path(), Some("room"), false, &steps) else {
        return;
    };
    let asked = log.iter().filter(|l| *l == "asked to close Window");
    assert_eq!(asked.count(), 1);
    assert!(lawn(&shot) > 0.25, "you are not at the window");
}

/// From the entrance of the home room.
const AT_THE_KEY: &str = "look 1289 28";
/// Through the front door, as soon as the key has turned.
const LOCK_UP: &str = "look 1289 28; click; wait 2300";
/// Asleep at once, as if you had been nodding off for long enough.
const LOCK: &str = "nod 12000";
/// Long enough for either lock, and for the light to clear or your eyes to open.
const UNLOCK: &str = "type x; key enter; wait 2200";

fn same(a: &Path, b: &Path) -> bool {
    Picture::open(a).0 == Picture::open(b).0
}

/// In the middle of typing. The very next picture shows nothing at all, no key
/// gets through, and afterwards the window has the keyboard again.
#[test]
fn locks_while_you_type_and_gives_it_all_back() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; click; wait 3000; type a; screenshot {};
         {LOCK}; screenshot {}; wait 600; click; look 50 50; type hunter2; wait 300;
         screenshot {}; key esc; {UNLOCK}; screenshot {}; type b; wait 200; windows 1",
        shot("before.png").display(),
        shot("first.png").display(),
        shot("locked.png").display(),
        shot("after.png").display(),
    );
    let Some(log) = with_little_app(tmp.path(), false, &steps) else {
        return;
    };
    let first = Picture::open(&shot("first.png")).0;
    let plain = first.chunks(4).all(|p| p == &first[..4]);
    assert!(plain, "the first picture shows something");
    let window = |name| Picture::open(&shot(name)).share(is_blue);
    assert_eq!(window("locked.png"), 0.0);
    assert!(window("before.png") > 0.1, "no window to come back to");
    assert!(same(&shot("before.png"), &shot("after.png")), "you moved");
    let keys: Vec<_> = log.iter().filter(|l| l.starts_with("key")).collect();
    assert_eq!(keys, ["key 30 on Some(Window)", "key 48 on Some(Window)",]);
}

/// The porch gives nothing away: not what is open, nor where you are, nor what
/// you type, nor how long that is once the key is full.
#[test]
fn the_porch_looks_the_same_to_everyone() {
    let shoot = |tmp: &Path, name: &str, app: bool, typed: &str| {
        let steps = format!(
            "wait 300; {LOCK_UP}; type {typed}; wait 300; screenshot {}",
            tmp.join(name).display()
        );
        if app {
            let steps = format!("windows 1; {steps}");
            with_little_app_and_home(tmp, Some("room"), false, &steps).is_some()
        } else {
            run_from(Some(tmp), Some(tmp), &["--no-terminal"], &steps)
        }
    };
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::create_dir(b.path().join("secret plans")).unwrap();
    let (one, two) = std::thread::scope(|scope| {
        let one = scope.spawn(|| shoot(a.path(), "one.png", true, "correct horse"));
        let two = scope.spawn(|| shoot(b.path(), "two.png", false, "0123456789"));
        (one.join().unwrap(), two.join().unwrap())
    });
    if one && two {
        let (one, two) = (a.path().join("one.png"), b.path().join("two.png"));
        assert!(same(&one, &two));
    }
}

/// Enter with nothing typed rattles the key and leaves you out.
#[test]
fn a_blank_key_opens_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "wait 200; {LOCK_UP}; wait 500; screenshot {}; key enter; wait 500; screenshot {};
         wait 1500; screenshot {}; {UNLOCK}; screenshot {}",
        shot("locked.png").display(),
        shot("rattling.png").display(),
        shot("still.png").display(),
        shot("inside.png").display(),
    );
    let home = Some(tmp.path());
    if !run_from(home, home, &["--no-terminal"], &steps) {
        return;
    }
    assert!(!same(&shot("locked.png"), &shot("rattling.png")));
    assert!(same(&shot("locked.png"), &shot("still.png")));
    assert!(!same(&shot("locked.png"), &shot("inside.png")));
}

/// What opens a real lock in the tests below. It takes Shift, and a space.
const WORD: &str = "Pa55 word";

/// A real lock opens for the password, and for nothing else. Until then no key
/// gets to the app, and afterwards they all do.
#[test]
fn a_real_lock_opens_only_for_the_password() {
    let right = format!("type {WORD}; key enter; wait 2200");
    let cases = [
        (format!("{right}; type b"), true),
        (format!("type {WORD}!; key enter; wait 2500; type b"), false),
        ("type Pa55; key enter; wait 2500; type b".into(), false),
        ("key enter; wait 2500; type b".into(), false),
        // What was wrong is gone, and the next try is a new one.
        (
            format!("type no; key enter; wait 2500; {right}; type b"),
            true,
        ),
        // Without waiting for the clunk to end.
        (
            format!("type no; key enter; wait 300; {right}; type b"),
            true,
        ),
        (format!("type no; key esc; {right}; type b"), true),
        (
            format!("type {WORD}x; key backspace; key enter; wait 2200; type b"),
            true,
        ),
        // Nothing is listening meanwhile, not even to the right one.
        (
            format!(
                "lock slow 900; type no; key enter; type {WORD}; wait 2500; key enter; wait 2500; type b"
            ),
            false,
        ),
        (
            format!("lock slow 900; type {WORD}; key enter; key esc; wait 3200; type b"),
            true,
        ),
        (format!("lock broken; {right}; type b"), false),
        (format!("lock mute; {right}; type b"), false),
        // What it was as you locked it is what counts.
        (format!("lock gone; {right}; type b"), true),
        (
            "lock gone; type no; key enter; wait 2500; type b".into(),
            false,
        ),
    ];
    each(&cases, |(then, opens)| {
        let tmp = tempfile::tempdir().unwrap();
        let steps = format!(
            "windows 1; wait 300; look -90 0; click; wait 700; {LOCK}; wait 300; {then}; wait 200"
        );
        let extra = ["--password-is", WORD];
        let Some(log) = little_app_with(tmp.path(), None, false, &extra, &steps) else {
            return;
        };
        let keys: Vec<_> = log.iter().filter(|l| l.starts_with("key")).collect();
        let wanted: &[&str] = if *opens {
            &["key 48 on Some(Window)"]
        } else {
            &[]
        };
        assert_eq!(keys, wanted, "{then}");
    });
}

/// The same at the front door, where you can see whether you are in.
#[test]
fn a_real_key_turns_only_for_the_password() {
    let cases = [
        (format!("type {WORD}; key enter; wait 2200"), true),
        (
            format!("lock slow 1500; type {WORD}; key enter; wait 3500"),
            true,
        ),
        ("type nope; key enter; wait 2500".into(), false),
        // Without waiting for the rattle to end.
        (
            format!("type no; key enter; wait 600; type {WORD}; key enter; wait 2200"),
            true,
        ),
        (
            "lock broken; type nope; key enter; wait 2500; type x; key esc; wait 300".into(),
            false,
        ),
        (
            "lock says No more; type nope; key enter; wait 2500; type x; key esc; wait 300".into(),
            false,
        ),
    ];
    each(&cases, |(then, opens)| {
        let tmp = tempfile::tempdir().unwrap();
        let shot = |name: &str| tmp.path().join(name);
        let steps = format!(
            "wait 200; {LOCK_UP}; wait 500; screenshot {}; {then}; screenshot {}",
            shot("locked.png").display(),
            shot("then.png").display(),
        );
        let extra = ["--no-terminal", "--password-is", WORD];
        if run_from(Some(tmp.path()), Some(tmp.path()), &extra, &steps) {
            let still = same(&shot("locked.png"), &shot("then.png"));
            assert_eq!(still, !opens, "{then}");
        }
    });
}

/// Where there is nobody to ask it says that it pretends, and does.
#[test]
fn a_lock_that_cannot_check_locks_nobody_out() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = tmp.path().join("shot.png");
    let steps = format!(
        "lock gone; {LOCK}; wait 300; {UNLOCK}; screenshot {}",
        shot.display()
    );
    let extra = ["--no-terminal", "--password-is", WORD];
    if run(tmp.path(), &extra, &steps) {
        assert!(!clock_shows(&shot));
        assert!(black(&shot) < 0.6, "still asleep");
    }
}

/// Whatever was about to let you in, or out, does not once the lid was shut or logind
/// said to lock. An answer that comes late is for a try that is over.
#[test]
fn nothing_opens_a_door_that_was_locked_meanwhile() {
    let try_it = format!("type {WORD}; key enter");
    let late = format!("lock slow 900; {try_it}; wait 500");
    let cases = [
        // At the clock: while it thinks, as it rings, and as you get up.
        (format!("{LOCK}; wait 300; {late}"), true, false),
        (format!("{LOCK}; wait 300; {try_it}; wait 300"), true, true),
        (format!("{LOCK}; wait 300; {try_it}; wait 1100"), true, true),
        // On the porch: before it is locked, while it thinks, and as the door opens.
        ("look 1289 28; click; wait 900".into(), false, true),
        (format!("{LOCK_UP}; {late}"), false, false),
        (format!("{LOCK_UP}; {try_it}; wait 700"), false, true),
        // Anywhere else you are put to sleep.
        ("wait 300".into(), true, true),
        (
            format!("{AT_THE_BUTTON}; click; wait 700; click; wait 800"),
            true,
            true,
        ),
    ];
    for how in ["power lid", "lock now", "lock slept"] {
        each(&cases, |(before, clock, by_logind)| {
            // Somebody who is locked out already stays where they are.
            if how == "lock now" && !by_logind {
                return;
            }
            let tmp = tempfile::tempdir().unwrap();
            let shot = |name: &str| tmp.path().join(name);
            let log = shot("told").display().to_string();
            // The rest of that password would open it if it still counted.
            let steps = format!(
                "wait 300; {before}; {how}; wait 1800; key enter; wait 1600; key esc; wait 400;
                 screenshot {}; key s; key esc; wait 1500; screenshot {}",
                shot("shut.png").display(),
                shot("still.png").display(),
            );
            let extra = ["--no-terminal", "--password-is", WORD, "--power-log", &log];
            if run_from(Some(tmp.path()), Some(tmp.path()), &extra, &steps) {
                assert_eq!(clock_shows(&shot("shut.png")), *clock, "{before}; {how}");
                assert!(
                    same(&shot("shut.png"), &shot("still.png")),
                    "{before}; {how}"
                );
            }
        });
    }
}

/// Nor does a real lock tell how long the password is, once the key is full.
#[test]
fn a_real_lock_does_not_count_for_others() {
    let tmp = tempfile::tempdir().unwrap();
    let shots: Vec<_> = [LOCK_UP, LOCK]
        .into_iter()
        .flat_map(|lock| {
            let typed = ["0123456789", "correct horse x"];
            typed.map(|typed| {
                let shot = tmp
                    .path()
                    .join(format!("{}-{}.png", lock.len(), typed.len()));
                let steps = format!(
                    "wait 300; {lock}; wait 300; type {typed}; wait 1500; screenshot {}",
                    shot.display()
                );
                let extra = ["--no-terminal", "--password-is", WORD];
                run_from(Some(tmp.path()), Some(tmp.path()), &extra, &steps).then_some(shot)
            })
        })
        .collect();
    if let [Some(porch), Some(longer), Some(clock), Some(more)] = &shots[..] {
        assert!(same(porch, longer), "the key is longer");
        assert!(same(clock, more), "the clock is wound further");
    }
}

/// A display that is plugged in while you are locked out is as dark as the others.
#[test]
fn a_new_display_is_dark_while_you_are_locked_out() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = tmp.path().join("second.png");
    let steps = format!(
        "wait 300; {LOCK}; wait 300; plug 800x500; wait 300; screenshot 2 {}",
        shot.display()
    );
    let extra = ["--no-terminal", "--password-is", WORD];
    if run(tmp.path(), &extra, &steps) {
        let picture = Picture::open(&shot).0;
        assert!(picture.chunks(4).all(|p| p == &picture[..4]));
        assert!(black(&shot) > 0.99);
    }
}

/// The key beside the door locks, whatever is in your hands, and closes
/// nothing. Halfway through a door you do not nod off, but arrive.
#[test]
fn locks_with_your_hands_full_and_on_the_way() {
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let tmp = tempfile::tempdir().unwrap();
            let shot = |name: &str| tmp.path().join(name);
            let steps = format!(
                "windows 1; wait 300; look -59 0; key e; look 59 0; {AT_THE_KEY}; wait 3000;
                 screenshot {}; click; wait 500; screenshot {}; {UNLOCK}; wait 500;
                 screenshot {}; windows 1",
                shot("before.png").display(),
                shot("locked.png").display(),
                shot("after.png").display(),
            );
            let home = Some("room");
            let Some(log) = with_little_app_and_home(tmp.path(), home, false, &steps) else {
                return;
            };
            let held = |name| Picture::open(&shot(name)).share(is_blue);
            assert!(held("before.png") > 0.05, "nothing in your hands");
            assert_eq!(held("locked.png"), 0.0);
            assert!((held("before.png") - held("after.png")).abs() < 0.001);
            assert!(!log.iter().any(|line| line.contains("close")), "{log:?}");
        });
        scope.spawn(|| {
            let tmp = tempfile::tempdir().unwrap();
            fs::create_dir(tmp.path().join("a")).unwrap();
            let steps = format!(
                "wait 200; look -191 23; click; wait 100; nod 11000; wait 1500; room {}",
                tmp.path().join("a").display()
            );
            run(tmp.path(), &["--no-terminal"], &steps);
        });
    });
}

/// Taking the key hides the room at once, but until it has turned you can go
/// back in without a password. Not after that.
#[test]
fn the_key_leaves_a_moment_to_think_again() {
    let wood = |r: u8, g: u8, b: u8| r > 200 && r > g && g > b;
    std::thread::scope(|scope| {
        for (steps, inside) in [
            ("click; wait 1000; key esc", true),
            ("click; wait 1000; key right-ctrl", true),
            ("click; wait 1000; key s", false),
            ("click; wait 2400; key esc", false),
            // The first character is not lost.
            ("click; wait 500; type x; key enter", true),
        ] {
            scope.spawn(move || {
                let tmp = tempfile::tempdir().unwrap();
                let shot = |name: &str| tmp.path().join(name);
                // Only the click comes before the first picture.
                let (first, rest) = steps.split_once("; ").unwrap();
                let steps = format!(
                    "wait 200; {AT_THE_KEY}; {first}; screenshot {}; {rest}; wait 2500;
                     screenshot {}",
                    shot("first.png").display(),
                    shot("end.png").display()
                );
                let home = Some(tmp.path());
                if !run_from(home, home, &["--no-terminal"], &steps) {
                    return;
                }
                let first = Picture::open(&shot("first.png")).0;
                let plain = first.chunks(4).all(|p| p == &first[..4]);
                assert!(plain, "{rest}: the first picture shows something");
                let seen = Picture::open(&shot("end.png")).share(wood);
                assert_eq!(seen > 0.3, inside, "{rest}: {seen}");
            });
        }
    });
}

/// While the key still turns you can go back in, and no app hears of it.
#[test]
fn turning_back_closes_nothing() {
    const LEAVE: &str = "look 1428 0; click";
    let shot = |tmp: &Path| tmp.join("inside.png");
    std::thread::scope(|scope| {
        for back in ["key esc", "key right-ctrl", "key s"] {
            scope.spawn(move || {
                let tmp = tempfile::tempdir().unwrap();
                let steps = format!(
                    "windows 1; wait 300; {LEAVE}; wait 1000; {back}; wait 2500;
                     screenshot {}; windows 1",
                    shot(tmp.path()).display()
                );
                let home = Some("room");
                let log = with_little_app_and_home(tmp.path(), home, false, &steps);
                let Some(log) = log else { return };
                assert!(!log.iter().any(|line| line.contains("close")), "{log:?}");
                let wood = |r: u8, g: u8, b: u8| r > 200 && r > g && g > b;
                let inside = Picture::open(&shot(tmp.path())).share(wood);
                assert!(inside > 0.3, "after {back} you are not back in: {inside}");
            });
        }
    });
}

/// Unlocked at the porch you are just inside the front door, wherever you stood.
#[test]
fn the_front_door_leads_into_the_foyer() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let home = Some(tmp.path());
    let fresh = format!("wait 4000; screenshot {}", shot("fresh.png").display());
    let back = format!(
        "wait 4000; {LOCK_UP}; {UNLOCK}; wait 1500; screenshot {}",
        shot("back.png").display()
    );
    // With no room named you start there.
    if run_from(None, home, &["--no-terminal"], &fresh)
        && run_from(home, home, &["--no-terminal"], &back)
    {
        assert!(same(&shot("fresh.png"), &shot("back.png")));
    }
}

/// Your eyes sink, and anything opens them again. That is all it does.
#[test]
fn anything_jars_you_awake() {
    let stirs = [
        "key b",
        "click",
        "scroll 1",
        "look 1 0",
        "key right-ctrl",
        // It peeks up.
        "key volume-up; wait 2600",
    ];
    each(&stirs, |stir| {
        let tmp = tempfile::tempdir().unwrap();
        let shot = |name: &str| tmp.path().join(name);
        let steps = format!(
            "windows 1; wait 300; look -90 0; click; wait 3000; type a; screenshot {};
             nod 7100; wait 200; screenshot {}; {stir}; wait 500; screenshot {}; nod 11000; key c;
             wait 1500; type e; wait 200; menus 0; screenshot {}",
            shot("before.png").display(),
            shot("nodding.png").display(),
            shot("jarred.png").display(),
            shot("after.png").display(),
        );
        let Some(log) = with_little_app(tmp.path(), false, &steps) else {
            return;
        };
        let nodding = black(&shot("nodding.png"));
        assert!((0.4..0.95).contains(&nodding), "{nodding} of it is dark");
        assert!(same(&shot("before.png"), &shot("jarred.png")), "{stir}");
        assert!(same(&shot("before.png"), &shot("after.png")), "{stir}");
        assert_eq!(
            log,
            ["key 30 on Some(Window)", "key 18 on Some(Window)"],
            "{stir}"
        );
    });
}

/// Left alone you nod off, and then it is locked. Not in a headless run, unless
/// it is told when.
#[test]
fn doing_nothing_locks() {
    let cases = [
        (Some("1s"), "wait 14500", true),
        (Some("1s"), "wait 7000; look 1 0; wait 7500", false),
        (Some("never"), "wait 14500", false),
        (None, "wait 14500", false),
        (None, "nod; wait 12700", true),
    ];
    each(&cases, |(after, then, asleep)| {
        let tmp = tempfile::tempdir().unwrap();
        let shot = tmp.path().join("shot.png");
        let steps = format!("{then}; click; wait 600; screenshot {}", shot.display());
        let mut extra = vec!["--no-terminal"];
        extra.extend(after.iter().flat_map(|after| ["--sleep-after", after]));
        if run(tmp.path(), &extra, &steps) {
            let dial = |r: u8, g: u8, b: u8| (r, g, b) == (0x2b, 0x24, 0x40);
            let clock = Picture::open(&shot).share(dial) > 0.02;
            assert_eq!(clock, *asleep, "{after:?}: {then}");
        }
    });
}

/// The clock looks the same whatever you have open and however much you typed,
/// and goes away with what you typed. Nothing typed does not ring it.
#[test]
fn the_clock_gives_nothing_away() {
    let shoot = |tmp: &Path, name: &str, app: bool, typed: &str| {
        let steps = format!(
            "wait 300; {LOCK}; {typed}; wait 700; screenshot {}; key esc; wait 200; key enter;
             wait 1600; key enter; wait 2500; screenshot {}",
            tmp.join(name).display(),
            tmp.join("still.png").display()
        );
        if app {
            let steps = format!("windows 1; look -90 0; click; {steps}");
            with_little_app(tmp, false, &steps).is_some()
        } else {
            run(tmp, &["--no-terminal"], &steps)
        }
    };
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (one, two) = std::thread::scope(|scope| {
        let one = scope.spawn(|| shoot(a.path(), "one.png", true, "type correct horse battery"));
        let two = scope.spawn(|| shoot(b.path(), "two.png", false, "type x"));
        (one.join().unwrap(), two.join().unwrap())
    });
    if one && two {
        let (one, two) = (a.path().join("one.png"), b.path().join("two.png"));
        assert!(same(&one, &two));
        let still = [&a, &b].map(|tmp| tmp.path().join("still.png"));
        assert!(same(&still[0], &still[1]));
        assert!(!same(&one, &still[0]), "the hammer is still cocked");
        assert!(black(&still[0]) > 0.6, "you are up");
    }
}

/// A video player keeps you awake while you could be watching: not from your
/// bag.
#[test]
fn a_video_keeps_you_awake() {
    each(
        &[(true, false), (false, false), (true, true)],
        |(plays, packed)| {
            let tmp = tempfile::tempdir().unwrap();
            let shot = tmp.path().join("shot.png");
            if *plays {
                fs::write(tmp.path().join("set"), "export LITTLE_APP_PLAYS=1").unwrap();
            }
            // Off the wall, and into the bag.
            let pack = if *packed {
                "look -59 0; key e; wait 300; scroll 1; wait 700"
            } else {
                "wait 1000"
            };
            let steps = format!(
                "windows 1; wait 300; {pack}; nod 11000; wait 1500; screenshot {}",
                shot.display()
            );
            if with_little_app(tmp.path(), false, &steps).is_some() {
                let asleep = black(&shot) > 0.99;
                assert_eq!(
                    asleep,
                    !plays || *packed,
                    "plays: {plays}, packed: {packed}"
                );
            }
        },
    );
}

/// From the gun to the tablet, and up with it.
const TABLET: &str = "scroll 1; right-click";
/// At the door to `a`, from the entrance of a room with only that.
const AT_A: &str = "look -191 23";

/// The tablet's screen is as sharp as a window you snapped to, whichever way
/// you look.
#[test]
fn the_tablet_is_pixel_for_pixel() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = tmp.path().join("shot.png");
    let steps = format!(
        "wait 200; look 137 -61; {TABLET}; windows 1; wait 3000; screenshot {}",
        shot.display()
    );
    let terminal = "foot --config=/dev/null --override=colors-dark.background=ff0000";
    if run(
        tmp.path(),
        &["--no-terminal", "--terminal", terminal],
        &steps,
    ) {
        assert_eq!(Picture::open(&shot).red_extent(), WINDOW_SIZE);
    }
}

/// Like the gun, the other things you hold leave the left button to the room.
#[test]
fn a_left_click_reaches_the_room_whatever_you_hold() {
    std::thread::scope(|scope| {
        for wheel in ["scroll 1", "scroll -1"] {
            scope.spawn(move || {
                let tmp = tempfile::tempdir().unwrap();
                let steps = format!(
                    "windows 1; wait 300; {wheel}; wait 500; look -90 0; click; wait 500; key b;
                     key right-ctrl; wait 500; look 90 0; {AT_A}; click; room {}",
                    tmp.path().join("room/a").display()
                );
                let Some(log) = with_little_app(tmp.path(), false, &steps) else {
                    return;
                };
                let typed = log.iter().any(|l| l == "key 48 on Some(Window)");
                assert!(typed, "{wheel}: {log:?}");
            });
        }
    });
}

/// A window you type in gets Tab and the wheel. Neither changes what you hold:
/// the gun still clicks doors afterwards.
#[test]
fn a_window_gets_tab_and_the_wheel() {
    let tmp = tempfile::tempdir().unwrap();
    let steps = format!(
        "windows 1; wait 300; look -90 0; click; wait 500; key tab; scroll 1; wait 100;
         key right-ctrl; wait 500; look 90 0; {AT_A}; click; room {}",
        tmp.path().join("room/a").display()
    );
    let Some(log) = with_little_app(tmp.path(), false, &steps) else {
        return;
    };
    assert!(log.iter().any(|l| l == "key 15 on Some(Window)"), "{log:?}");
}

/// Space takes you up and back to exactly where you stood, once however long
/// you hold it, also if you look in the bag on the way. The name of the room has
/// to go first, or the pictures differ in that.
#[test]
fn space_hops_and_lands() {
    let tmp = tempfile::tempdir().unwrap();
    let room = tmp.path().join("room");
    fs::create_dir_all(room.join("a")).unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "wait 3500; screenshot {}; key space 200; screenshot {}; wait 600; screenshot {};
         key space 1200; screenshot {};
         key space 150; key tab; wait 700; key tab; wait 700; screenshot {}",
        shot("before").display(),
        shot("up").display(),
        shot("after").display(),
        shot("held").display(),
        shot("bag").display(),
    );
    if !run(&room, &["--no-terminal"], &steps) {
        return;
    }
    assert!(!same(&shot("before"), &shot("up")), "still on the floor");
    for landed in ["after", "held", "bag"] {
        assert!(same(&shot("before"), &shot(landed)), "{landed}");
    }
}

#[test]
fn a_window_gets_space() {
    let tmp = tempfile::tempdir().unwrap();
    let steps = "windows 1; wait 300; look -90 0; click; wait 500; key space; wait 100";
    let Some(log) = with_little_app(tmp.path(), false, steps) else {
        return;
    };
    assert!(log.iter().any(|l| l == "key 57 on Some(Window)"), "{log:?}");
}

/// The bag is a look down and back up, to exactly where you looked. What you
/// take from it is in your hands.
#[test]
fn the_bag_gives_you_what_you_pick() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; key e; wait 3000; screenshot {};
         key tab; wait 700; screenshot {}; key tab; wait 700; screenshot {};
         key tab; wait 100; key 6; wait 3500; screenshot {};
         key tab; wait 700; look -900 0; scroll -1; key enter; wait 700; screenshot {}",
        shot("before.png").display(),
        shot("bag.png").display(),
        shot("after.png").display(),
        shot("gun.png").display(),
        shot("window.png").display(),
    );
    if with_little_app(tmp.path(), false, &steps).is_none() {
        return;
    }
    let blue = |name| Picture::open(&shot(name)).share(is_blue);
    assert!(blue("bag.png") > 0.005, "the window is not in the bag");
    assert!(!same(&shot("before.png"), &shot("bag.png")));
    assert!(same(&shot("before.png"), &shot("after.png")), "you moved");
    let gun = Picture::open(&shot("gun.png"));
    assert!(gun.held(is_blue) == 0.0 && gun.corner(is_blue) > 0.01);
    assert!(same(&shot("before.png"), &shot("window.png")));
}

/// Tucked away, a window comes along in your bag, and E brings it out before it
/// hangs it up. Nothing closes it, not even jumping out of the window.
#[test]
fn a_window_can_be_tucked_away() {
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let tmp = tempfile::tempdir().unwrap();
            let shot = |name: &str| tmp.path().join(name);
            let steps = format!(
                "windows 1; wait 300; look -90 0; key e; scroll 1; wait 600; screenshot {};
                 look 90 0; {AT_A}; click; room {}; windows 1; key q; wait 300;
                 key e; wait 600; screenshot {}; key e; look 0 0; wait 200; screenshot {}",
                shot("tucked.png").display(),
                tmp.path().join("room/a").display(),
                shot("held.png").display(),
                shot("hung.png").display(),
            );
            let Some(log) = with_little_app(tmp.path(), false, &steps) else {
                return;
            };
            let blue = |name| Picture::open(&shot(name)).share(is_blue);
            let tucked = Picture::open(&shot("tucked.png"));
            assert!(tucked.held(is_blue) == 0.0 && tucked.corner(is_blue) > 0.01);
            assert!((0.05..0.2).contains(&blue("held.png")));
            assert!(blue("hung.png") > 0.01);
            assert!(!log.iter().any(|line| line.contains("close")), "{log:?}");
        });
        scope.spawn(|| {
            let tmp = tempfile::tempdir().unwrap();
            let shot = |name: &str| tmp.path().join(name);
            let steps = format!(
                "windows 1; wait 300; look -59 0; key e; scroll 1; look 59 0;
                 {AT_THE_WINDOW}; click; wait 1500; screenshot {}; click; wait 6500; windows 1",
                shot("sill.png").display(),
            );
            let home = Some("room");
            let Some(log) = with_little_app_and_home(tmp.path(), home, false, &steps) else {
                return;
            };
            assert!(lawn(&shot("sill.png")) > 0.25, "you are not at the window");
            assert!(!log.iter().any(|line| line.contains("close")), "{log:?}");
        });
    });
}

/// One shell, which stays where it was started while you go elsewhere. After it
/// ends, the next starts where you are then.
#[test]
fn the_tablet_keeps_its_shell() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a");
    fs::create_dir(&a).unwrap();
    let steps = format!(
        "wait 200; {AT_A}; {TABLET}; windows 1; wait 700;
         type x=kept; key enter; wait 100; key right-ctrl; wait 100;
         scroll 1; scroll 1; click; room {}; wait 200; scroll -1; scroll -1; right-click; wait 500;
         type echo $x $PWD > {out}/one; key enter; wait 200; type exit; key enter; windows 0;
         right-click; windows 1; wait 700; type echo $x $PWD > {out}/two; key enter; wait 300",
        a.display(),
        out = tmp.path().display(),
    );
    if !run(tmp.path(), &["--no-terminal", "--terminal", FOOT], &steps) {
        return;
    }
    let read = |name: &str| fs::read_to_string(tmp.path().join(name)).unwrap();
    let room = tmp.path().canonicalize().unwrap();
    assert_eq!(read("one").trim(), format!("kept {}", room.display()));
    assert_eq!(read("two").trim(), room.join("a").to_str().unwrap());
}

/// Locking in the middle of typing on the tablet hides it at once, and gives
/// it back with the keyboard. G raises it without typing a g.
#[test]
fn locks_while_you_type_on_the_tablet() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "wait 200; scroll 1; key g; windows 1; wait 3200; type a; screenshot {};
         {LOCK}; screenshot {}; wait 600; type hunter2; wait 300; screenshot {};
         key esc; {UNLOCK}; screenshot {}; type b; wait 200",
        shot("before.png").display(),
        shot("first.png").display(),
        shot("locked.png").display(),
        shot("after.png").display(),
    );
    let Some(log) = with_little_app_on_tablet(tmp.path(), false, &steps) else {
        return;
    };
    let first = Picture::open(&shot("first.png")).0;
    let plain = first.chunks(4).all(|p| p == &first[..4]);
    assert!(plain, "the first picture shows something");
    assert!(Picture::open(&shot("before.png")).share(is_blue) > 0.3);
    assert_eq!(Picture::open(&shot("locked.png")).share(is_blue), 0.0);
    assert!(same(&shot("before.png"), &shot("after.png")), "you moved");
    let keys: Vec<_> = log.iter().filter(|l| l.starts_with("key")).collect();
    assert_eq!(keys, ["key 30 on Some(Window)", "key 48 on Some(Window)",]);
}

/// Menus and dialogs work on it as they do on a wall, and as sharply.
#[test]
fn menus_and_dialogs_open_on_the_tablet() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "wait 200; look 77 90; {TABLET}; windows 1; wait 600; click; menus 1; screenshot {};
         look 100 60; click; menus 0; look -60 -60;
         type d; windows 2; wait 500; screenshot {}; type a;
         look 220 0; click; wait 300; type b; wait 200",
        shot("menu.png").display(),
        shot("dialog.png").display(),
    );
    let Some(log) = with_little_app_on_tablet(tmp.path(), false, &steps) else {
        return;
    };
    let menu = Picture::open(&shot("menu.png")).share(is_green) * SCREEN;
    assert!(
        (29_800.0..=30_000.0).contains(&menu),
        "{menu} pixels of menu"
    );
    let dialog = Picture::open(&shot("dialog.png")).red() * SCREEN;
    assert!((59_500.0..=60_000.0).contains(&dialog), "{dialog} pixels");
    assert!(log.iter().any(|l| l == "click on Some(Menu)"), "{log:?}");
    let keys: Vec<_> = log.iter().filter(|l| l.starts_with("key")).collect();
    assert_eq!(
        keys,
        [
            "key 32 on Some(Window)",
            "key 30 on Some(Dialog)",
            "key 48 on Some(Window)",
        ]
    );
}

/// Logging out asks what is on the tablet to close too.
#[test]
fn logging_out_asks_the_tablet_too() {
    std::thread::scope(|scope| {
        for stubborn in [false, true] {
            scope.spawn(move || {
                let tmp = tempfile::tempdir().unwrap();
                let end = if stubborn {
                    "windows 2; wait 1000; windows 2"
                } else {
                    "wait 1000; logged-out"
                };
                let steps = format!(
                    "wait 200; {TABLET}; windows 1; wait 500; key right-ctrl; scroll 1; scroll 1;
                     look 1428 0; click; {end}"
                );
                let log = with_little_app_on_tablet(tmp.path(), stubborn, &steps);
                let asked = |l: &&String| *l == "asked to close Window";
                assert!(log.is_none_or(|log| log.iter().filter(asked).count() == 1));
            });
        }
    });
}

/// Applications to find in the Rolodex, and a room to do it in.
struct Desk {
    tmp: tempfile::TempDir,
}

impl Desk {
    fn new() -> Desk {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("share/applications")).unwrap();
        fs::create_dir_all(tmp.path().join("room/a")).unwrap();
        fs::create_dir_all(tmp.path().join("home")).unwrap();
        Desk { tmp }
    }

    fn path(&self, name: &str) -> std::path::PathBuf {
        self.tmp.path().join(name)
    }

    /// Install an application that runs this script.
    fn install(&self, name: &str, script: &str) {
        let program = self.path(name);
        fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec=sh \"{}\"\n\
             StartupWMClass=little-app\n",
            program.display()
        );
        let file = format!("share/applications/{name}.desktop");
        fs::write(self.path(&file), entry).unwrap();
    }

    /// Install the little app, which starts after this many seconds.
    fn install_little_app(&self, after: &str) {
        self.install(
            "Little",
            &format!(
                "echo x >> '{}'; sleep {after}\nexport LITTLE_APP_LOG='{}' LITTLE_APP_ASKED='{}'\n\
                 exec '{}' --exact --ignored little_app",
                self.path("started").display(),
                self.path("log").display(),
                self.path("asked").display(),
                env::current_exe().unwrap().display(),
            ),
        );
    }

    fn started(&self) -> usize {
        let started = fs::read_to_string(self.path("started"));
        started.map_or(0, |text| text.lines().count())
    }

    /// False if this machine cannot run the test.
    fn run(&self, extra: &[&str], steps: &str) -> bool {
        let home = self.path("home");
        run_with(
            Some(&self.path("room")),
            Some(&home),
            &[
                ("XDG_DATA_HOME", self.path("share")),
                ("XDG_DATA_DIRS", home.clone()),
            ],
            extra,
            steps,
        )
    }

    fn picture(&self, name: &str) -> Picture {
        Picture::open(&self.path(name))
    }
}

/// Take the Rolodex out with the wheel and open it.
const ROLODEX: &str = "scroll -1; scroll -1; scroll -1; wait 500; right-click; wait 600";
/// Runs a red terminal.
const RED: &str = "exec foot --config=/dev/null --override=colors-dark.background=ff0000";
const NO_TERMINAL: &[&str] = &["--no-terminal"];

fn is_stamped(r: u8, g: u8, b: u8) -> bool {
    (r, g, b) == (0xc4, 0x38, 0x1f)
}

/// Out of the bag, a card becomes a window in your hands, and once that hangs
/// you hold the Rolodex again. Letters there are only letters, also T.
#[test]
fn a_card_becomes_a_window_in_your_hands() {
    let desk = Desk::new();
    desk.install_little_app("0");
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "wait 200; key tab; wait 700; key 9; wait 500; right-click; wait 600; type lit; screenshot {};
         key enter; windows 1; wait 2500; screenshot {}; key e; wait 700; screenshot {};
         right-click; wait 700; key enter; wait 1000",
        shot("open.png"),
        shot("held.png"),
        shot("hung.png"),
    );
    let terminal = format!("touch {}", shot("terminal"));
    if !desk.run(&["--no-terminal", "--terminal", &terminal], &steps) {
        return;
    }
    assert_eq!(desk.picture("open.png").share(is_blue), 0.0);
    let (held, hung) = (desk.picture("held.png"), desk.picture("hung.png"));
    let low = |picture: &Picture| {
        let half = picture.0.len() / 10 * 7;
        Picture(picture.0[half / 4 * 4..].to_vec()).share(is_blue)
    };
    assert!(low(&held) > 0.05, "held low on the right");
    assert_eq!(low(&hung), 0.0, "not in your hands any more");
    assert!(hung.share(is_blue) > 0.005, "but on the wall");
    assert_eq!(desk.started(), 2, "you held the Rolodex, at the last app");
    assert!(!desk.path("terminal").exists(), "T is only a letter there");
}

/// You need not wait for the app: hang its card, or put it in your bag.
#[test]
fn a_card_can_be_hung_or_tucked_away_before_its_window_comes() {
    for (then, after) in [
        // Halfway through its way out of the Rolodex.
        ("wait 300; key e", "wait 100"),
        ("wait 1200; scroll 1", "wait 700; key e; wait 700; key e"),
        ("wait 1200; key q", "wait 1500"),
    ] {
        let desk = Desk::new();
        desk.install_little_app("2");
        let shot = desk.path("shot.png");
        let gone = then.contains("key q");
        let comes = if gone { "" } else { "windows 1; wait 1500;" };
        let steps = format!(
            "wait 200; {ROLODEX}; key enter; {then}; {comes} {after}; wait 700; screenshot {}",
            shot.display()
        );
        if !desk.run(NO_TERMINAL, &steps) {
            return;
        }
        assert_eq!(desk.started(), 1);
        let blue = Picture::open(&shot).share(is_blue);
        assert_eq!(blue > 0.005, !gone, "{then}: {blue}");
        assert_eq!(desk.path("log").exists(), !gone, "Q stops the app");
    }
}

/// An app that fails says so on its card, which then leaves. One without a
/// window goes on running.
#[test]
fn a_card_says_what_went_wrong() {
    let desk = Desk::new();
    desk.install("Broken", "exit 3");
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "wait 200; {ROLODEX}; key enter; wait 1500; screenshot {}; wait 6000; screenshot {}",
        shot("failed.png"),
        shot("after.png"),
    );
    if !desk.run(NO_TERMINAL, &steps) {
        return;
    }
    assert!(desk.picture("failed.png").share(is_stamped) > 0.002);
    assert_eq!(desk.picture("after.png").share(is_stamped), 0.0);
}

#[test]
fn an_app_without_a_window_keeps_running() {
    let desk = Desk::new();
    let done = desk.path("done");
    let script = format!("sleep 15; touch '{}'", done.display());
    desk.install("Quiet", &script);
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "wait 200; {ROLODEX}; key enter; wait 9000; screenshot {}; wait 2500; screenshot {};
         wait 5000; screenshot {}",
        shot("starting.png"),
        shot("nothing.png"),
        shot("after.png"),
    );
    if !desk.run(NO_TERMINAL, &steps) {
        return;
    }
    // The stamp is grey, and the icon beneath it pale.
    let grey = |name| {
        desk.picture(name)
            .share(|r, g, b| (r, g, b) == (0x5d, 0x5d, 0x60))
    };
    assert_eq!(grey("starting.png"), 0.0);
    assert!(grey("nothing.png") > 0.001);
    assert_eq!(grey("after.png"), 0.0);
    assert!(done.exists(), "it was not stopped");
}

/// An app that runs already opens another window from the same process. That
/// comes to your hands, wherever you are, not to the room of the first.
#[test]
fn a_running_app_hands_over_another_window() {
    let desk = Desk::new();
    desk.install_little_app("0");
    desk.install(
        "Zecond",
        &format!("touch '{}'", desk.path("asked").display()),
    );
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "wait 200; {ROLODEX}; type lit; key enter; windows 1; wait 1500; key e; wait 700;
         scroll 1; scroll 1; scroll 1; {AT_A}; click; room {}; wait 500; {ROLODEX}; type zec; key enter;
         windows 1; wait 2000; screenshot {}",
        desk.path("room/a").display(),
        shot("held.png"),
    );
    if !desk.run(NO_TERMINAL, &steps) {
        return;
    }
    let held = desk.picture("held.png");
    assert!(held.share(is_green) > 0.05, "{}", held.share(is_green));
    assert_eq!(held.share(is_blue), 0.0);
}

/// A card comes to your hands whatever is in your bag, also other cards. Each
/// becomes its own window in there.
#[test]
fn cards_can_wait_in_the_bag() {
    let desk = Desk::new();
    desk.install_little_app("2");
    desk.install("Other", RED);
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "wait 200; {ROLODEX}; type lit; key enter; wait 1000; {ROLODEX}; type oth; key enter;
         windows 2; wait 2500; screenshot {}; key e; wait 300; look 104 0; key e; wait 700; screenshot {}",
        shot("first.png"),
        shot("second.png"),
    );
    if !desk.run(NO_TERMINAL, &steps) {
        return;
    }
    let first = desk.picture("first.png");
    assert!(first.held(is_red) > 0.05 && first.held(is_blue) == 0.0);
    assert!(first.corner(is_blue) > 0.02, "the other sticks out");
    let second = desk.picture("second.png");
    assert!(second.held(is_blue) > 0.05 && second.held(is_red) == 0.0);
    assert!(second.red() > 0.005, "and the first is on the wall");
    assert_eq!(second.corner(is_blue), 0.0);
}

/// One whose app fails does not stay in your bag.
#[test]
fn a_failed_card_leaves_the_bag() {
    let desk = Desk::new();
    desk.install("Broken", "sleep 1; exit 3");
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "wait 200; {ROLODEX}; key enter; wait 1000; scroll -1; wait 2000; screenshot {};
         wait 5000; screenshot {}",
        shot("failed.png"),
        shot("after.png"),
    );
    if !desk.run(NO_TERMINAL, &steps) {
        return;
    }
    let leather = |name| desk.picture(name).corner(is_leather);
    assert!(leather("failed.png") > 0.1);
    assert_eq!(leather("after.png"), 0.0);
}

/// Nothing ties this window's process to the card, only what it calls itself.
#[test]
fn a_card_finds_a_window_by_its_name() {
    let desk = Desk::new();
    desk.install_little_app("0");
    let start = format!("(setsid sh '{}' &)\nsleep 1", desk.path("Little").display());
    desk.install("Zecond", &start);
    let shot = desk.path("shot.png");
    let steps = format!(
        "wait 200; {ROLODEX}; type zec; key enter; windows 1; wait 1500; screenshot {}",
        shot.display()
    );
    if desk.run(NO_TERMINAL, &steps) {
        let picture = Picture::open(&shot);
        assert!(picture.held(is_blue) > 0.05);
        assert_eq!(picture.corner(is_leather), 0.0);
    }
}

/// With every spot taken, a window hangs in front of the one you look at, and
/// the one behind is still there once it is gone.
#[test]
fn a_full_wall_takes_one_more_in_front() {
    let desk = Desk::new();
    desk.install_little_app("0");
    let shot = |name| desk.path(name).display().to_string();
    let terminal = "foot --config=/dev/null --override=colors-dark.background=ff0000";
    // More than there are spots in any room.
    let many: String = (2..=16)
        .map(|count| format!("key t; windows {count}; wait 300; key e; wait 50; "))
        .collect();
    let steps = format!(
        "windows 1; {many} look 60 0; wait 500; screenshot {}; {ROLODEX}; key enter;
         windows 17; wait 1500; key e; wait 700; screenshot {}; key q; windows 16; wait 1500;
         screenshot {}",
        shot("before.png"),
        shot("front.png"),
        shot("after.png"),
    );
    if !desk.run(&["--terminal", terminal], &steps) {
        return;
    }
    assert_eq!(desk.picture("before.png").share(is_blue), 0.0);
    assert!(desk.picture("front.png").share(is_blue) > 0.005);
    assert_eq!(desk.picture("after.png").share(is_blue), 0.0);
    assert!(desk.picture("after.png").red() > 0.01);
}

/// A terminal for the tablet and an app for a card can start at the same time
/// and both end up where they belong.
#[test]
fn the_tablet_and_a_card_do_not_mix_up_their_windows() {
    let desk = Desk::new();
    desk.install_little_app("1");
    let shot = |name| desk.path(name).display().to_string();
    let terminal = "foot --config=/dev/null --override=colors-dark.background=ff0000";
    let steps = format!(
        "wait 200; {ROLODEX}; key enter; wait 100; key e; wait 100; scroll -1; right-click; windows 2;
         wait 1500; screenshot {}; key right-ctrl; wait 700; scroll -1; wait 700; screenshot {}",
        shot("tablet.png"),
        shot("wall.png"),
    );
    if !desk.run(&["--no-terminal", "--terminal", terminal], &steps) {
        return;
    }
    let tablet = desk.picture("tablet.png");
    assert!(tablet.red() > 0.3 && tablet.share(is_blue) == 0.0);
    assert!(desk.picture("wall.png").share(is_blue) > 0.005);
}

/// Locked with the Rolodex open, nothing you type reaches it, and it is as you
/// left it when you come back.
#[test]
fn locks_with_the_rolodex_open() {
    let desk = Desk::new();
    desk.install_little_app("0");
    desk.install("Other", "exit 0");
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "wait 200; {ROLODEX}; type lit; wait 200; screenshot {}; {LOCK}; wait 500;
         {UNLOCK}; wait 1500; screenshot {}; key enter; windows 1",
        shot("before.png"),
        shot("after.png"),
    );
    if !desk.run(NO_TERMINAL, &steps) {
        return;
    }
    assert!(same(&desk.path("before.png"), &desk.path("after.png")));
    assert_eq!(desk.started(), 1);
}

/// In the terminal on the wall, open the little app.
fn open_little(desk: &Desk) -> String {
    desk.install_little_app("0");
    format!(
        "windows 1; wait 300; look -90 0; click; wait 500; type sh '{}' &; key enter",
        desk.path("Little").display()
    )
}

/// A new window drops into your bag, where you see it, and leaves you typing.
/// From there it takes E twice to hang it.
#[test]
fn a_new_window_drops_into_your_bag() {
    let desk = Desk::new();
    let open = open_little(&desk);
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "{open}; windows 2; wait 350; screenshot {}; type touch '{}'; key enter; wait 1500;
         key right-ctrl; wait 500; look 194 0; wait 300; screenshot {};
         key e; wait 700; screenshot {}; key e; wait 700; screenshot {}",
        shot("falling.png"),
        shot("typed"),
        shot("corner.png"),
        shot("held.png"),
        shot("hung.png"),
    );
    if !desk.run(&["--terminal", FOOT], &steps) {
        return;
    }
    assert!(desk.path("typed").exists(), "it took the keyboard");
    let falling = desk.picture("falling.png");
    assert!(falling.part((0.0, 0.0), (0.25, 1.0), is_blue) > 0.05);
    assert!(falling.corner(is_leather) > 0.2);
    let corner = desk.picture("corner.png");
    assert!(corner.corner(is_blue) > 0.01 && corner.held(is_blue) == 0.0);
    let held = desk.picture("held.png");
    assert!(held.held(is_blue) > 0.05 && held.corner(is_leather) == 0.0);
    let hung = desk.picture("hung.png");
    assert!(hung.share(is_blue) > 0.005 && hung.held(is_blue) == 0.0);
}

/// Several windows in the bag come along. A number finds each, however you
/// shake it.
#[test]
fn the_bag_holds_many_windows() {
    let desk = Desk::new();
    let open = open_little(&desk);
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "{open}; windows 2; type touch '{}'; key enter; windows 3; key right-ctrl; wait 500;
         look 90 0; {AT_A}; click; room {}; windows 2;
         key tab; wait 600; screenshot {}; key space; wait 700; screenshot {};
         look 520 355; wait 100; click; wait 700; screenshot {}; scroll -1; key enter; wait 1000;
         screenshot {};
         key tab; wait 600; key space; scroll -1; scroll -1; key enter; wait 1000; screenshot {}",
        shot("asked"),
        desk.path("room/a").display(),
        shot("bag.png"),
        shot("key.png"),
        shot("button.png"),
        shot("green.png"),
        shot("blue.png"),
    );
    if !desk.run(&["--terminal", FOOT], &steps) {
        return;
    }
    let shots = ["bag.png", "key.png", "button.png"].map(|name| desk.path(name));
    assert!(!same(&shots[0], &shots[1]), "Space moved nothing");
    assert!(!same(&shots[1], &shots[2]), "the button moved nothing");
    let green = desk.picture("green.png");
    assert!(green.held(is_green) > 0.05 && green.corner(is_blue) > 0.01);
    let blue = desk.picture("blue.png");
    assert!(blue.held(is_blue) > 0.05 && blue.corner(is_green) > 0.01);
}

/// A window in your bag whose app ends flies out of it, also while you look.
#[test]
fn a_window_that_closes_leaves_the_bag() {
    std::thread::scope(|scope| {
        for look in ["", "key tab;"] {
            scope.spawn(move || {
                let desk = Desk::new();
                let open = open_little(&desk);
                let shot = |name| desk.path(name).display().to_string();
                let steps = format!(
                    "{open}; windows 2; type sleep 3 && kill %1; key enter; key right-ctrl;
                     wait 500; look 90 0; {look} wait 1500; screenshot {}; windows 1; wait 1800;
                     screenshot {}",
                    shot("before.png"),
                    shot("after.png"),
                );
                if !desk.run(&["--terminal", FOOT], &steps) {
                    return;
                }
                assert!(desk.picture("before.png").share(is_blue) > 0.0, "{look}");
                let after = desk.picture("after.png");
                assert_eq!(after.share(is_blue), 0.0, "{look}");
                if look.is_empty() {
                    assert_eq!(after.corner(is_leather), 0.0);
                }
            });
        }
    });
}

/// A dialog goes into the bag with its window, and comes out with it.
#[test]
fn a_dialog_stays_with_a_window_in_the_bag() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; click; wait 500; type d; windows 2; wait 300;
         key right-ctrl; wait 500; key e; scroll 1; wait 700; screenshot {};
         look 90 0; key e; wait 700; key e; wait 500; screenshot {}",
        shot("bag.png").display(),
        shot("hung.png").display(),
    );
    if with_little_app(tmp.path(), false, &steps).is_none() {
        return;
    }
    let bag = Picture::open(&shot("bag.png"));
    assert!(bag.corner(is_blue) > 0.01 && bag.red() == 0.0);
    let hung = Picture::open(&shot("hung.png"));
    assert!(hung.red() > 0.0 && hung.corner(is_leather) == 0.0);
}

/// Nobody can tell from the porch that a window opened. You can, once you are
/// back.
#[test]
fn a_window_opens_unseen_while_you_are_locked_out() {
    let desk = Desk::new();
    let open = open_little(&desk).replace("type sh", "type sleep 2 && sh");
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "{open}; {LOCK}; wait 1000; screenshot {}; windows 2; wait 300; screenshot {}; {UNLOCK};
         key right-ctrl; wait 500; screenshot {}",
        shot("before.png"),
        shot("opened.png"),
        shot("back.png"),
    );
    if !desk.run(&["--terminal", FOOT], &steps) {
        return;
    }
    assert!(same(&desk.path("before.png"), &desk.path("opened.png")));
    assert!(desk.picture("back.png").corner(is_blue) > 0.01);
}

/// An app in your bag that will not close keeps you in, and hangs on the wall
/// with its question.
#[test]
fn logging_out_asks_what_is_in_the_bag() {
    let desk = Desk::new();
    // In a session of its own, or it would end with the terminal.
    let open = open_little(&desk).replace("type sh", "type LITTLE_APP_CLOSING=asks setsid sh");
    let shot = desk.path("shot.png");
    let steps = format!(
        "{open}; windows 2; wait 300; key right-ctrl; wait 500; look 90 0;
         look 1428 0; click; wait 6000; look 600 0; wait 300; screenshot {}",
        shot.display()
    );
    let room = desk.path("room");
    let extra = ["--terminal", FOOT];
    if !run_with(Some(&room), Some(&room), &[], &extra, &steps) {
        return;
    }
    let picture = Picture::open(&shot);
    assert!(picture.red() > 0.0 && picture.share(is_blue) > 0.0);
    assert_eq!(picture.corner(is_leather), 0.0);
}

/// A file you open comes to your hands. If the app that runs already does not
/// say that its window is the one, that drops into your bag.
#[test]
fn a_file_opens_in_your_hands() {
    const OPEN: &str = "wait 200; look 219 43; click; wait 600; click; wait 400; click";
    let desk = Desk::new();
    desk.install_little_app("0");
    for n in 10..25 {
        fs::write(desk.path(&format!("room/{n}.txt")), "").unwrap();
    }
    let shot = |name| desk.path(name).display().to_string();
    let little = format!("sh {}", shot("Little"));
    let steps = format!(
        "{OPEN}; windows 1; wait 1500; screenshot {}",
        shot("held.png")
    );
    if !desk.run(&["--no-terminal", "--opener", &little], &steps) {
        return;
    }
    assert!(desk.picture("held.png").held(is_blue) > 0.05);

    let ask = format!("sh {}", shot("ask"));
    fs::write(desk.path("ask"), format!("touch '{}'", shot("asked"))).unwrap();
    let steps = format!(
        "windows 1; {OPEN}; windows 2; wait 1800; screenshot {}",
        shot("bag.png")
    );
    assert!(desk.run(&["--terminal", &little, "--opener", &ask], &steps));
    let bag = desk.picture("bag.png");
    assert!(bag.corner(is_green) > 0.01 && bag.held(is_green) == 0.0);
}

/// From the entrance, put the only file in the cabinet in your bag, take it in
/// your hands and stand back, still looking at the cabinet.
const TAKE: &str = "wait 200; look 219 43; click; wait 600; look 0 178; click; wait 400;
    right-click; wait 1200; key esc; wait 700; scroll -1; wait 500";
/// From there: through the first door, to the cabinet in the next room.
const TO_A: &str = "look -410 -20; click";
const COPY: &str = "look 113 27; click; wait 1000; look -113 -27";
const DROP: &str = "wait 200; look 219 43; click; wait 1000";

impl Desk {
    /// One with a file in the room, and none in the room behind its door.
    fn with_file() -> Desk {
        let desk = Desk::new();
        fs::write(desk.path("room/a.md"), "words").unwrap();
        desk
    }

    /// Take the file, do this, and say what files there are then and what is
    /// in them.
    fn files_after(&self, steps: &str) -> Option<Vec<(String, String)>> {
        let steps = format!("{TAKE}; {steps}");
        self.run(NO_TERMINAL, &steps).then(|| self.files())
    }

    fn files(&self) -> Vec<(String, String)> {
        let mut files = Vec::new();
        for dir in ["room", "room/a", "share/Trash/files"] {
            let Ok(entries) = fs::read_dir(self.path(dir)) else {
                continue;
            };
            for entry in entries.map(Result::unwrap) {
                if entry.file_type().unwrap().is_file() {
                    let name = entry.file_name().into_string().unwrap();
                    let words = fs::read_to_string(entry.path()).unwrap();
                    files.push((format!("{dir}/{name}"), words));
                }
            }
        }
        files.sort();
        files
    }

    fn room_a(&self) -> String {
        self.path("room/a").display().to_string()
    }
}

/// Check what files there are, given as `path: words`.
fn assert_files(files: Option<Vec<(String, String)>>, wanted: &[&str]) {
    let Some(files) = files else {
        return;
    };
    let files: Vec<_> = files.iter().map(|(p, w)| format!("{p}: {w}")).collect();
    assert_eq!(files, wanted);
}

/// Into an empty cabinet, too.
#[test]
fn a_file_moves_to_another_room() {
    let desk = Desk::with_file();
    let files = desk.files_after(&format!("{TO_A}; room {}; {DROP}", desk.room_a()));
    assert_files(files, &["room/a/a.md: words"]);
}

/// A copy goes where you drop it, and the original never leaves. In the same
/// room it gets another name.
#[test]
fn a_copy_leaves_the_original_alone() {
    let desk = Desk::with_file();
    let files = desk.files_after(&format!("{COPY}; {TO_A}; room {}; {DROP}", desk.room_a()));
    assert_files(files, &["room/a.md: words", "room/a/a.md: words"]);

    let desk = Desk::with_file();
    let files = desk.files_after(&format!("{COPY}; click; wait 1000"));
    assert_files(files, &["room/a (copy).md: words", "room/a.md: words"]);
}

#[test]
fn a_file_goes_to_the_trash() {
    let desk = Desk::with_file();
    let files = desk.files_after("look 86 36; click; wait 1000");
    let ran = files.is_some();
    assert_files(files, &["share/Trash/files/a.md: words"]);
    if ran {
        let info = fs::read_to_string(desk.path("share/Trash/info/a.md.trashinfo")).unwrap();
        let from = desk.path("room/a.md").canonicalize();
        assert!(from.is_err() && info.contains("/room/a.md\n"), "{info}");
    }
}

/// A name that is taken keeps the file with you: afterwards it can still go in
/// the trash.
#[test]
fn a_move_never_overwrites() {
    let there = |desk: &Desk| fs::write(desk.path("room/a/a.md"), "others").unwrap();
    let desk = Desk::with_file();
    there(&desk);
    let go = format!("{TO_A}; room {}; {DROP}", desk.room_a());
    assert_files(
        desk.files_after(&go),
        &["room/a.md: words", "room/a/a.md: others"],
    );

    let desk = Desk::with_file();
    there(&desk);
    let go = format!("{TO_A}; room {}; {DROP}", desk.room_a());
    assert_files(
        desk.files_after(&format!("{go}; look 86 36; click; wait 1000")),
        &["room/a/a.md: others", "share/Trash/files/a.md: words"],
    );
}

/// Return it, or quit with it in your bag, and nothing has happened. After that
/// there is nothing to drop either.
#[test]
fn nothing_happens_to_a_file_before_you_drop_it() {
    let same = &["room/a.md: words"];
    let desk = Desk::with_file();
    assert_files(desk.files_after("wait 100"), same);
    let go = format!("{COPY}; {TO_A}; room {}; wait 500", desk.room_a());
    assert_files(desk.files_after(&go), same);
    // With the right button, or at its own cabinet.
    for back in ["right-click", "click"] {
        let go = format!("{back}; wait 700; look 86 36; click; wait 700");
        assert_files(desk.files_after(&go), same);
    }
    assert!(!desk.path("share/Trash").exists());
}

/// Clicks on the porch do nothing to the file you hold. It is still in your
/// hands when you come back in.
#[test]
fn a_file_is_safe_while_you_are_locked_out() {
    let desk = Desk::with_file();
    let locked = format!("look 86 36; {LOCK}; wait 1200; click; wait 300; right-click; wait 700");
    assert_files(desk.files_after(&locked), &["room/a.md: words"]);
    assert_files(
        desk.files_after(&format!("{locked}; key esc; {UNLOCK}; click; wait 1000")),
        &["share/Trash/files/a.md: words"],
    );
}

/// What another program does to the file while you have it counts: another file
/// under its name is left alone.
#[test]
fn a_file_that_was_replaced_is_left_alone() {
    // The same steps with nothing replaced do reach the trash can.
    for (replaced, wanted) in [
        (true, "room/a.md: others"),
        (false, "share/Trash/files/a.md: words"),
    ] {
        let desk = Desk::with_file();
        let (new, old) = (desk.path("new"), desk.path("room/a.md"));
        // Made while the first is there, so it is sure to be another file.
        fs::write(&new, "others").unwrap();
        let swap = desk.path("swap");
        let script = format!("mv '{}' '{}'", new.display(), old.display());
        fs::write(&swap, if replaced { &script } else { "" }).unwrap();
        let steps = format!("{TAKE}; key t; wait 1000; look 86 36; click; wait 1000");
        let terminal = format!("sh {}", swap.display());
        if desk.run(&["--no-terminal", "--terminal", &terminal], &steps) {
            assert_files(Some(desk.files()), &[wanted]);
        }
    }
}

/// From the entrance: to the trash can, and from there to the window.
const CAN: &str = "wait 300; look 305 79";
const WINDOW: &str = "look -12 -79; wait 100";
/// Squat, flatten the only paper there is, and go to one of its buttons.
const FLATTEN: &str = "click; wait 1600; scroll -1; key enter; wait 700";
const RESTORE: &str = "look -74 119; wait 50";
const DELETE: &str = "look 181 119; wait 50";

impl Desk {
    /// One with `name` in the trash, which was in the room.
    fn with_trash(name: &str) -> Desk {
        let desk = Desk::with_file();
        let from = desk.path("room").join(name).display().to_string();
        put_in_trash(&desk.path("share/Trash"), name, &from);
        desk.put_mounts("");
        desk
    }

    /// The only disks that it sees.
    fn put_mounts(&self, list: &str) {
        fs::write(self.path("mounts"), list).unwrap();
    }

    fn run_trash(&self, extra: &[&str], steps: &str) -> bool {
        let mounts = self.path("mounts").display().to_string();
        let all = [&["--no-terminal", "--mounts", &mounts], extra].concat();
        self.run(&all, steps)
    }

    /// All there is in the rooms and in the trash, with what is in it.
    fn everything(&self) -> Vec<String> {
        fn add(top: &Path, dir: &Path, all: &mut Vec<String>) {
            for entry in fs::read_dir(dir).into_iter().flatten().map(Result::unwrap) {
                let path = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    add(top, &path, all);
                    continue;
                }
                let words = fs::read_to_string(&path).unwrap();
                let name = path.strip_prefix(top).unwrap().display();
                all.push(format!("{name}: {}", words.replace('\n', " ")));
            }
        }
        let mut all = Vec::new();
        for dir in ["room", "share/Trash", "disk"] {
            add(self.tmp.path(), &self.path(dir), &mut all);
        }
        all.sort();
        all
    }
}

fn put_in_trash(trash: &Path, name: &str, from: &str) {
    fs::create_dir_all(trash.join("files")).unwrap();
    fs::create_dir_all(trash.join("info")).unwrap();
    fs::write(trash.join("files").join(name), "old").unwrap();
    let note = format!("[Trash Info]\nPath={from}\nDeletionDate=2026-12-30T10:00:00\n");
    fs::write(trash.join(format!("info/{name}.trashinfo")), note).unwrap();
}

/// Do these at the same time, each with things of its own.
fn each<T: Sync>(cases: &[T], check: impl Fn(&T) + Sync) {
    std::thread::scope(|scope| {
        for case in cases {
            scope.spawn(|| check(case));
        }
    });
}

/// Whatever you do with the can in your arms puts it back, and after that the
/// window does nothing. Only Q leaves it there.
#[test]
fn picking_the_trash_can_up_is_harmless() {
    let away = "key s 900; wait 200; key w 900";
    let put_back = [
        "key esc",
        "key e",
        "right-click",
        "scroll -1",
        "key tab; wait 700; key esc; wait 700",
        "key t; wait 300",
        away,
    ];
    let mut cases: Vec<(&str, bool)> = put_back.iter().map(|&how| (how, false)).collect();
    cases.extend([("wait 100", true), ("key q; wait 300", true)]);
    each(&cases, |&(how, goes)| {
        let desk = Desk::with_trash("old.md");
        let before = desk.everything();
        let steps = format!("{CAN}; key e; wait 500; {how}; {WINDOW}; click; wait 1500");
        if !desk.run_trash(&["--terminal", "true"], &steps) {
            return;
        }
        if goes {
            assert_eq!(desk.everything(), ["room/a.md: words"], "{how}");
        } else {
            assert_eq!(desk.everything(), before, "{how}");
        }
    });
}

/// Also what is on other disks, but nothing that is only near it.
#[test]
fn shaking_the_can_out_empties_every_trash() {
    let desk = Desk::with_trash("old.md");
    let disk = desk.path("disk");
    let uid = rustix::process::getuid().as_raw();
    put_in_trash(&disk.join(format!(".Trash-{uid}")), "photo", "DCIM/photo");
    put_in_trash(&disk.join(".Trash-1"), "theirs", "theirs");
    fs::write(disk.join("photo"), "another").unwrap();
    desk.put_mounts(&format!("{}\n", disk.display()));
    let steps = format!("{CAN}; key e; wait 500; {WINDOW}; click; wait 1500");
    if desk.run_trash(&[], &steps) {
        let left = desk.everything();
        let names: Vec<_> = left
            .iter()
            .filter_map(|line| line.split(':').next())
            .collect();
        assert_eq!(
            names,
            [
                "disk/.Trash-1/files/theirs",
                "disk/.Trash-1/info/theirs.trashinfo",
                "disk/photo",
                "room/a.md",
            ]
        );
    }
}

/// So that nobody who tries something out loses anything.
#[test]
fn a_headless_run_deletes_nothing_unless_told_where() {
    let empty = format!("key e; wait 500; {WINDOW}; click; wait 1500");
    let delete = format!("{FLATTEN}; {DELETE}; click; wait 2500");
    each(&[empty, delete], |how| {
        let desk = Desk::with_trash("old.md");
        let before = desk.everything();
        if desk.run(NO_TERMINAL, &format!("{CAN}; {how}")) {
            assert_eq!(desk.everything(), before);
        }
    });
}

/// The buttons of a flattened paper, and what does not count as a click on them.
#[test]
fn a_paper_goes_back_or_out_or_stays() {
    let back = ["room/a.md: words", "room/old.md: old"];
    let out = ["room/a.md: words"];
    let ready = format!("click; wait 1600; {DELETE}; scroll -1; key enter");
    let cases: [(String, Option<&[&str]>); 8] = [
        (format!("{FLATTEN}; {RESTORE}; click"), Some(&back)),
        (format!("{FLATTEN}; {DELETE}; click"), Some(&out)),
        // The first of these squats, and the second does not climb out.
        (
            format!("click; wait 50; {FLATTEN}; {RESTORE}; click"),
            Some(&back),
        ),
        // Too soon after it was flattened, and not too soon.
        (format!("{ready}; wait 100; click; click"), None),
        (format!("{ready}; wait 700; click"), Some(&out)),
        (format!("{FLATTEN}; key esc; {DELETE}; click"), None),
        (format!("{FLATTEN}; click"), None),
        (
            format!("{FLATTEN}; key esc; key esc; wait 600; click"),
            None,
        ),
    ];
    each(&cases, |(steps, wanted)| {
        let desk = Desk::with_trash("old.md");
        let before = desk.everything();
        if desk.run_trash(&[], &format!("{CAN}; {steps}; wait 2500")) {
            match wanted {
                Some(wanted) => assert_eq!(desk.everything(), *wanted, "{steps}"),
                None => assert_eq!(desk.everything(), before, "{steps}"),
            }
        }
    });
}

/// A taken name keeps it in the trash.
#[test]
fn restoring_never_overwrites() {
    let desk = Desk::with_trash("a.md");
    let before = desk.everything();
    assert_eq!(before.len(), 3);
    let steps = format!("{CAN}; {FLATTEN}; {RESTORE}; click; wait 1000");
    if desk.run_trash(&[], &steps) {
        assert_eq!(desk.everything(), before);
    }
}

/// E stows the file and takes the can. The file has nothing to do with it.
#[test]
fn the_can_takes_the_place_of_a_file_in_your_hands() {
    let desk = Desk::with_trash("old.md");
    let steps = format!("{TAKE}; look 86 36; key e; wait 500; {WINDOW}; click; wait 1500");
    if desk.run_trash(&[], &steps) {
        assert_eq!(desk.everything(), ["room/a.md: words"]);
    }
}

/// Neither the window nor "Delete forever" hears a click on the porch. Both are
/// still there once you are back in.
#[test]
fn nothing_leaves_the_trash_while_you_are_locked_out() {
    let shake = format!("key e; wait 500; {WINDOW}");
    let delete = format!("{FLATTEN}; {DELETE}");
    let cases = [
        (&shake, false),
        (&shake, true),
        (&delete, false),
        (&delete, true),
    ];
    each(&cases, |(ready, back)| {
        let desk = Desk::with_trash("old.md");
        let before = desk.everything();
        let mut steps = format!("{CAN}; {ready}; {LOCK}; wait 1200; click; wait 300; key e");
        if *back {
            steps += &format!("; key esc; {UNLOCK}; click");
        }
        if desk.run_trash(&[], &format!("{steps}; wait 2000")) {
            let wanted = if *back { &before[..1] } else { &before[..] };
            assert_eq!(desk.everything(), wanted, "{ready}, {back}");
        }
    });
}

/// Not how much there is, nor that you were going through it.
#[test]
fn the_porch_says_nothing_of_the_trash() {
    let shots = tempfile::tempdir().unwrap();
    let shot = |name: usize| shots.path().join(format!("{name}.png"));
    let before = ["wait 100", "key e; wait 500", FLATTEN];
    let ran = std::thread::scope(|scope| {
        let runs = [0, 1, 2].map(|i| {
            let (shot, before) = (shot(i), before[i]);
            scope.spawn(move || {
                let desk = Desk::with_trash("old.md");
                if i == 0 {
                    fs::remove_dir_all(desk.path("share/Trash")).unwrap();
                }
                let shot = shot.display();
                let steps = format!(
                    "{CAN}; {before}; {LOCK}; wait 1200; click; wait 600; screenshot {shot}"
                );
                desk.run_trash(&[], &steps)
            })
        });
        runs.map(|run| run.join().unwrap())
    });
    if ran == [true; 3] {
        assert!(same(&shot(0), &shot(1)));
        assert!(same(&shot(0), &shot(2)));
    }
}

/// From the entrance of the home room: take the matches, and go and aim at the can.
const TAKE_MATCHES: &str = "wait 200; look 426 86; wait 60; click; wait 600";
const MATCHES_TO_CAN: &str = "look -402 -83; wait 60; key w 1500; look 350 88; wait 60; key w 500;
     look 0 40; wait 60";
/// Strike one there, and wait until you can let go of it. A busy computer moves the world on
/// more slowly than the clock.
const STRIKE: &str = "click; wait 2000";
/// From there, away from the can and into the air, and from the nightstand to the candle.
const TO_NOTHING: &str = "look -473 -134; wait 60";
const TO_CANDLE: &str = "look -954 -25; wait 60";

impl Desk {
    /// Start at home, where the matches are, with the trash of `with_trash`.
    fn run_home(&self, extra: &[&str], steps: &str) -> bool {
        let (home, mounts) = (self.path("home"), self.path("mounts"));
        let mounts = mounts.display().to_string();
        let all = [&["--no-terminal", "--mounts", &mounts], extra].concat();
        let set = [
            ("XDG_DATA_HOME", self.path("share")),
            ("XDG_DATA_DIRS", home.clone()),
        ];
        run_with(Some(&home), Some(&home), &set, &all, steps)
    }

    /// The same, and write down what it sounds like.
    fn listen_home(&self, steps: &str) -> Option<Heard> {
        let log = self.path("sounds");
        let ran = self.run_home(&["--sound-log", &log.display().to_string()], steps);
        ran.then(|| Heard::read(&log))
    }
}

#[test]
fn a_match_burns_what_is_in_the_trash() {
    let desk = Desk::with_trash("old.md");
    let steps = format!("{TAKE_MATCHES}; {MATCHES_TO_CAN}; {STRIKE}; click; wait 15000");
    if let Some(heard) = desk.listen_home(&steps) {
        assert_eq!(desk.everything(), ["room/a.md: words"]);
        let wanted = "matchbox strike burn smoke-alarm smoke-alarm smoke-alarm chirp";
        assert_eq!(heard.names().join(" "), wanted);
    }
}

/// Everything that only looks as if it might burn something.
#[test]
fn no_other_match_burns_anything() {
    let cases = [
        // Without one, and a click too many.
        ("wait 900", "matchbox"),
        ("click; click; wait 300; click; wait 900", "matchbox strike"),
        // Gone out by itself, which takes ten seconds. Another is not lit yet.
        (
            "click; wait 13000; click; wait 900",
            "matchbox strike puff strike",
        ),
        // Shaken out, in every way there is.
        (
            "click; wait 900; right-click; wait 900",
            "matchbox strike puff",
        ),
        ("click; wait 900; key esc; wait 900", "matchbox strike puff"),
        ("click; wait 900; key g; wait 900", "matchbox strike puff"),
        // You need your hands for something else, and then there is none.
        (
            "click; wait 900; scroll 1; wait 400; key e; wait 500; key esc; wait 900",
            "matchbox strike puff can can",
        ),
        // Q throws nothing.
        ("click; wait 900; key q; wait 900", "matchbox strike"),
    ];
    each(&cases, |(how, wanted)| {
        let desk = Desk::with_trash("old.md");
        let before = desk.everything();
        let steps = format!("{TAKE_MATCHES}; {MATCHES_TO_CAN}; {how}");
        if let Some(heard) = desk.listen_home(&steps) {
            assert_eq!(desk.everything(), before, "{how}");
            assert_eq!(heard.names().join(" "), *wanted, "{how}");
        }
    });
}

/// Like the shake: nobody who tries something out loses anything.
#[test]
fn a_match_burns_nothing_in_a_headless_run_unless_told_where() {
    let desk = Desk::with_trash("old.md");
    let before = desk.everything();
    let home = desk.path("home");
    let set = [("XDG_DATA_HOME", desk.path("share"))];
    let steps = format!("{TAKE_MATCHES}; {MATCHES_TO_CAN}; {STRIKE}; click; wait 2000");
    if run_with(Some(&home), Some(&home), &set, NO_TERMINAL, &steps) {
        assert_eq!(desk.everything(), before);
    }
}

/// While it burns the can does nothing else.
#[test]
fn what_gets_there_after_the_match_stays() {
    let desk = Desk::with_trash("old.md");
    let trash = desk.path("share/Trash");
    let late = desk.path("late");
    // A program in there throws something away while the can burns.
    let (files, info) = (trash.join("files"), trash.join("info"));
    let script = format!(
        "echo new > '{}'; printf '[Trash Info]\\nPath=/late\\nDeletionDate=2026-12-31T10:00:00\\n' > '{}'",
        files.join("late").display(),
        info.join("late.trashinfo").display(),
    );
    fs::write(&late, script).unwrap();
    let terminal = format!("sh {}", late.display());
    let steps = format!(
        "{TAKE_MATCHES}; {MATCHES_TO_CAN}; {STRIKE}; click; wait 100; key t; wait 1500;
         click; key e; wait 900; click; wait 500"
    );
    if desk.run_home(&["--terminal", &terminal], &steps) {
        let left = desk.everything();
        assert_eq!(left.len(), 3, "{left:?}");
        assert!(left[1].starts_with("share/Trash/files/late: new"));
        assert!(left[2].starts_with("share/Trash/info/late.trashinfo"));
    }
}

/// Only what cannot go is still there.
#[test]
fn what_does_not_burn_stays() {
    use std::os::unix::fs::PermissionsExt;
    let desk = Desk::with_trash("old.md");
    let uid = rustix::process::getuid();
    let disk = desk.path("disk");
    let trash = disk.join(format!(".Trash-{}", uid.as_raw()));
    put_in_trash(&trash, "stuck", "stuck");
    desk.put_mounts(&format!("{}\n", disk.display()));
    let may = |mode| {
        let mode = fs::Permissions::from_mode(mode);
        fs::set_permissions(trash.join("files"), mode).unwrap();
    };
    may(0o555);
    let steps = format!("{TAKE_MATCHES}; {MATCHES_TO_CAN}; {STRIKE}; click; wait 2000");
    let ran = desk.run_home(&[], &steps);
    may(0o755);
    // Nothing stops root.
    if ran && !uid.is_root() {
        let left = desk.everything();
        assert_eq!(left.len(), 3, "{left:?}");
        assert!(left[0].ends_with("files/stuck: old"), "{left:?}");
        assert_eq!(left[2], "room/a.md: words");
    }
}

/// You may go while it burns, and hear what came of it where you get to.
#[test]
fn you_hear_of_a_fire_you_left() {
    let shots = tempfile::tempdir().unwrap();
    let runs = thread::scope(|scope| {
        let fire = scope.spawn(|| left_behind(&shots.path().join("fire.png"), "click"));
        let none = scope.spawn(|| left_behind(&shots.path().join("none.png"), "right-click"));
        fire.join().unwrap() && none.join().unwrap()
    });
    if runs {
        let shot = |name: &str| shots.path().join(name);
        assert!(!same(&shot("fire.png"), &shot("none.png")));
    }
}

/// With a match lit at the can, do this and go elsewhere.
fn left_behind(shot: &Path, does: &str) -> bool {
    let desk = Desk::with_trash("old.md");
    let next = desk.path("home/next");
    fs::create_dir_all(&next).unwrap();
    let steps = format!(
        "{TAKE_MATCHES}; {MATCHES_TO_CAN}; {STRIKE}; {does}; wait 1000; look -720 -60;
         wait 60; click; room {}; wait 700; screenshot {}",
        next.display(),
        shot.display()
    );
    desk.run_home(&[], &steps)
}

#[test]
fn a_match_dies_in_an_empty_can() {
    let desk = Desk::with_file();
    desk.put_mounts("");
    let steps = format!("{TAKE_MATCHES}; {MATCHES_TO_CAN}; {STRIKE}; click; wait 4000");
    if let Some(heard) = desk.listen_home(&steps) {
        assert_eq!(heard.names().join(" "), "matchbox strike sizzle");
    }
}

/// Nor the fire, which goes on all the same.
#[test]
fn the_porch_says_nothing_of_matches() {
    let shots = tempfile::tempdir().unwrap();
    let run = |name: &str, before: &str| {
        let desk = Desk::with_trash("old.md");
        let shot = shots.path().join(name);
        let steps = format!(
            "{TAKE_MATCHES}; {MATCHES_TO_CAN}; {before}; {LOCK}; wait 1200; click; wait 4000;
             screenshot {}",
            shot.display()
        );
        let heard = desk.listen_home(&steps)?;
        Some((desk, heard, shot))
    };
    let runs = thread::scope(|scope| {
        let quiet = scope.spawn(|| run("quiet.png", "wait 100"));
        let fire = format!("{STRIKE}; click; wait 700");
        let fire = scope.spawn(move || run("fire.png", &fire));
        let held = scope.spawn(|| run("held.png", STRIKE));
        [quiet, fire, held].map(|run| run.join().unwrap())
    });
    if let [Some(quiet), Some(fire), Some(held)] = runs {
        assert!(same(&quiet.2, &fire.2) && same(&quiet.2, &held.2));
        assert_eq!(fire.0.everything(), ["room/a.md: words"]);
        assert_eq!(held.0.everything().len(), 3);
        for (_, heard, _) in [&fire, &held] {
            let names = heard.names();
            let hush = names.iter().position(|name| *name == "hush").unwrap();
            let after = &names[hush..];
            let fiery = ["puff", "burn", "smoke-alarm", "chirp"];
            assert!(!after.iter().any(|name| fiery.contains(name)), "{after:?}");
        }
    }
}

/// It flickers while you see it, until you blow it out.
/// After dark all the light around it does. By day it is a few pixels from over here.
#[test]
fn a_candle_burns_until_you_blow_it_out() {
    let desk = Desk::with_file();
    desk.put_mounts("");
    let shot = |name: &str| desk.path(&format!("{name}.png"));
    let show = |name: &str| format!("screenshot {}", shot(name).display());
    let steps = format!(
        "time 20:00; {TAKE_MATCHES}; {TO_CANDLE}; {STRIKE}; click; wait 300; right-click; wait 4500;
         {}; wait 400; {}; click; wait 4500; {}; wait 400; {}; click; wait 500",
        show("lit"),
        show("later"),
        show("out"),
        show("still")
    );
    if let Some(heard) = desk.listen_home(&steps) {
        // The last click strikes another.
        assert_eq!(heard.names().join(" "), "matchbox strike puff puff strike");
        assert!(!same(&shot("lit"), &shot("later")), "it does not flicker");
        assert!(!same(&shot("later"), &shot("out")));
        assert!(same(&shot("out"), &shot("still")));
    }
}

/// The box goes back where it was, with the match out.
#[test]
fn the_matches_go_back() {
    let desk = Desk::with_trash("old.md");
    let before = desk.everything();
    let back = "look -473 -134; wait 60; click; wait 900; look 473 134; wait 60; click; wait 600";
    let steps = format!("{TAKE_MATCHES}; {back}; {TO_NOTHING}; click; wait 300");
    if let Some(heard) = desk.listen_home(&steps) {
        let names = heard.names();
        assert_eq!(names[..4], ["matchbox", "strike", "matchbox", "puff"]);
        assert!(!names[4..].contains(&"strike"), "{names:?}");
        assert_eq!(desk.everything(), before);
    }
}

/// The lit screen of the beeper.
fn is_lcd(r: u8, g: u8, b: u8) -> bool {
    r.abs_diff(0x8e) < 6 && g.abs_diff(0xd8) < 6 && b.abs_diff(0xa2) < 6
}

const NEWS: &str = "notify Signal | Ada | Lunch at 12? The usual place, by the canal.";

/// A message comes up beside what you type in, and every key still goes there:
/// also R, which reads it once you walk.
#[test]
fn a_message_never_takes_the_keyboard() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 500; look -90 0; click; wait 600; type echo be; {NEWS}; type for;
         wait 400; type er > proof; screenshot {}; key enter; wait 300; key right-ctrl; wait 600;
         key r; wait 900; screenshot {}; key delete; wait 300; key esc; wait 900; screenshot {}",
        shot("typing.png").display(),
        shot("reading.png").display(),
        shot("after.png").display(),
    );
    let terminal = "foot --config=/dev/null";
    if !run(tmp.path(), &["--terminal", terminal], &steps) {
        return;
    }
    let proof = fs::read_to_string(shot("proof")).unwrap();
    assert_eq!(proof.trim(), "beforer");
    let lcd = |name: &str| Picture::open(&shot(name)).share(is_lcd);
    let (typing, reading) = (lcd("typing.png"), lcd("reading.png"));
    assert!((0.01..0.1).contains(&typing), "typing: {typing}");
    assert!(reading > 0.1, "reading: {reading}");
    assert_eq!(lcd("after.png"), 0.0);
}

/// The glass of the small display in the beeper's top edge.
fn is_top(r: u8, g: u8, b: u8) -> bool {
    (r, g, b) == (0xa9, 0xb8, 0x9f)
}

/// Where two pictures differ, from the top left to the bottom right, in the part
/// between these rows.
fn differs(a: &Path, b: &Path, rows: std::ops::Range<usize>) -> Option<[usize; 4]> {
    let (a, b) = (Picture::open(a).0, Picture::open(b).0);
    let wide = SIZE.0 as usize;
    let at = rows.flat_map(|y| (0..wide).map(move |x| (x, y)));
    let changed = at.filter(|(x, y)| {
        let at = (y * wide + x) * 4;
        a[at..at + 4] != b[at..at + 4]
    });
    changed.fold(None, |all, (x, y)| {
        let [left, top, right, bottom] = all.unwrap_or([x, y, x, y]);
        Some([left.min(x), top.min(y), right.max(x), bottom.max(y)])
    })
}

/// The beeper has the time while you walk, while you read, and while you type if
/// there is room for it below the window. Typing goes on meanwhile.
#[test]
fn the_beeper_tells_the_time() {
    // On the second display the window leaves too little of the picture.
    each(&[("640x400", true), (DISPLAY, false)], |(display, room)| {
        let tmp = tempfile::tempdir().unwrap();
        let shot = |name: &str| tmp.path().join(name);
        let steps = format!(
            "windows 1; wait 3000; screenshot {}; time 16:41; screenshot {};
             look -90 0; click; wait 700; type a; screenshot {}; time 9:05; type b; screenshot {};
             key right-ctrl; wait 600; {NEWS}; key r; wait 900; screenshot {}; time 9:06;
             screenshot {}",
            shot("walk.png").display(),
            shot("walk2.png").display(),
            shot("type.png").display(),
            shot("type2.png").display(),
            shot("read.png").display(),
            shot("read2.png").display(),
        );
        let extra = ["--display", display, "--time", "2027-01-02 16:40"];
        let Some(log) = little_app_with(tmp.path(), None, false, &extra, &steps) else {
            return;
        };
        let keys: Vec<_> = log.iter().filter(|l| l.starts_with("key")).collect();
        let typed = ["key 30 on Some(Window)", "key 48 on Some(Window)"];
        assert_eq!(keys[..2], typed);
        let top = |name: &str| Picture::open(&shot(name)).share(is_top);
        for name in ["walk.png", "read.png"] {
            assert!(top(name) > 0.003, "{name}: {}", top(name));
        }
        assert_eq!(top("type.png") > 0.003, *room, "{}", top("type.png"));
        if !room {
            assert_eq!(top("type.png"), 0.0);
        }
        let changed = |name: &str| {
            let [a, b] = ["", "2"].map(|n| shot(&format!("{name}{n}.png")));
            differs(&a, &b, 0..500)
        };
        assert!(changed("walk").is_some() && changed("read").is_some());
        // Only the last figure, in a corner of its own.
        let [left, top, right, bottom] = changed("read").unwrap();
        assert!(
            right - left < 30 && bottom - top < 40,
            "{:?}",
            changed("read")
        );
        let below = differs(&shot("type.png"), &shot("type2.png"), 470..500);
        assert_eq!(below.is_some(), *room, "{below:?}");
    });
}

/// The battery is on the beeper only if there is one, and leaves the time where it
/// was. A computer without one looks as ever.
#[test]
fn the_beeper_shows_the_battery() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    // By then the name of the room has gone, which would differ too.
    let steps = format!(
        "wait 3000; screenshot {}; battery 72; wait 100; screenshot {}; battery 71; wait 100;
         screenshot {}; battery 71 charging; wait 100; screenshot {}; battery none; wait 100;
         screenshot {}",
        shot("none.png").display(),
        shot("72.png").display(),
        shot("71.png").display(),
        shot("charging.png").display(),
        shot("gone.png").display(),
    );
    if !run(tmp.path(), &["--no-terminal"], &steps) {
        return;
    }
    let differs = |a: &str, b: &str| differs(&shot(a), &shot(b), 0..500);
    assert_eq!(differs("none.png", "gone.png"), None);
    // The part that is added, the figure, and the sign before that.
    let [left, top, right, _] = differs("none.png", "72.png").unwrap();
    assert!(right - left < 80 && top > 460, "{left} {top} {right}");
    let [figure, _, end, _] = differs("72.png", "71.png").unwrap();
    assert!(figure > left && end < right && end - figure < 12);
    let [_, _, sign, _] = differs("71.png", "charging.png").unwrap();
    assert!(sign < figure, "{sign} {figure}");
}

/// Run these steps with this battery, and say how many beeps there were.
fn beeps(percent: &str, extra: &[&str], steps: &str) -> Option<usize> {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("log");
    let log_name = log.to_str().unwrap();
    let mut all = vec![
        "--no-terminal",
        "--battery",
        percent,
        "--sound-log",
        log_name,
    ];
    all.extend(extra);
    run_from(Some(tmp.path()), Some(tmp.path()), &all, steps).then(|| {
        let log = fs::read_to_string(&log).unwrap();
        log.lines().filter(|line| line.contains("beep")).count()
    })
}

/// It warns twice on the way down, and takes that back once it is plugged in. The
/// `messages` steps fail if there is another number of them.
#[test]
fn a_low_battery_warns() {
    let down = "wait 300; messages 0; battery 15; messages 1; battery 14; wait 200; messages 1;
        battery 5; wait 200; messages 1; battery 4; wait 200; messages 1;
        battery 4 charging; wait 200; messages 0; battery 4; wait 200; messages 1;
        battery 80; wait 200; messages 0";
    each(&["none", "own"], |bus| {
        let beeps = beeps("16", &["--bus", bus], down);
        assert!(beeps.is_none_or(|beeps| beeps == 2), "{bus}: {beeps:?}");
    });
    // While you read, it waits until you put the beeper away.
    let reading = format!(
        "wait 300; {NEWS}; key r; wait 600; battery 5; messages 2; wait 600; key esc; wait 600"
    );
    let heard = beeps("50", &[], &reading);
    assert!(heard.is_none_or(|beeps| beeps == 1), "{heard:?}");
    // The first thing it hears may be bad enough.
    let beeps = beeps("3", &[], "messages 1; wait 300");
    assert!(beeps.is_none_or(|beeps| beeps == 1), "{beeps:?}");
}

/// Outside nothing shows or sounds. Back in it does once, if it still matters.
#[test]
fn a_battery_warns_nobody_outside() {
    each(
        &[("battery 4", 1), ("battery 9 charging", 0)],
        |(then, count)| {
            let tmp = tempfile::tempdir().unwrap();
            let shot = |name: &str| tmp.path().join(name);
            let out = format!(
                "wait 300; {LOCK}; wait 1500; screenshot {}; battery 9; wait 300; {then}; wait 300;
             screenshot {}",
                shot("one.png").display(),
                shot("two.png").display()
            );
            let Some(silent) = beeps("50", &[], &out) else {
                return;
            };
            assert_eq!(silent, 0);
            assert_eq!(differs(&shot("one.png"), &shot("two.png"), 0..500), None);
            let back = format!("{out}; {UNLOCK}; wait 300; messages {count}; wait 300");
            assert_eq!(beeps("50", &[], &back), Some(*count));
        },
    );
}

/// A tape has the battery as it is, also when that changes on the way.
#[test]
fn a_tape_shows_the_battery() {
    if !can_film() {
        return;
    }
    let steps = format!(
        "battery 80; {TAKE_CAMCORDER}; {RAISE}; screenshot TMP/80.png; battery 50; wait 100;
         screenshot TMP/50.png; battery 80; click; wait 1000; battery 20; wait 1000; click;
         wait 1500; {RAISE}; {TO_CABINET}; {KEEPSAKE}; click; wait 1500"
    );
    let Some((tmp, _)) = with_lens(&steps) else {
        return;
    };
    let shot = |name: &str| tmp.path().join(name);
    let finder = differs(&shot("80.png"), &shot("50.png"), 0..120);
    assert!(finder.is_some_and(|[left, ..]| left > 600), "{finder:?}");
    let files = files_in(&tmp, "home");
    let [tape] = &files[..] else {
        panic!("{files:?}");
    };
    // Only the battery, at the top right.
    let frames = seen_in(tape, "scale=800:500,crop=50:30:682:38", 50 * 30);
    let (first, last) = (&frames[2], &frames[frames.len() - 3]);
    assert!(apart(first, &frames[6]) < 3.0, "it changes by itself");
    assert!(apart(first, last) > 8.0, "{}", apart(first, last));
}

/// It hangs over the windows in the middle of the front wall, and shows the same
/// time as everything else. On a photo too, which has no beeper.
#[test]
fn the_clock_on_the_wall_tells_the_time() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "wait 3000; screenshot {}; time 16:40; screenshot {}",
        shot("one.png").display(),
        shot("two.png").display()
    );
    if !run(tmp.path(), &["--no-terminal"], &steps) {
        return;
    }
    let on_wall = |a: &Path, b: &Path| {
        let changed = differs(a, b, 0..400).expect("a clock that stands still");
        let [left, top, right, bottom] = changed;
        assert!(left > 385 && right < 415, "{changed:?}");
        assert!(top > 150 && bottom < 220, "{changed:?}");
    };
    on_wall(&shot("one.png"), &shot("two.png"));

    // Straight ahead, and back to where the way to the cabinet begins.
    let steps = |time: &str| {
        format!(
            "time {time}; {TAKE_CAMERA}; look 138 -15; {RAISE}; click; wait 1500; {RAISE};
             look -138 15; {TO_CABINET}; {KEEPSAKE}; click; wait 1500"
        )
    };
    let (one, two) = thread::scope(|scope| {
        let one = scope.spawn(|| with_lens(&steps("10:10")).unwrap().0);
        let two = scope.spawn(|| with_lens(&steps("16:40")).unwrap().0);
        (one.join().unwrap(), two.join().unwrap())
    });
    let [one, two] = [&one, &two].map(|tmp| files_in(tmp, "home").remove(0));
    assert_eq!(Picture::open(&one).share(is_top), 0.0);
    assert_eq!(differs(&one, &two, 400..500), None);
    on_wall(&one, &two);
}

/// The porch has no clock, but the alarm clock tells the same time as the others.
#[test]
fn only_the_alarm_clock_tells_the_time_to_those_outside() {
    let shoot = |lock: &str, wait: &str| {
        let tmp = tempfile::tempdir().unwrap();
        let shot = |name: &str| tmp.path().join(name);
        let steps = format!(
            "wait 300; {lock}; {wait}; screenshot {}; time 16:40; wait 100; screenshot {}",
            shot("one.png").display(),
            shot("two.png").display()
        );
        let ran = run_from(
            Some(tmp.path()),
            Some(tmp.path()),
            &["--no-terminal"],
            &steps,
        );
        ran.then(|| differs(&shot("one.png"), &shot("two.png"), 0..500).is_some())
    };
    let (porch, bed) = thread::scope(|scope| {
        let porch = scope.spawn(|| shoot(LOCK_UP, "wait 1500"));
        let bed = scope.spawn(|| shoot(LOCK, "wait 300; click; wait 1500"));
        (porch.join().unwrap(), bed.join().unwrap())
    });
    assert!(porch != Some(true), "the porch tells the time");
    assert!(bed != Some(false), "the alarm clock stands still");
}

/// Locked out, nothing shows that a message came, nor how many. Coming back in,
/// the beeper does.
#[test]
fn the_porch_says_nothing_of_messages() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let (tmp, shot) = (&tmp, &shot);
    let ran = std::thread::scope(|scope| {
        let runs = [("quiet", "wait 1"), ("news", NEWS)].map(|(name, news)| {
            scope.spawn(move || {
                let png = |when: &str| shot(&format!("{name}-{when}.png"));
                let steps = format!(
                    "{news}; wait 1000; {LOCK}; screenshot {}; wait 800; screenshot {};
                     {news}; {news} | critical; wait 300; screenshot {};
                     type x; wait 400; screenshot {}; key enter; wait 2700; screenshot {}",
                    png("first").display(),
                    png("before").display(),
                    png("locked").display(),
                    png("typed").display(),
                    png("back").display(),
                )
                .replace("wait 1 | critical", "wait 1");
                run(tmp.path(), &["--no-terminal"], &steps)
            })
        });
        runs.map(|run| run.join().unwrap())
    });
    if ran != [true, true] {
        return;
    }
    for when in ["first", "before", "locked", "typed"] {
        let [quiet, news] = ["quiet", "news"].map(|name| shot(&format!("{name}-{when}.png")));
        assert!(same(&quiet, &news), "{when}");
    }
    let [quiet, news] = ["quiet", "news"].map(|name| shot(&format!("{name}-back.png")));
    assert_eq!(Picture::open(&quiet).share(is_lcd), 0.0);
    assert!(Picture::open(&news).share(is_lcd) > 0.01);
}

/// A light on the Walkman that is on, and its button pushed in to mute.
fn is_lamp(r: u8, g: u8, b: u8) -> bool {
    r.abs_diff(0xff) < 6 && g.abs_diff(0xb5) < 6 && b.abs_diff(0x45) < 6
}

fn is_muted(r: u8, g: u8, b: u8) -> bool {
    r.abs_diff(0xff) < 6 && g.abs_diff(0x4a) < 6 && b.abs_diff(0x20) < 6
}

/// The volume keys work while you type, and no app hears of them. The Walkman
/// shows it, for a moment.
#[test]
fn volume_keys_are_for_no_app() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; click; wait 600; type a; key volume-up; volume-is 45;
         type b; wait 300; screenshot {}; key mute; volume-is 45 muted; wait 200; screenshot {};
         key volume-down 1500; volume-is 0 muted; chord right-ctrl volume-up; volume-is 5; type c;
         wait 2600; screenshot {}",
        shot("up.png").display(),
        shot("muted.png").display(),
        shot("gone.png").display(),
    );
    let extra = ["--volume", "40"];
    let Some(log) = little_app_with(tmp.path(), None, false, &extra, &steps) else {
        return;
    };
    let keys: Vec<_> = log.iter().filter(|l| l.starts_with("key")).collect();
    let on = |key: u32| format!("key {key} on Some(Window)");
    // The app has the keyboard still, as that was no tap of the release key.
    assert_eq!(keys, [&on(30), &on(48), &on(97), &on(46)]);
    let share = |name: &str, what: fn(u8, u8, u8) -> bool| Picture::open(&shot(name)).share(what);
    assert!(share("up.png", is_lamp) > 0.0005);
    assert_eq!(share("up.png", is_muted), 0.0);
    assert_eq!(share("muted.png", is_lamp), 0.0);
    assert!(share("muted.png", is_muted) > 0.0005);
    for what in [is_lamp, is_muted] {
        assert_eq!(share("gone.png", what), 0.0);
    }
}

/// Where the thumbwheel and the button are on the lifted Walkman, from the middle.
const LIFT_IT: &str = "key v; wait 700";
const WHEEL_UP: &str = "look 86 -104; click";
const THEN_DOWN: &str = "look 0 24; click";
const THEN_MUTE: &str = "look -48 -14; click";

#[test]
fn the_walkman_turns_and_mutes() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "{LIFT_IT}; volume-is 40; {WHEEL_UP}; volume-is 45; {THEN_DOWN}; volume-is 40;
         {THEN_MUTE}; volume-is 40 muted; key m; volume-is 40; scroll -2; volume-is 50; scroll 1;
         volume-is 45; key up; key up; key down; volume-is 50; key down 1300; volume-is 0;
         output none; wait 100; output Headphones 95; wait 100;
         screenshot {}; volume 130; volume-is 130; key volume-up; volume-is 130; key volume-down;
         volume-is 125; key w 300; {LIFT_IT}; screenshot {}; key r; wait 700; key esc; wait 700;
         {LIFT_IT}; look -390 0; click; wait 700; screenshot {}",
        shot("lifted.png").display(),
        shot("away.png").display(),
        shot("clicked-away.png").display(),
    );
    if !run(tmp.path(), &["--no-terminal", "--volume", "40"], &steps) {
        return;
    }
    let lit = |name: &str| Picture::open(&shot(name)).share(is_lamp);
    assert!(lit("lifted.png") > 0.001);
    assert_eq!((lit("away.png"), lit("clicked-away.png")), (0.0, 0.0));
}

/// It is not in the finder, though the keys still work.
#[test]
fn the_camera_does_not_see_the_walkman() {
    let desk = Desk::new();
    let (shot, home) = (desk.path("finder.png"), desk.path("home"));
    let steps = format!(
        "{TAKE_CAMERA}; {RAISE}; key volume-up; volume-is 100; wait 500; screenshot {}",
        shot.display()
    );
    let extra = ["--no-terminal", "--volume", "95"];
    if run_from(Some(&home), Some(&home), &extra, &steps) {
        assert_eq!(Picture::open(&shot).share(is_lamp), 0.0);
    }
}

/// On the porch you see what you do. Asleep it stays dark, and nothing wakes you.
#[test]
fn locked_out_you_can_still_turn_it_down() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "wait 300; {LOCK_UP}; key volume-down; volume-is 85; wait 500; screenshot {}; wait 2500;
         screenshot {}; key mute; volume-is 85 muted; key mute; volume-is 85; {UNLOCK}; {LOCK};
         wait 9000; key volume-down; volume-is 80; wait 700; screenshot {}; key b; wait 700;
         screenshot {}",
        shot("porch.png").display(),
        shot("still.png").display(),
        shot("asleep.png").display(),
        shot("clock.png").display(),
    );
    let extra = ["--no-terminal", "--volume", "90"];
    if !run_from(Some(tmp.path()), Some(tmp.path()), &extra, &steps) {
        return;
    }
    let lit = |name: &str| Picture::open(&shot(name)).share(is_lamp);
    assert!(lit("porch.png") > 0.0005);
    assert_eq!((lit("still.png"), lit("asleep.png")), (0.0, 0.0));
    let plain = |name: &str| {
        let picture = Picture::open(&shot(name)).0;
        picture.chunks(4).all(|p| p == &picture[..4])
    };
    assert!(plain("asleep.png") && !plain("clock.png"));
}

/// Unless it has one to pretend with, a headless run has no volume. Yours stays as
/// it is.
#[test]
fn headless_runs_leave_the_volume_alone() {
    let tmp = tempfile::tempdir().unwrap();
    // A sound server that must not be asked.
    let socket = tmp.path().join("native");
    let server = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    server.set_nonblocking(true).unwrap();
    let set = [("PULSE_SERVER", format!("unix:{}", socket.display()).into())];
    for extra in [&["--no-terminal"][..], &["--no-terminal", "--volume", "5"]] {
        let steps = "key volume-up; key mute; key v; wait 700; scroll 1; wait 200";
        if run_with(Some(tmp.path()), None, &set, extra, steps) {
            let error = server.accept().unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
        }
    }
}

/// The ring of the boom mic, while nobody can hear you.
fn is_hushed(r: u8, g: u8, b: u8) -> bool {
    // Its facets differ.
    r > 0xf0 && (0x30..0x78).contains(&g) && (0x28..0x68).contains(&b)
}

/// The same for the row on its tag, by day.
fn is_muted_tag(r: u8, g: u8, b: u8) -> bool {
    r.abs_diff(0xc9) < 4 && g.abs_diff(0x38) < 4 && b.abs_diff(0x2b) < 4
}

fn is_foam(r: u8, g: u8, b: u8) -> bool {
    let grey = r.abs_diff(g) < 8 && g.abs_diff(b) < 10;
    grey && (0x22..0x60).contains(&g)
}

/// The upper right, where it comes in.
fn dips(shot: &Path, matches: fn(u8, u8, u8) -> bool) -> f32 {
    Picture::open(shot).part((0.6, 0.0), (1.0, 0.35), matches)
}

/// Where the mic is while you walk.
const AT_THE_MIC: &str = "look 198 -119";

/// Look at it and click, or press M. What the light says is what the server says, which
/// takes its time.
#[test]
fn a_boom_mic_dips_in_and_mutes() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "wait 3000; screenshot {}; listen Firefox OBS; wait 700; screenshot {}; {AT_THE_MIC};
         wait 1200; mic slow 900; click; wait 400; screenshot {}; mic-is unmuted; mic-is muted;
         wait 100; screenshot {}; mic fine; click; mic-is unmuted; look -198 119; key m;
         mic-is muted; mic refuses; key m; wait 300; mic-is muted; mic fine; key m;
         mic-is unmuted; listen none; wait 1200; screenshot {}; wait 1800; screenshot {}",
        shot("before.png").display(),
        shot("there.png").display(),
        shot("asked.png").display(),
        shot("muted.png").display(),
        shot("lingers.png").display(),
        shot("gone.png").display(),
    );
    if !run(tmp.path(), &["--no-terminal", "--mic"], &steps) {
        return;
    }
    assert_eq!(dips(&shot("before.png"), is_foam), 0.0);
    assert!(dips(&shot("there.png"), is_foam) > 0.002);
    let ring = |name: &str| Picture::open(&shot(name)).share(is_hushed);
    assert_eq!(ring("asked.png"), 0.0, "it lies");
    assert!(ring("muted.png") > 0.0001);
    assert!(Picture::open(&shot("muted.png")).share(is_muted_tag) > 0.001);
    assert!(dips(&shot("lingers.png"), is_foam) > 0.002);
    assert!(same_above(&shot("before.png"), &shot("gone.png")));
}

/// The keyboard's key for it works while you type, and no app hears of it. Nor of M with
/// the release key, if that is Super. Without one, M is a letter.
#[test]
fn the_microphone_key_is_for_no_app() {
    let on = |key: u32| format!("key {key} on Some(Window)");
    let cases = [
        ("super", vec![on(50)]),
        ("right-ctrl", vec![on(50), on(97), on(50), on(97)]),
    ];
    each(&cases, |(release, heard)| {
        let tmp = tempfile::tempdir().unwrap();
        let shot = |name: &str| tmp.path().join(name);
        let after = if *release == "super" {
            "mic-is unmuted"
        } else {
            "mic-is muted"
        };
        let steps = format!(
            "windows 1; wait 300; look -90 0; click; wait 600; key m; wait 100; mic-is unmuted;
             listen Firefox; key mic-mute; mic-is muted; wait 900; screenshot {};
             chord {release} m; wait 300; {after}; key {release}; wait 100; key m; wait 1200;
             screenshot {}",
            shot("typing.png").display(),
            shot("walking.png").display(),
        );
        let extra = ["--mic", "--release-key", release];
        let Some(log) = little_app_with(tmp.path(), None, false, &extra, &steps) else {
            return;
        };
        let keys: Vec<_> = log
            .iter()
            .filter(|l| l.starts_with("key"))
            .cloned()
            .collect();
        let keys: Vec<_> = keys
            .into_iter()
            .filter(|key| !key.starts_with("key 125"))
            .collect();
        assert_eq!(&keys, heard, "{release}");
        assert!(dips(&shot("typing.png"), is_hushed) > 0.0);
        // M right after the tap did the opposite of the last.
        let hushed = dips(&shot("walking.png"), is_hushed) > 0.0;
        assert_eq!(hushed, *release == "super", "{release}");
    });
}

/// Over a whole screen only its tip stays, and clicks there are for the app.
#[test]
fn only_its_tip_is_over_a_whole_screen() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 3500; look -90 0; key f; {FILLED}; listen Firefox OBS; wait 900;
         screenshot {}; wait 4000; screenshot {}; listen none; wait 3000; screenshot {};
         listen Firefox; wait 900; look 700 -420; click; wait 200; mic-is unmuted",
        shot("news.png").display(),
        shot("tip.png").display(),
        shot("gone.png").display(),
    );
    let Some(log) = little_app_with(tmp.path(), None, false, &["--mic"], &steps) else {
        return;
    };
    let covered = |name: &str| 1.0 - Picture::open(&shot(name)).share(is_blue);
    let (news, tip, gone) = (covered("news.png"), covered("tip.png"), covered("gone.png"));
    assert!(news > tip + 0.002, "{news} {tip}");
    assert!((0.001..0.01).contains(&(tip - gone)), "{tip} {gone}");
    assert!(
        log.iter().any(|line| line.starts_with("click on")),
        "{log:?}"
    );
}

/// Somebody on the porch sees that it listens, but not who does. They can mute it, and
/// no more than that. Asleep it is dark until the clock shows.
#[test]
fn locked_out_you_can_only_mute_it() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |who: &str, name: &str| tmp.path().join(format!("{who}-{name}.png"));
    let who = ["Firefox", "Somebody-else"];
    each(&who, |who| {
        let steps = format!(
            "wait 300; listen {who}; {LOCK_UP}; wait 500; screenshot {}; key mic-mute;
             mic-is muted; wait 500; screenshot {}; key mic-mute; wait 300; mic-is muted;
             {UNLOCK}; key m; mic-is unmuted; {LOCK}; screenshot {}; wait 9000; key mic-mute;
             mic-is muted; wait 300; screenshot {}; key b; wait 1200; screenshot {}",
            shot(who, "porch").display(),
            shot(who, "muted").display(),
            shot(who, "first").display(),
            shot(who, "asleep").display(),
            shot(who, "clock").display(),
        );
        run_from(
            Some(tmp.path()),
            Some(tmp.path()),
            &["--no-terminal", "--mic"],
            &steps,
        );
    });
    if !shot(who[0], "clock").exists() {
        return;
    }
    for name in ["porch", "muted", "clock"] {
        assert!(same(&shot(who[0], name), &shot(who[1], name)), "{name}");
    }
    assert!(dips(&shot(who[0], "porch"), is_foam) > 0.002);
    assert_eq!(dips(&shot(who[0], "porch"), is_hushed), 0.0);
    for name in ["muted", "clock"] {
        assert!(dips(&shot(who[0], name), is_hushed) > 0.0, "{name}");
    }
    for name in ["first", "asleep"] {
        let picture = Picture::open(&shot(who[0], name)).0;
        assert!(picture.chunks(4).all(|p| p == &picture[..4]), "{name}");
    }
}

/// A photo never has it.
#[test]
fn the_mic_is_on_no_photo() {
    let steps = format!(
        "{TAKE_CAMERA}; listen Firefox; mic muted; {RAISE}; screenshot TMP/finder.png; click;
         wait 1500; {RAISE}; {TO_CABINET}; {KEEPSAKE}; click; wait 1500"
    );
    let Some((tmp, _)) = with_lens_and(&["--mic"], &steps) else {
        return;
    };
    let files = files_in(&tmp, "home");
    let [photo] = &files[..] else {
        panic!("{files:?}");
    };
    assert!(dips(&tmp.path().join("finder.png"), is_hushed) > 0.0);
    assert_eq!(dips(photo, is_hushed), 0.0);
}

/// A tape does, as a blooper. But its tag is blank, so that it does not say whom you
/// talked to.
#[test]
fn a_tape_has_the_mic_with_a_blank_tag() {
    if !can_film() {
        return;
    }
    let steps = format!(
        "{TAKE_CAMCORDER}; listen Firefox; {RAISE}; wait 300; screenshot TMP/finder.png; click;
         wait 1000; click; wait 1500; {RAISE}; {TO_CABINET}; {KEEPSAKE}; click; wait 1500"
    );
    let Some((tmp, _)) = with_lens_and(&["--mic"], &steps) else {
        return;
    };
    let files = files_in(&tmp, "home");
    let [tape] = &files[..] else {
        panic!("{files:?}");
    };
    let finder = Picture::open(&tmp.path().join("finder.png"));
    let ink = |r: u8, g: u8, b: u8| r < 0x80 && g < 0x70 && b < 0x60;
    let tag = ((0.92, 0.136), (0.985, 0.152));
    assert!(finder.part(tag.0, tag.1, ink) > 0.05, "no tag there");
    // Clear of the camcorder's own battery.
    let (wide, high) = (48, 8);
    let frames = seen_in(tape, "scale=800:500,crop=48:8:738:68", wide * high);
    let frame = &frames[frames.len() / 2];
    assert!(frame.iter().all(|light| *light > 200), "{frame:?}");
    // And there is the mic.
    let foam = seen_in(tape, "scale=800:500,crop=10:4:722:24", 40);
    let foam = &foam[foam.len() / 2];
    assert!(foam.iter().all(|light| *light < 110), "{foam:?}");
}

/// Yours stays as it is, and nobody asks about it.
#[test]
fn headless_runs_leave_the_microphone_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let socket = tmp.path().join("native");
    let server = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    server.set_nonblocking(true).unwrap();
    let set = [("PULSE_SERVER", format!("unix:{}", socket.display()).into())];
    for extra in [&["--no-terminal"][..], &["--no-terminal", "--mic"]] {
        let steps = "wait 300; key m; key mic-mute; wait 300";
        if run_with(Some(tmp.path()), None, &set, extra, steps) {
            let error = server.accept().unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
        }
    }
}

/// The whole protocol, with an app on the bus that the program makes.
#[test]
fn apps_hear_what_becomes_of_their_messages() {
    let tmp = tempfile::tempdir().unwrap();
    let app = std::thread::spawn({
        let tmp = tmp.path().to_owned();
        move || {
            let mut app = Notifier::new(&tmp)?;
            let closed = |id: u32, why: &str| Some(("NotificationClosed".into(), id, why.into()));

            let first = app.notify(0, ("One", ""), &[], &[], -1);
            assert_eq!(app.notify(first, ("Two", ""), &[], &[], -1), first);
            assert!(app.close(first));
            assert_eq!(app.hear(), closed(first, "3"));
            assert!(!app.close(first), "it is gone");

            let passing = [("transient", true.into())];
            let short = app.notify(0, ("Passing", ""), &[], &passing, 50);
            assert_eq!(app.hear(), closed(short, "1"));

            let actions = ["default", "", "reply", "Reply", "later", "Later"];
            let ada = app.notify(0, ("Ada", ""), &actions, &[], -1);
            let bob = app.notify(0, ("Bob", ""), &[], &[], 0);
            assert!(first < short && short < ada && ada < bob);

            // You delete the newest and choose the first action of the other.
            assert_eq!(app.hear(), closed(bob, "2"));
            let (signal, id, token) = app.hear()?;
            assert_eq!((signal.as_str(), id), ("ActivationToken", ada));
            assert!(!token.is_empty());
            let reply = ("ActionInvoked".into(), ada, "reply".into());
            assert_eq!(app.hear(), Some(reply));
            assert_eq!(app.hear(), closed(ada, "2"));
            Some(())
        }
    });
    let steps = "windows 1; messages 2; key r; wait 600; key delete; wait 100;
                 key down; wait 100; key enter; wait 500";
    let terminal = notifier::terminal(tmp.path());
    let extra = ["--bus", "own", "--terminal", &terminal];
    if run(tmp.path(), &extra, steps) {
        app.join().unwrap().expect("the program ended too early");
    }
}

/// From another room, a message takes you to its app's window, or brings that
/// to you. That the app has gone by then changes nothing.
#[test]
fn a_message_leads_to_its_window() {
    let (choose_go, choose_fetch) = ("key enter; key enter", "key enter; key down; key enter");
    for (choose, goes) in [(choose_go, true), (choose_fetch, false)] {
        let tmp = tempfile::tempdir().unwrap();
        let other = tmp.path().join("a");
        fs::create_dir(&other).unwrap();
        let app = std::thread::spawn({
            let tmp = tmp.path().to_owned();
            move || {
                let app = Notifier::new(&tmp)?;
                app.notify(
                    0,
                    ("Done", ""),
                    &[],
                    &[("desktop-entry", "foot".into())],
                    -1,
                );
                Some(())
            }
        });
        let shot = tmp.path().join("shot.png");
        let steps = format!(
            "windows 1; messages 1; wait 200; look -191 23; click; room {}; windows 0;
             key r; wait 700; {choose}; wait 100; room {}; windows 1; wait 1200; screenshot {}",
            other.display(),
            if goes { tmp.path() } else { &other }.display(),
            shot.display(),
        );
        let terminal = notifier::terminal(tmp.path());
        let extra = ["--bus", "own", "--terminal", &terminal];
        if !run(tmp.path(), &extra, &steps) {
            return;
        }
        app.join().unwrap().expect("the program ended too early");
        let picture = Picture::open(&shot);
        // Right in front of you, or only in the corner where you hold it.
        let ahead = picture.part((0.4, 0.4), (0.6, 0.6), is_red);
        let held = picture.held(is_red);
        assert!(held > 0.2, "{held}");
        assert_eq!(ahead > 0.9, goes, "{ahead}");
    }
}

/// Also to a workspace whose gun is back on the rack.
#[test]
fn a_message_leads_into_a_workspace() {
    let tmp = tempfile::tempdir().unwrap();
    let app = std::thread::spawn({
        let tmp = tmp.path().to_owned();
        move || {
            let app = Notifier::new(&tmp)?;
            let hints = [("desktop-entry", "foot".into())];
            app.notify(0, ("Done", ""), &[], &hints, -1);
            Some(())
        }
    });
    let home = tmp.path().display();
    let steps = format!(
        "{TAKE_2}; {FIRE}; {INTO_2}; {ASK}; key e; messages 1; wait 700; {WAY_OUT}; room {home};
         wait 300; {TO_THE_RACK}; click; wait 300; key r; wait 700; key enter; key enter;
         workspace 2; windows 1; wait 500; {WAY_OUT}; room {home}"
    );
    let terminal = notifier::terminal(tmp.path());
    let extra = ["--bus", "own", "--no-terminal", "--terminal", &terminal];
    if run_from(Some(tmp.path()), Some(tmp.path()), &extra, &steps) {
        app.join().unwrap().expect("the program ended too early");
    }
}

/// Unless you ask for a bus, a headless run has none, least of all yours.
#[test]
fn headless_apps_have_no_bus() {
    let tmp = tempfile::tempdir().unwrap();
    let terminal = notifier::terminal(tmp.path());
    if run(tmp.path(), &["--terminal", &terminal], "windows 1") {
        let address = fs::read_to_string(tmp.path().join("address")).unwrap();
        assert_eq!(address.trim(), "disabled:");
    }
}

/// What plays in the background.
const PIANO: [&str; 2] = ["chords", "notes"];
const GARDEN: [&str; 3] = ["leaves", "chirps", "songs"];

/// What a run would have played but for the background, and how loud and when.
struct Heard(Vec<(String, f32)>, Vec<f32>);

/// What a run had in the background, each time that changed: `piano`, `garden` or
/// nothing.
fn background(log: &Path) -> Vec<&'static str> {
    let log = fs::read_to_string(log).unwrap();
    let mut on: Vec<String> = Vec::new();
    let mut all = Vec::new();
    for line in log.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if !PIANO.iter().chain(&GARDEN).any(|name| *name == words[1]) {
            continue;
        }
        on.retain(|name| name != words[1]);
        if words[2] != "0.00" {
            on.push(words[1].into());
        }
        // In between, one goes before the other comes.
        let now = if on == PIANO {
            "piano"
        } else if on == GARDEN {
            "garden"
        } else if on.is_empty() {
            "nothing"
        } else {
            continue;
        };
        all.push(now);
    }
    all
}

impl Heard {
    fn read(log: &Path) -> Heard {
        let log = fs::read_to_string(log).unwrap();
        let mut last = 0.0;
        let mut times = Vec::new();
        let behind = |line: &&str| PIANO.iter().chain(&GARDEN).any(|name| line.contains(name));
        let all = log.lines().filter(|line| !behind(line)).map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            let [time, name, loud] = words[..] else {
                panic!("{line}");
            };
            let time: f32 = time.parse().unwrap();
            assert!(time >= last, "{log}");
            last = time;
            times.push(time);
            (name.to_owned(), loud.parse().unwrap())
        });
        Heard(all.collect(), times)
    }

    fn steps(&self) -> usize {
        self.0.iter().filter(|(name, _)| name == "step").count()
    }

    /// All but the steps.
    fn names(&self) -> Vec<&str> {
        let names = self.0.iter().map(|(name, _)| name.as_str());
        names.filter(|name| *name != "step").collect()
    }

    fn loud(&self, name: &str) -> f32 {
        self.0.iter().find(|(n, _)| n == name).unwrap().1
    }
}

/// Run these steps with a file in the room and one in the trash, and listen.
fn listen(steps: &str) -> Option<Heard> {
    listen_with(&["--terminal", FOOT], steps)
}

fn listen_with(more: &[&str], steps: &str) -> Option<Heard> {
    let desk = Desk::with_trash("old.md");
    let log = desk.path("sounds");
    let log_to = log.display().to_string();
    let mut extra = vec!["--sound-log", &log_to];
    extra.extend(more);
    desk.run_trash(&extra, steps).then(|| Heard::read(&log))
}

/// Each moment sounds once, in order.
#[test]
fn everything_you_do_sounds() {
    const CLICK_FILE: &str = "wait 200; look 219 43; click; wait 600; look 0 178; click; wait 400";
    let taken = "drawer-open folder-out folder-out bag-in drawer-shut";
    let cases = [
        // Doors, and standing still.
        (
            format!("wait 200; {AT_A}; click; wait 1500"),
            "door-open door-shut",
        ),
        ("wait 1000".into(), ""),
        // The hop.
        (
            "key space; wait 900; key space 0; key space 0; wait 900".into(),
            "hop land hop land",
        ),
        // The cabinet.
        (
            format!("{CLICK_FILE}; key esc; wait 300; key esc; wait 500"),
            "drawer-open folder-out folder-back drawer-shut",
        ),
        // A file in the trash, and a copy of one.
        (
            format!("{TAKE}; look 86 36; click; wait 1500"),
            "* toss bin",
        ),
        (format!("{TAKE}; {COPY}"), "* copy"),
        // The trash.
        (
            format!("{CAN}; {FLATTEN}; key esc; key space; wait 800; key esc; wait 800"),
            "tip flatten crumple jiggle can",
        ),
        (
            format!("{CAN}; {FLATTEN}; {DELETE}; click; wait 2500"),
            "tip flatten button crumple throw",
        ),
        (
            format!("{CAN}; key e; wait 500; key e; wait 500"),
            "can can",
        ),
        (
            format!("{CAN}; key e; wait 500; {WINDOW}; click; wait 2500"),
            "can shake",
        ),
        // Windows, and the bag.
        (
            format!(
                "{ASK}; look -90 0; key e; wait 500; key e; wait 500; key q; windows 0; wait 300"
            ),
            "pick-up hang pick-up throw",
        ),
        (
            "key tab; wait 700; key space; wait 900; key tab; wait 500".into(),
            "bag-open bag-jiggle",
        ),
        // The gun, which only fizzles where it has no room.
        (FIRE.into(), "gun gate"),
        ("look 0 -900; right-click; wait 600".into(), "gun fizz"),
        // The beeper.
        (
            format!("wait 200; {NEWS}; messages 1; wait 500; key r; wait 600; key enter; wait 300"),
            "button",
        ),
        // Asleep, and up again. For the porch see below.
        (
            format!("{LOCK}; wait 500; {UNLOCK}"),
            "hush into-bed alarm bed",
        ),
        (
            format!("{LOCK}; wait 100; key esc; key enter; wait 700; key esc; wait 300"),
            "hush into-bed clunk snore",
        ),
    ];
    each(&cases, |(steps, wanted)| {
        let Some(heard) = listen(steps) else {
            return;
        };
        let wanted = wanted.replace('*', taken);
        assert_eq!(heard.names().join(" "), wanted, "{steps}");
    });
}

/// Whatever flies out of the window hits somebody, if it always is to.
#[test]
fn whatever_flies_out_can_hit_somebody() {
    const YELLS: [&str; 4] = ["--yells", "100", "--terminal", FOOT];
    const BRIEF: [&str; 4] = [
        "--yells",
        "100",
        "--terminal",
        "foot --config=/dev/null sleep 4",
    ];
    let trash = format!("{CAN}; {FLATTEN}; {DELETE}; click; wait 2500");
    let thrown = format!("{ASK}; key q; windows 0; {LOCK}; wait 300");
    let closes = format!("{ASK}; look -90 0; key e; windows 0; wait 300");
    let asleep = format!("{ASK}; look -90 0; key e; wait 300; {LOCK}; windows 0; wait 300");
    thread::scope(|scope| {
        scope.spawn(|| {
            if let Some(heard) = listen_with(&YELLS, &trash) {
                let wanted = "tip flatten button crumple hit";
                assert_eq!(heard.names().join(" "), wanted);
            }
        });
        scope.spawn(|| {
            // Out of your hands, and then you lock.
            if let Some(heard) = listen_with(&YELLS, &thrown) {
                assert_eq!(heard.names()[..3], ["pick-up", "hit", "hush"]);
                assert_eq!(heard.loud("hit"), 1.0);
            }
        });
        scope.spawn(|| {
            // Off the wall by itself, some way off.
            if let Some(heard) = listen_with(&BRIEF, &closes) {
                assert_eq!(heard.names().join(" "), "pick-up hang hit");
                assert!((0.2..0.9).contains(&heard.loud("hit")));
            }
        });
        scope.spawn(|| {
            if let Some(heard) = listen_with(&BRIEF, &asleep) {
                let names = heard.names();
                assert!(names.contains(&"hush"));
                assert!(!names.contains(&"hit") && !names.contains(&"throw"));
            }
        });
    });
}

#[test]
fn feet_and_distance_can_be_heard() {
    let cases = ["key a 2600", "key w 100"];
    let steps = cases.map(|steps| listen(&format!("wait 200; {steps}")));
    if let [Some(walked), Some(barely)] = steps {
        let walked = walked.steps();
        assert!((2..=6).contains(&walked), "{walked} steps");
        assert_eq!(barely.steps(), 0);
    }
    // From the entrance, a window goes to a wall some way off.
    let hung = format!("{ASK}; look -90 0; key e; wait 300");
    if let Some(heard) = listen(&hung) {
        assert!((0.2..0.9).contains(&heard.loud("hang")));
        assert_eq!(heard.loud("pick-up"), 1.0);
    }
}

/// The motor runs while the car moves, and no longer.
#[test]
fn the_lift_can_be_heard() {
    let desk = Desk::new();
    make_dirs(&desk.path("room"), 9);
    let log = desk.path("sounds");
    let extra = ["--no-terminal", "--sound-log", &log.display().to_string()];
    let steps = format!("wait 200; {STEP_IN}; type d7; key enter; wait 1500; key s 3000");
    if !desk.run(&extra, &steps) {
        return;
    }
    let heard = Heard::read(&log);
    let ride = "lift-motor lift-motor lift-open";
    assert_eq!(
        heard.names().join(" "),
        format!("button button button {ride} {ride}")
    );
}

#[test]
fn portals_and_shut_doors_can_be_heard() {
    let desk = Desk::new();
    let link = desk.path("room/jump");
    let (log, far) = (desk.path("sounds"), desk.path("home"));
    for (to, wanted) in [
        (far.as_path(), "portal"),
        (Path::new("/nowhere"), "refused"),
    ] {
        let _ = fs::remove_file(&link);
        fs::remove_dir(desk.path("room/a")).unwrap_or_default();
        std::os::unix::fs::symlink(to, &link).unwrap();
        let extra = ["--no-terminal", "--sound-log", &log.display().to_string()];
        if desk.run(&extra, "wait 200; look 660 23; click; wait 1500") {
            assert_eq!(Heard::read(&log).names(), [wanted]);
        }
    }
}

#[test]
fn the_ways_out_can_be_heard() {
    let cases = [
        (
            AT_THE_WINDOW,
            "click; wait 1500; click; wait 6000",
            "jump alarm waking bed",
        ),
        (
            AT_THE_BUTTON,
            "click; wait 700; click; wait 6000",
            "red-cover red-press light light light alarm waking bed",
        ),
        (
            AT_THE_BUTTON,
            "click; wait 300; look 300 0; wait 1200",
            "red-cover red-cover",
        ),
    ];
    each(&cases, |(at, steps, wanted)| {
        let desk = Desk::new();
        let log = desk.path("sounds");
        let extra = ["--no-terminal", "--sound-log", &log.display().to_string()];
        let steps = format!("wait 300; {at}; {steps}");
        if run_from(
            Some(&desk.path("room")),
            Some(&desk.path("room")),
            &extra,
            &steps,
        ) {
            assert_eq!(Heard::read(&log).names().join(" "), *wanted, "{steps}");
        }
    });
}

/// In bed already, you snore until you ring the clock, and yawn as you get up.
/// The night after shutting down is only its end, and Esc makes it shorter.
#[test]
fn a_night_can_be_heard() {
    const PRESS: &str = "look 1571 28; click; wait 700; click";
    let jumped = "red-cover red-press light light light alarm waking bed";
    let cases = [
        (
            format!("{TO_SLEEP}; wait 4600; {UNLOCK}; wait 1000"),
            "bed button hush snore snore alarm bed waking",
        ),
        (format!("{PRESS}; wait 7000"), jumped),
        (
            format!("{PRESS}; wait 3100; key esc; wait 2500"),
            "red-cover red-press light light light waking bed",
        ),
    ];
    each(&cases, |(steps, wanted)| {
        let desk = Desk::new();
        let log = desk.path("sounds");
        let extra = ["--no-terminal", "--sound-log", &log.display().to_string()];
        let room = desk.path("room");
        if run_from(
            Some(&room),
            Some(&room),
            &extra,
            &format!("wait 300; {steps}"),
        ) {
            let heard = Heard::read(&log);
            assert_eq!(heard.names().join(" "), *wanted, "{steps}");
            if let Some(hush) = heard.names().iter().position(|name| *name == "hush") {
                for (at, wanted) in heard.1[hush + 1..].iter().zip([1.5, 3.3]) {
                    let late = at - heard.1[hush] - wanted;
                    assert!((-0.1..0.4).contains(&late), "{late} s late for {wanted}");
                }
            }
        }
    });
}

#[test]
fn the_rack_can_be_heard() {
    let desk = Desk::new();
    let (log, home) = (desk.path("sounds"), desk.path("home"));
    let extra = ["--no-terminal", "--sound-log", &log.display().to_string()];
    let steps = format!("{TAKE_2}; look -487 -56; click; wait 700");
    if run_from(Some(&home), Some(&home), &extra, &steps) {
        assert_eq!(Heard::read(&log).names(), ["pick-up", "hang"]);
    }
}

/// Out through the front door, with the wrong key first.
#[test]
fn the_front_door_can_be_heard() {
    let desk = Desk::new();
    let (log, home) = (desk.path("sounds"), desk.path("home"));
    let extra = ["--no-terminal", "--sound-log", &log.display().to_string()];
    let steps = format!("wait 300; {LOCK_UP}; key enter; wait 1500; {UNLOCK}");
    if run_from(Some(&home), Some(&home), &extra, &steps) {
        assert_eq!(
            Heard::read(&log).names().join(" "),
            "hush key-in bolt key-in rattle key-in bolt door-open door-shut"
        );
    }
}

/// Run these steps with the front door in reach, and say what was in the
/// background.
fn in_the_background(steps: &str, extra: &[&str]) -> Option<Vec<&'static str>> {
    let desk = Desk::new();
    let (log, home) = (desk.path("sounds"), desk.path("home"));
    let log_to = log.display().to_string();
    let mut all = vec!["--no-terminal", "--sound-log", &log_to];
    all.extend(extra);
    let ran = run_from(
        Some(&home),
        Some(&home),
        &all,
        &format!("wait 300; {steps}"),
    );
    ran.then(|| background(&log))
}

const BUDS: &str = "key tab; wait 700; key 7; wait 600; right-click; wait 200";

/// A piano indoors, birds on the porch, and nothing while you sleep.
#[test]
fn the_background_goes_by_where_you_are() {
    let cases: [(String, &[&str]); 7] = [
        ("wait 200".into(), &["piano"]),
        // Locked, whatever becomes of the password.
        (
            format!("{LOCK_UP}; key enter; wait 1500; {UNLOCK}"),
            &["piano", "nothing", "garden", "nothing", "piano"],
        ),
        (
            format!("{LOCK}; wait 3800; {UNLOCK}"),
            &["piano", "nothing", "piano"],
        ),
        (
            format!("{AT_THE_WINDOW}; click; wait 1500; click; wait 6000"),
            &["piano", "nothing", "piano"],
        ),
        (
            format!("{AT_THE_BUTTON}; click; wait 700; click; wait 6000"),
            &["piano", "nothing", "piano"],
        ),
        (BUDS.into(), &["piano", "nothing"]),
        // In your ears it is quiet on the porch as well, until you take them out.
        (
            format!("{BUDS}; {LOCK}; wait 200; {UNLOCK}; right-click; wait 200"),
            &["piano", "nothing", "piano"],
        ),
    ];
    each(&cases, |(steps, wanted)| {
        if let Some(heard) = in_the_background(steps, &[]) {
            assert_eq!(heard, *wanted, "{steps}");
        }
    });
    if let Some(heard) = in_the_background("wait 200", &["--no-sound"]) {
        assert_eq!(heard, [""; 0]);
    }
}

/// They are as you left them the next time, but only where a run may keep that.
#[test]
fn ear_buds_stay_in() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path().join("state");
    let kept = ["--state", state.to_str().unwrap()];
    let go = |steps: &str, wanted: &[&str]| {
        let heard = in_the_background(steps, &kept);
        assert!(heard.is_none_or(|heard| heard == wanted), "{steps}");
    };
    go(BUDS, &["piano", "nothing"]);
    go("wait 200", &[]);
    go(BUDS, &["piano"]);
    go("wait 200", &["piano"]);

    let desk = Desk::new();
    let (room, shot) = (desk.path("home"), desk.path("shot.png"));
    let set = [("XDG_STATE_HOME", tmp.path().join("yours"))];
    let steps = format!("wait 300; {BUDS}; screenshot {}", shot.display());
    if run_with(Some(&room), Some(&room), &set, &["--no-terminal"], &steps) {
        assert!(!tmp.path().join("yours").exists());
        assert!(!room.join(".local").exists());
    }
}

/// You see the buds in their case, or that they are gone, and its light.
#[test]
fn the_case_shows_whether_they_are_in() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "wait 200; scroll -1; scroll -1; wait 700; screenshot {}; right-click; wait 200; screenshot {}",
        shot("full.png").display(),
        shot("empty.png").display(),
    );
    if !run(tmp.path(), &["--no-terminal"], &steps) {
        return;
    }
    let [full, empty] = ["full.png", "empty.png"].map(|name| Picture::open(&shot(name)));
    let near = |r: u8, g: u8, b: u8, to: [u8; 3]| {
        [r, g, b].iter().zip(to).all(|(a, b)| a.abs_diff(b) < 12)
    };
    let green = |p: &Picture| p.held(|r, g, b| near(r, g, b, [0x8f, 0xd6, 0x94]));
    let amber = |p: &Picture| p.held(|r, g, b| near(r, g, b, [0xf4, 0xa0, 0x3c]));
    let shell = |p: &Picture| p.held(|r, g, b| near(r, g, b, [0xfb, 0xf0, 0xdc]));
    assert!(green(&full) > 0.0002 && green(&empty) == 0.0);
    assert!(amber(&empty) > 0.0002 && amber(&full) == 0.0);
    assert!(shell(&full) > shell(&empty) + 0.002);
}

/// The thermos out of your bag, and a cup from it.
const THERMOS: &str = "key tab; wait 700; key 0; wait 600";
const COFFEE: &str = "key tab; wait 700; key 0; wait 600; right-click; wait 2700";

/// The blue rim of the mug, by day.
fn is_rim(r: u8, g: u8, b: u8) -> bool {
    r.abs_diff(0x49) < 8 && g.abs_diff(0x5e) < 8 && b.abs_diff(0x76) < 8
}

/// How much of it there is at the bottom right.
fn mug(shot: &Path) -> f32 {
    Picture::open(shot).part((0.85, 0.6), (1.0, 1.0), is_rim)
}

/// It keeps you from nodding off until it wears off or you throw it out, and then you
/// may do nothing for as long as ever.
#[test]
fn coffee_keeps_you_awake() {
    const NOD: &str = "nod 11000; wait 1500";
    let cases = [
        ("5m", format!("{COFFEE}; {NOD}"), false),
        ("5m", format!("coffee 59; {NOD}"), false),
        ("5m", format!("coffee 60; {NOD}"), true),
        ("5m", format!("{COFFEE}; key c; wait 300; {NOD}"), true),
        // There is nothing to throw.
        ("5m", format!("key c; {NOD}"), true),
        ("1s", "coffee 1; wait 14500".into(), false),
        (
            "2s",
            "coffee 1; wait 5000; coffee 60; wait 9000".into(),
            false,
        ),
        (
            "2s",
            "coffee 1; wait 5000; coffee 60; wait 15500".into(),
            true,
        ),
    ];
    each(&cases, |(after, then, asleep)| {
        let tmp = tempfile::tempdir().unwrap();
        let shot = tmp.path().join("shot.png");
        let steps = format!("wait 300; {then}; screenshot {}", shot.display());
        let extra = ["--no-terminal", "--sleep-after", after];
        if run(tmp.path(), &extra, &steps) {
            assert_eq!(black(&shot) > 0.99, *asleep, "{after}: {then}");
        }
    });
}

/// Whatever locks empties the mug. Turning back at the door does not.
#[test]
fn a_lock_empties_the_mug() {
    let open = format!("type {WORD}; key enter; wait 2500");
    let cases = [
        (format!("{LOCK_UP}; {open}"), true),
        (format!("lock now; wait 3500; {open}"), true),
        (format!("lock slept; wait 3500; {open}"), true),
        (format!("{TO_SLEEP}; wait 2500; {open}"), true),
        (
            "look 1289 28; click; wait 500; key esc; wait 1500".into(),
            false,
        ),
    ];
    each(&cases, |(then, empty)| {
        let tmp = tempfile::tempdir().unwrap();
        let shot = |name: &str| tmp.path().join(name);
        let steps = format!(
            "wait 300; coffee 1; wait 500; screenshot {}; {then}; wait 500; screenshot {};
             nod 11000; wait 1500; screenshot {}",
            shot("before.png").display(),
            shot("after.png").display(),
            shot("later.png").display(),
        );
        let log = shot("told").display().to_string();
        let extra = [
            "--no-terminal",
            "--sleep-after",
            "5m",
            "--password-is",
            WORD,
            "--power-log",
            &log,
        ];
        if run_from(Some(tmp.path()), Some(tmp.path()), &extra, &steps) {
            assert!(mug(&shot("before.png")) > 0.0, "{then}: no mug");
            assert!(black(&shot("after.png")) < 0.3, "{then}: not back in");
            assert_eq!(mug(&shot("after.png")) == 0.0, *empty, "{then}");
            assert_eq!(black(&shot("later.png")) > 0.99, *empty, "{then}");
        }
    });
}

/// Nobody outside learns of it, whatever you left there.
#[test]
fn coffee_is_nobodys_business_outside() {
    for lock in [LOCK_UP, "lock now; wait 3500; key a; wait 1200"] {
        let shots = ["wait 100", "coffee 1"].map(|before| {
            let tmp = tempfile::tempdir().unwrap();
            let shot = tmp.path().join("shot.png");
            let steps = format!(
                "wait 300; {before}; wait 400; {lock}; wait 800; screenshot {}",
                shot.display()
            );
            let log = tmp.path().join("told").display().to_string();
            let extra = ["--no-terminal", "--password-is", WORD, "--power-log", &log];
            run_from(Some(tmp.path()), Some(tmp.path()), &extra, &steps)
                .then(|| Picture::open(&shot).0)
        });
        assert!(shots[0] == shots[1], "{lock}");
    }
}

/// The mug is there while you walk and while you type, but not where it would be in
/// the way.
#[test]
fn the_mug_keeps_out_of_the_way() {
    let cases = [
        ("wait 600", true),
        // Beside a smaller window there is room.
        ("look -90 0; click; wait 900", false),
        (
            "display 1 800x500; wait 900; look -90 0; click; wait 900",
            true,
        ),
        ("look -90 0; key e; wait 900", true),
        ("key tab; wait 900", false),
        ("key tab; wait 900; key tab; wait 900", true),
        ("look -90 0; key f; wait 1500", false),
        (
            "look -90 0; key f; wait 1500; key right-ctrl; wait 1200",
            true,
        ),
        ("coffee 60; wait 700", false),
    ];
    each(&cases, |(then, there)| {
        let tmp = tempfile::tempdir().unwrap();
        let shot = tmp.path().join("shot.png");
        let steps = format!(
            "windows 1; wait 300; coffee 1; {then}; screenshot {}",
            shot.display()
        );
        if with_little_app(tmp.path(), false, &steps).is_some() {
            assert_eq!(mug(&shot) > 0.0, *there, "{then}");
        }
    });
}

/// Like all that you hold.
#[test]
fn the_mug_is_on_no_photo() {
    let steps = format!(
        "{TAKE_CAMERA}; coffee 1; wait 500; screenshot TMP/walking.png; {RAISE};
         screenshot TMP/finder.png; click; wait 1500; {RAISE}; {TO_CABINET}; {KEEPSAKE};
         click; wait 1500"
    );
    let Some((tmp, _)) = with_lens(&steps) else {
        return;
    };
    let files = files_in(&tmp, "home");
    let [photo] = &files[..] else {
        panic!("{files:?}");
    };
    assert!(mug(&tmp.path().join("walking.png")) > 0.0);
    assert_eq!(mug(&tmp.path().join("finder.png")), 0.0);
    assert_eq!(mug(photo), 0.0);
}

/// You hear it pour, and it flies out like anything else. Where you never nod off it
/// stays in the thermos.
#[test]
fn coffee_is_poured_and_thrown_out() {
    let poured = format!("{COFFEE}; key c; wait 400; key c; wait 400");
    let cases: [(&[&str], String, &str); 5] = [
        (
            &["--sleep-after", "5m"],
            poured.clone(),
            "bag-open pour throw",
        ),
        (
            &["--sleep-after", "5m", "--yells", "100"],
            poured.clone(),
            "bag-open pour hit",
        ),
        // Topped up.
        (
            &["--sleep-after", "5m"],
            format!("{COFFEE}; right-click; wait 2700"),
            "bag-open pour pour",
        ),
        // You turned to something else before it ran.
        (
            &["--sleep-after", "5m"],
            format!("{THERMOS}; right-click; scroll 1; wait 1000"),
            "bag-open",
        ),
        (&["--sleep-after", "never"], poured, "bag-open"),
    ];
    each(&cases, |(extra, steps, wanted)| {
        if let Some(heard) = listen_with(extra, &format!("wait 200; {steps}")) {
            assert_eq!(heard.names().join(" "), *wanted, "{extra:?}: {steps}");
        }
    });
}

/// Asleep nobody hears how long a password is, nor what goes on around you.
#[test]
fn sleep_sounds_the_same_to_everyone() {
    let all = [
        "",
        "type a; wait 100",
        "type correct horse; key backspace; wait 100",
    ];
    each(&all, |typed| {
        let steps = format!("key space 100; {LOCK}; {typed}; {NEWS}; messages 1; wait 3800");
        if let Some(heard) = listen(&steps) {
            let names = heard.names();
            // On a busy machine you land first.
            let out = names.iter().position(|name| *name == "hush").unwrap();
            assert_eq!(
                names[out..],
                ["hush", "into-bed", "snore", "snore"],
                "{typed}"
            );
        }
    });
}

#[test]
fn headless_runs_need_a_log_to_say_what_they_sound_like() {
    let output = Command::new(env!("CARGO_BIN_EXE_defenestrate"))
        .args(["--sound-log", "/nowhere"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("--headless"), "{error}");
}

/// Another display besides the usual one. A window fills it.
const MONITOR: [&str; 4] = ["--display", DISPLAY, "--display", "656x416"];

/// From the entrance of the home room, at its monitor on the desk with a new
/// window in your hands.
const AT_THE_DESK: &str = "wait 200; look -640 45; key t; windows 1; wait 900";

/// The part of the picture right in front of you.
fn ahead(picture: &Picture, matches: impl Fn(u8, u8, u8) -> bool) -> f32 {
    picture.part((0.47, 0.46), (0.53, 0.54), matches)
}

fn is_grass(r: u8, g: u8, b: u8) -> bool {
    r.abs_diff(0x86) < 6 && g.abs_diff(0xbe) < 6 && b.abs_diff(0x74) < 6
}

/// The home of a little app that starts on the monitor.
fn little_app_at_desk(tmp: &Path, stubborn: bool, steps: &str) -> Option<Vec<String>> {
    let extra = [&["--no-terminal"][..], &MONITOR].concat();
    little_app_with(tmp, Some("room"), stubborn, &extra, steps)
}

/// There is a monitor for each display but the first, which shows the lawn as
/// that does. They come and go with it.
#[test]
fn a_monitor_for_every_other_display() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "wait 200; look -640 45; wait 200; screenshot {}; plug 1920x1080@1.5; wait 100;
         screenshot {}; screenshot 2 {}; unplug 2; wait 100; screenshot {}",
        shot("none.png").display(),
        shot("one.png").display(),
        shot("display.png").display(),
        shot("gone.png").display(),
    );
    let home = Some(tmp.path());
    if !run_from(home, home, &["--no-terminal"], &steps) {
        return;
    }
    let grass = |name| ahead(&Picture::open(&shot(name)), is_grass);
    assert_eq!(grass("none.png"), 0.0);
    assert!(grass("one.png") > 0.2, "{}", grass("one.png"));
    assert_eq!(grass("gone.png"), 0.0);
    let (display, size) = Picture::sized(&shot("display.png"));
    assert_eq!(size, (1920, 1080));
    assert!(display.share(is_grass) > 0.3);
}

/// A window fills its display. Seated at the monitor, it is as sharp as on a wall.
/// Getting up leaves you where you were, and the window on the screen.
#[test]
fn a_monitor_is_pixel_for_pixel() {
    let red = "foot --config=/dev/null --override=colors-dark.background=ff0000";
    each(
        &[
            ("656x416", (656, 416)),
            ("720x450@1.5", (720, 450)),
            // Not a whole number of the app's pixels, so there is a little more
            // to the window than the display shows.
            ("700x431@1.5", (701, 432)),
            // Larger than your view, so you see less of it than there is.
            ("1312x832", (741, 470)),
        ],
        |(display, seen)| {
            let tmp = tempfile::tempdir().unwrap();
            let shot = |name: &str| tmp.path().join(name);
            let steps = format!(
                "{AT_THE_DESK}; key e; wait 900; screenshot {}; click; wait 900; screenshot {};
                 screenshot 2 {}; key right-ctrl; wait 1800; screenshot {}",
                shot("before.png").display(),
                shot("seated.png").display(),
                shot("display.png").display(),
                shot("back.png").display(),
            );
            let mut extra = vec!["--no-terminal", "--terminal", red];
            extra.extend(["--display", DISPLAY, "--display", display]);
            if !run_from(Some(tmp.path()), Some(tmp.path()), &extra, &steps) {
                return;
            }
            let before = Picture::open(&shot("before.png"));
            assert!(ahead(&before, is_red) > 0.5, "{display}");
            assert_eq!(before.held(is_red), 0.0, "not in your hands any more");
            let seated = Picture::open(&shot("seated.png"));
            assert_eq!(seated.red_extent(), *seen, "{display}");
            assert!(same(&shot("before.png"), &shot("back.png")), "{display}");
            // All of it but the line around it and the mouse. Terminals have things
            // to say in the upper half.
            let (shown, (w, h)) = Picture::sized(&shot("display.png"));
            assert!(display.starts_with(&format!("{w}x{h}")), "{w} by {h}");
            let lower = h - h / 2;
            let from = (h / 2 * w * 4) as usize;
            let rest = Picture(shown.0[from..].to_vec()).share(|r, g, b| !is_red(r, g, b));
            let rest = rest * (w * lower) as f32;
            let line = (3 * (w + 2 * lower)) as f32;
            assert!(
                (line - 40.0..line + 600.0).contains(&rest),
                "{rest} not {line}"
            );
        },
    );
}

/// Seated, menus and dialogs are as large and as sharp as the window, and take
/// clicks. The display shows them too.
#[test]
fn menus_and_dialogs_open_on_a_monitor() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "{AT_THE_DESK}; key e; wait 900; click; wait 900; click; menus 1; screenshot {}; screenshot 2 {};
         look 100 60; click; menus 0; look -60 -60;
         type d; windows 2; wait 500; screenshot {}; screenshot 2 {}; type a;
         look 220 0; click; wait 300; type b; wait 200; screenshot {}",
        shot("menu.png").display(),
        shot("menu-2.png").display(),
        shot("dialog.png").display(),
        shot("dialog-2.png").display(),
        shot("beside.png").display(),
    );
    let Some(log) = little_app_at_desk(tmp.path(), false, &steps) else {
        return;
    };
    let menu = Picture::open(&shot("menu.png")).share(is_green) * SCREEN;
    assert!(
        (29_800.0..=30_000.0).contains(&menu),
        "{menu} pixels of menu"
    );
    for name in ["dialog.png", "beside.png"] {
        let dialog = Picture::open(&shot(name)).red() * SCREEN;
        assert!((59_500.0..=60_001.0).contains(&dialog), "{dialog} pixels");
    }
    let there = |name: &str| Picture::sized(&shot(name)).0;
    let all = (WINDOW_SIZE.0 * WINDOW_SIZE.1) as f32;
    let menu = there("menu-2.png").share(is_green) * all;
    assert!((29_600.0..=30_000.0).contains(&menu), "{menu} there");
    let dialog = there("dialog-2.png").red() * all;
    assert!((59_300.0..=60_001.0).contains(&dialog), "{dialog} there");
    assert!(log.iter().any(|l| l == "click on Some(Menu)"), "{log:?}");
    let keys: Vec<_> = log.iter().filter(|l| l.starts_with("key")).collect();
    assert_eq!(
        keys,
        [
            "key 32 on Some(Window)",
            "key 30 on Some(Dialog)",
            "key 48 on Some(Window)",
        ]
    );
}

/// Thrown out, a window that has a question stays on the monitor, with that in
/// front. Without one there is the lawn again, also if you sit there.
#[test]
fn a_window_leaves_a_monitor_if_it_will() {
    each(&[true, false], |stubborn| {
        let tmp = tempfile::tempdir().unwrap();
        let shot = tmp.path().join("shot.png");
        let then = if *stubborn {
            "windows 2; wait 2000"
        } else {
            "windows 0; wait 2500"
        };
        let steps = format!(
            "{AT_THE_DESK}; key e; wait 900; key q; {then}; screenshot {}",
            shot.display()
        );
        if little_app_at_desk(tmp.path(), *stubborn, &steps).is_none() {
            return;
        }
        let picture = Picture::open(&shot);
        assert_eq!(picture.share(is_red) > 0.0, *stubborn);
        assert_eq!(picture.share(is_blue) > 0.0, *stubborn);
        assert_eq!(ahead(&picture, is_grass) > 0.3, !stubborn);
        assert_eq!(picture.held(is_blue), 0.0);
    });
}

/// Locked while you sit there, you come back still seated.
#[test]
fn locks_while_you_sit_at_a_monitor() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "{AT_THE_DESK}; key e; wait 900; click; wait 900; screenshot {}; {LOCK}; wait 500;
         {UNLOCK}; wait 1500; screenshot {}; type b; wait 200",
        shot("before.png").display(),
        shot("back.png").display(),
    );
    let Some(log) = little_app_at_desk(tmp.path(), false, &steps) else {
        return;
    };
    assert!(same(&shot("before.png"), &shot("back.png")));
    let keys: Vec<_> = log.iter().filter(|l| l.starts_with("key")).collect();
    assert_eq!(keys.last().unwrap(), &"key 48 on Some(Window)");
}

/// A second window swaps places with the first. It may still be a card, whose
/// app then comes up on the screen. E takes a window off again.
#[test]
fn windows_swap_places_on_a_monitor() {
    let desk = Desk::new();
    desk.install_little_app("2");
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "{AT_THE_DESK}; key e; wait 900; {ROLODEX}; key enter; wait 1200; key e; wait 700;
         screenshot {}; windows 2; wait 1500; screenshot {}; key e; wait 700; screenshot {};
         key e; wait 700; key e; wait 700; screenshot {}",
        shot("card.png"),
        shot("little.png"),
        shot("swapped.png"),
        shot("both.png"),
    );
    let home = desk.path("room");
    let red = "foot --config=/dev/null --override=colors-dark.background=ff0000";
    let ran = run_with(
        Some(&home),
        Some(&home),
        &[
            ("XDG_DATA_HOME", desk.path("share")),
            ("XDG_DATA_DIRS", home.clone()),
        ],
        &[&["--no-terminal", "--terminal", red][..], &MONITOR].concat(),
        &steps,
    );
    if !ran {
        return;
    }
    let card = desk.picture("card.png");
    assert!(card.held(is_red) > 0.05, "the first is in your hands");
    assert_eq!(ahead(&card, is_red) + ahead(&card, is_blue), 0.0);
    let little = desk.picture("little.png");
    assert!(little.held(is_red) > 0.05 && ahead(&little, is_blue) > 0.5);
    let swapped = desk.picture("swapped.png");
    assert!(swapped.held(is_blue) > 0.05 && ahead(&swapped, is_red) > 0.5);
    let both = desk.picture("both.png");
    assert!(both.held(is_blue) > 0.05 || both.held(is_red) > 0.05);
}

/// The window on a monitor stays there while you are elsewhere. A message
/// from its app takes you behind the chair, or brings you the window.
#[test]
fn a_message_leads_to_a_monitor() {
    let (go, fetch) = ("key enter; key enter", "key enter; key down; key enter");
    each(&[(go, true), (fetch, false)], |(choose, goes)| {
        let tmp = tempfile::tempdir().unwrap();
        let other = tmp.path().join("a");
        fs::create_dir(&other).unwrap();
        let app = std::thread::spawn({
            let tmp = tmp.path().to_owned();
            move || {
                let app = Notifier::new(&tmp)?;
                let hints = [("desktop-entry", "foot".into())];
                app.notify(0, ("Done", ""), &[], &hints, -1);
                Some(())
            }
        });
        let shot = |name: &str| tmp.path().join(name);
        let then = if *goes { "click; wait 900" } else { "wait 100" };
        let steps = format!(
            "{AT_THE_DESK}; key e; wait 700; messages 1; look 502 -28; click; room {}; windows 0;
             key r; wait 700; {choose}; wait 100; room {}; windows 1; wait 1200; screenshot {};
             {then}; screenshot {}",
            other.display(),
            if *goes { tmp.path() } else { &other }.display(),
            shot("there.png").display(),
            shot("then.png").display(),
        );
        let terminal = notifier::terminal(tmp.path());
        let mut extra = vec!["--bus", "own", "--no-terminal", "--terminal", &terminal];
        extra.extend(MONITOR);
        if !run_from(Some(tmp.path()), Some(tmp.path()), &extra, &steps) {
            return;
        }
        app.join().unwrap().expect("the program ended too early");
        let there = Picture::open(&shot("there.png"));
        assert_eq!(ahead(&there, is_red) > 0.5, *goes);
        assert_eq!(there.held(is_red) > 0.2, !goes);
        if *goes {
            let (w, h) = Picture::open(&shot("then.png")).red_extent();
            assert_eq!((w, h), WINDOW_SIZE, "a click sits you down");
        }
    });
}

/// It goes on there while you are in another room.
#[test]
fn a_display_is_live_from_other_rooms() {
    let tmp = tempfile::tempdir().unwrap();
    let other = tmp.path().join("a");
    fs::create_dir(&other).unwrap();
    // Red and green in turn.
    let script = "while :; do for c in 1 2; do
        printf '\\033]11;#%s\\007' $(test $c = 1 && echo ff0000 || echo 00ff00); sleep 0.3
        done; done";
    let program = tmp.path().join("blink");
    fs::write(&program, script).unwrap();
    let shots: Vec<_> = (0..12)
        .map(|i| tmp.path().join(format!("{i}.png")))
        .collect();
    let watch: String = (shots.iter())
        .map(|shot| format!("; wait 170; screenshot 2 {}", shot.display()))
        .collect();
    let steps = format!(
        "{AT_THE_DESK}; key e; wait 700; look 502 -28; click; room {}; windows 0; wait 300{watch}",
        other.display()
    );
    let terminal = format!("foot --config=/dev/null sh {}", program.display());
    let extra = [&["--no-terminal", "--terminal", &terminal][..], &MONITOR].concat();
    if !run_from(Some(tmp.path()), Some(tmp.path()), &extra, &steps) {
        return;
    }
    let seen = |colour: fn(u8, u8, u8) -> bool| {
        let shares = shots
            .iter()
            .map(|shot| Picture::sized(shot).0.share(colour));
        shares.filter(|share| *share > 0.9).count()
    };
    assert!(seen(is_red) > 0 && seen(is_green) > 0);
}

/// Its window comes with you if you unplug it, even while you type, and has its
/// usual size again. It follows a display that changes, a little later.
#[test]
fn an_unplugged_display_leaves_its_window_in_the_bag() {
    let tmp = tempfile::tempdir().unwrap();
    let sizes = tmp.path().join("sizes");
    let script = format!("export LITTLE_APP_SIZES='{}'", sizes.display());
    fs::write(tmp.path().join("set"), script).unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "{AT_THE_DESK}; key e; wait 700; click; wait 900; type a; display 2 1000x500@2; wait 1200;
         screenshot 2 {}; unplug 2; wait 100; type b; wait 1800; screenshot {}; windows 1;
         key e; wait 900; screenshot {}",
        shot("changed.png").display(),
        shot("gone.png").display(),
        shot("held.png").display(),
    );
    let extra = [
        "--no-terminal",
        "--display",
        DISPLAY,
        "--display",
        "600x400",
    ];
    let Some(log) = little_app_with(tmp.path(), Some("room"), false, &extra, &steps) else {
        return;
    };
    let (changed, size) = Picture::sized(&shot("changed.png"));
    assert_eq!(size, (1000, 500));
    assert!(changed.share(is_blue) > 0.9);
    let gone = Picture::open(&shot("gone.png"));
    assert_eq!(
        gone.held(is_blue) + ahead(&gone, is_blue) + ahead(&gone, is_grass),
        0.0
    );
    assert!(Picture::open(&shot("held.png")).held(is_blue) > 0.05);
    let keys = log.iter().filter(|l| l.starts_with("key")).count();
    assert_eq!(keys, 1, "{log:?}");
    let sizes = fs::read_to_string(&sizes).unwrap();
    let mut sizes: Vec<_> = sizes.lines().collect();
    sizes.dedup();
    let usual = format!("{}x{}", WINDOW_SIZE.0, WINDOW_SIZE.1);
    assert_eq!(sizes, [&usual, "600x400", "500x250", &usual]);
}

/// Locked, the other displays show nothing from the first picture on, and nobody
/// can tell what is on them. That one of them went you hear once you are back.
#[test]
fn a_locked_display_gives_nothing_away() {
    let shoot = |home: &Path, hang: bool, unplug: bool| {
        let steps = format!(
            "{AT_THE_DESK}; {}; {LOCK}; screenshot 2 {}; wait 700; screenshot 2 {}; {};
             wait 700; screenshot {}; {UNLOCK}; screenshot {}",
            if hang {
                "key e; wait 700; click; wait 900"
            } else {
                "wait 100"
            },
            home.join("first.png").display(),
            home.join("later.png").display(),
            if unplug { "unplug 2" } else { "wait 1" },
            home.join("porch.png").display(),
            home.join("back.png").display(),
        );
        let red = "foot --config=/dev/null --override=colors-dark.background=ff0000";
        let extra = [&["--no-terminal", "--terminal", red][..], &MONITOR].concat();
        run_from(Some(home), Some(home), &extra, &steps)
    };
    let homes = [0; 3].map(|_| tempfile::tempdir().unwrap());
    let ran = std::thread::scope(|scope| {
        let ways = [(true, true), (true, false), (false, false)];
        let runs: Vec<_> = (homes.iter().zip(ways))
            .map(|(home, (hang, unplug))| scope.spawn(move || shoot(home.path(), hang, unplug)))
            .collect();
        runs.into_iter().all(|run| run.join().unwrap())
    });
    if !ran {
        return;
    }
    let picture = |home: usize, name: &str| Picture::sized(&homes[home].path().join(name)).0.0;
    let dark = picture(0, "first.png");
    assert!(dark.chunks(4).all(|p| p == &dark[..4]), "one colour");
    for home in 0..3 {
        assert!(picture(home, "first.png") == dark && picture(home, "later.png") == dark);
        assert!(picture(home, "porch.png") == picture(0, "porch.png"));
    }
    assert!(picture(0, "back.png") != picture(1, "back.png"));
}

/// From the entrance of your home, take one off the dresser and look at the door.
const TAKE_CAMERA: &str = "wait 200; look -492 60; wait 100; click; wait 600; look 354 -45";
const TAKE_CAMCORDER: &str = "wait 200; look -471 57; wait 100; click; wait 600; look 333 -42";
/// Raise it, or lower it.
const RAISE: &str = "right-click; wait 600";
/// From that door: to the cabinet, to the window, and what came last in hand.
const TO_CABINET: &str = "look 284 5; wait 100";
const TO_WINDOW: &str = "look 324 -25; wait 100";
const KEEPSAKE: &str = "scroll 1; wait 700";

/// Run these steps at home, as `at_home` does, and say what is in the cache
/// directory too.
fn with_lens(steps: &str) -> Option<(tempfile::TempDir, usize)> {
    with_lens_and(&[], steps)
}

fn with_lens_and(extra: &[&str], steps: &str) -> Option<(tempfile::TempDir, usize)> {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let cache = tmp.path().join("cache");
    fs::create_dir_all(home.join("far")).unwrap();
    let steps = steps
        .replace("HOME", home.to_str().unwrap())
        .replace("TMP", tmp.path().to_str().unwrap());
    let log = tmp.path().join("log");
    let usual = ["--no-terminal", "--sound-log", log.to_str().unwrap()];
    let extra = [&usual[..], extra].concat();
    let set = [("XDG_CACHE_HOME", cache.clone())];
    run_with(Some(&home), Some(&home), &set, &extra, &steps).then(|| {
        let ours = fs::read_dir(cache.join("defenestrate"));
        (tmp, ours.map_or(0, |dir| dir.count()))
    })
}

/// All files in a directory of that home.
fn files_in(tmp: &tempfile::TempDir, dir: &str) -> Vec<std::path::PathBuf> {
    let entries = fs::read_dir(tmp.path().join(dir)).unwrap();
    let paths = entries.map(|entry| entry.unwrap().path());
    paths.filter(|path| path.is_file()).collect()
}

/// It is what you saw, without the marks of the finder, and nowhere on disk
/// until you drop it into a cabinet.
#[test]
fn a_photo_is_saved_in_a_cabinet() {
    let shoot = format!("{TAKE_CAMERA}; {RAISE}; screenshot TMP/finder.png; click; wait 1500");
    let steps = format!("{shoot}; {RAISE}; {TO_CABINET}; {KEEPSAKE}; click; wait 1500");
    let Some((tmp, _)) = with_lens(&steps) else {
        return;
    };
    let files = files_in(&tmp, "home");
    let [photo] = &files[..] else {
        panic!("{files:?}");
    };
    let name = photo.file_name().unwrap().to_str().unwrap();
    assert!(
        name.starts_with("Photo 2") && name.ends_with(".png"),
        "{name}"
    );
    let (photo, finder) = (
        Picture::open(photo),
        Picture::open(&tmp.path().join("finder.png")),
    );
    let rubber = |r, g, b| (r, g, b) == (0x10, 0x0d, 0x0b);
    assert!(finder.share(rubber) > 0.05);
    assert_eq!(photo.share(rubber), 0.0);
    // Between the ring and the corners there is nothing in the finder.
    let part = |p: &Picture| {
        let rows = (110..180).flat_map(|y| (y * 800 + 150) * 4..(y * 800 + 650) * 4);
        rows.map(|i| p.0[i]).collect::<Vec<_>>()
    };
    assert!(part(&photo) == part(&finder), "another picture");
    let log = fs::read_to_string(tmp.path().join("log")).unwrap();
    assert!(log.contains("shutter"), "{log}");

    let (tmp, _) = with_lens(&shoot).unwrap();
    assert!(files_in(&tmp, "home").is_empty());
}

/// Out of the window it is gone, and you do not climb after it.
#[test]
fn a_photo_can_be_thrown_out() {
    let shoot = format!("{TAKE_CAMERA}; {RAISE}; click; wait 1500; {RAISE}");
    let steps = format!(
        "{shoot}; {TO_WINDOW}; {KEEPSAKE}; screenshot TMP/before.png; click; wait 1500;
         screenshot TMP/after.png; look -40 30; {KEEPSAKE}; click; wait 1000"
    );
    let Some((tmp, _)) = with_lens(&steps) else {
        return;
    };
    let paper = |r, g, b| (r, g, b) == (0xfd, 0xf8, 0xec);
    let held = |name| Picture::open(&tmp.path().join(name)).held(paper);
    assert!(held("before.png") > 0.02);
    assert!(held("after.png") < 0.01);
    assert!(files_in(&tmp, "home").is_empty());
}

/// Whether there is an ffmpeg to film with. The sandbox must have one.
fn can_film() -> bool {
    let there = ["ffmpeg", "ffprobe"].iter().all(|name| {
        let run = Command::new(name).arg("-version").output();
        run.is_ok()
    });
    let must = env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_some();
    assert!(there || !must, "no ffmpeg");
    there
}

/// Its pictures, as small as this and grey.
fn frames(tape: &Path) -> Vec<Vec<u8>> {
    seen_in(tape, "scale=80:50", 80 * 50)
}

/// The same through this filter, which leaves so many pixels.
fn seen_in(tape: &Path, filter: &str, pixels: usize) -> Vec<Vec<u8>> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(tape)
        .args(["-vf", filter, "-pix_fmt", "gray", "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    output.stdout.chunks(pixels).map(<[u8]>::to_vec).collect()
}

/// How different two of those are, from 0 to 255.
fn apart(a: &[u8], b: &[u8]) -> f32 {
    let all = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f32);
    all.sum::<f32>() / a.len() as f32
}

/// It goes on while you lower the camcorder and walk into another room. There it
/// can be saved, and has nothing but the video in the end.
#[test]
fn a_tape_is_saved_in_a_cabinet() {
    if !can_film() {
        return;
    }
    let steps = format!(
        "{TAKE_CAMCORDER}; {RAISE}; click; wait 1000; {RAISE}; click; room HOME/far;
         {RAISE}; click; wait 1500; {RAISE}; look 219 43; wait 100; {KEEPSAKE}; click;
         wait 1500"
    );
    let Some((tmp, cached)) = with_lens(&steps) else {
        return;
    };
    assert_eq!(cached, 0);
    assert!(files_in(&tmp, "home").is_empty());
    let files = files_in(&tmp, "home/far");
    let [tape] = &files[..] else {
        panic!("{files:?}");
    };
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-of", "csv=p=0", "-show_entries"])
        .arg("stream=codec_name,width,height")
        .arg(tape)
        .output()
        .unwrap();
    let streams = String::from_utf8(output.stdout).unwrap();
    assert_eq!(streams.trim(), "h264,800,500\naac");

    let log = fs::read_to_string(tmp.path().join("log")).unwrap();
    let at = |name: &str| {
        let line = log.lines().find(|line| line.contains(name)).unwrap();
        line.split(' ').next().unwrap().parse::<f32>().unwrap()
    };
    let frames = frames(tape);
    let (ran, length) = (
        at("tape-stop") - at("tape-start"),
        frames.len() as f32 / 30.0,
    );
    assert!((ran - length).abs() < 0.25, "{length} s of {ran} s");
    // Two rooms.
    assert!(apart(&frames[0], &frames[frames.len() - 1]) > 10.0);
}

/// Nothing of the porch is on it, however soon you lock, and it does not go on
/// once you are back.
#[test]
fn a_tape_stops_when_you_lock() {
    if !can_film() {
        return;
    }
    let steps = format!(
        "{TAKE_CAMCORDER}; {RAISE}; click; wait 1000; {LOCK}; wait 1500; {UNLOCK};
         {TO_CABINET}; {KEEPSAKE}; click; wait 1500"
    );
    let Some((tmp, _)) = with_lens(&steps) else {
        return;
    };
    let files = files_in(&tmp, "home");
    let [tape] = &files[..] else {
        panic!("{files:?}");
    };
    let frames = frames(tape);
    assert!((25..50).contains(&frames.len()), "{} frames", frames.len());
    for (n, frame) in frames.iter().enumerate() {
        let apart = apart(&frames[0], frame);
        assert!(apart < 3.0, "picture {n} is {apart} off");
    }
}

/// It stops when you put the camcorder back, too, and is yours to keep.
#[test]
fn a_tape_stops_when_you_put_the_camcorder_back() {
    if !can_film() {
        return;
    }
    let steps = format!(
        "{TAKE_CAMCORDER}; {RAISE}; click; wait 700; {RAISE}; look -333 42; click; wait 1500;
         look 617 -37; scroll -1; wait 700; click; wait 1500"
    );
    let Some((tmp, _)) = with_lens(&steps) else {
        return;
    };
    assert_eq!(files_in(&tmp, "home").len(), 1);
    let log = fs::read_to_string(tmp.path().join("log")).unwrap();
    let count = |name: &str| log.lines().filter(|line| line.contains(name)).count();
    assert_eq!((count("tape-start"), count("tape-stop")), (1, 1), "{log}");
}

/// If you leave with a tape running, there is nothing left of it.
#[test]
fn an_unsaved_tape_is_gone() {
    if !can_film() {
        return;
    }
    let film = format!("{TAKE_CAMCORDER}; {RAISE}; click; wait 700");
    for steps in [film.clone(), format!("{film}; click; wait 1000")] {
        let Some((tmp, cached)) = with_lens(&steps) else {
            return;
        };
        assert_eq!(cached, 0);
        assert!(files_in(&tmp, "home").is_empty());
    }
}

/// An app with a white window, and what is left of that in lamplight.
const WHITE: &str = "foot --config=/dev/null --override=colors-dark.background=ffffff";
const NIGHT: [&str; 2] = ["--time", "2026-12-31 22:00"];
/// From where you come into a room, to the end of the cord.
const TO_CORD: &str = "look 43 -54; wait 100";

fn is_white(r: u8, g: u8, b: u8) -> bool {
    r > 250 && g > 250 && b > 250
}

fn is_warm_white(r: u8, g: u8, b: u8) -> bool {
    r > 250 && g.abs_diff(206) < 4 && b.abs_diff(166) < 4
}

/// The lamps light apps too, until you pull the cord. That is kept.
#[test]
fn lamplight_falls_on_apps_by_night() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path().join("state");
    let look = |name: &str, first: &str, extra: &[&str]| {
        let shot = tmp.path().join(name);
        let room = tmp.path().join("room");
        fs::create_dir_all(&room).unwrap();
        let steps = format!(
            "windows 1; wait 300; {first} look -90 0; click; wait 600; screenshot {}",
            shot.display()
        );
        let mut args = vec!["--terminal", WHITE, "--state", state.to_str().unwrap()];
        args.extend(extra);
        run(&room, &args, &steps).then(|| {
            let picture = Picture::open(&shot);
            [picture.share(is_white), picture.share(is_warm_white)]
        })
    };
    let cord = format!("{TO_CORD}; click; look -43 54;");
    let never = [&NIGHT[..], &["--night", "never"]].concat();
    let soon = [&NIGHT[..], &["--night", "20:00-21:30"]].concat();
    // One after another, as the cord stays as it was.
    for (name, first, extra, warm) in [
        ("day.png", "", &[][..], false),
        ("night.png", "", &NIGHT[..], true),
        ("never.png", "", &never[..], false),
        ("over.png", "", &soon[..], false),
        ("pulled.png", cord.as_str(), &NIGHT[..], false),
        ("kept.png", "", &NIGHT[..], false),
        ("again.png", cord.as_str(), &NIGHT[..], true),
    ] {
        let Some([white, lit]) = look(name, first, extra) else {
            return;
        };
        let (most, none) = if warm { (lit, white) } else { (white, lit) };
        assert!(
            most > 0.6 && none < 0.01,
            "{name}: {white} white, {lit} warm"
        );
    }
}

/// Dusk comes a minute at a time, and by day only the time shows.
#[test]
fn the_room_and_the_sky_follow_the_clock() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let mut steps = "wait 300; look 324 -25; wait 3000".to_owned();
    for time in ["17:59", "18:00", "18:30", "19:00", "23:00"] {
        let name = shot(&format!("{}.png", time.replace(':', "")));
        steps += &format!("; time {time}; screenshot {}", name.display());
    }
    if !run(tmp.path(), &["--no-terminal"], &steps) {
        return;
    }
    let sky = |name: &str| {
        let picture = Picture::open(&shot(name));
        let day = picture.share(|r, _, b| b > 200 && b > r.saturating_add(60));
        let night = picture.share(|r, _, b| b < 60 && b > r.saturating_add(20));
        (day > 0.002, night > 0.002)
    };
    assert_eq!(sky("1759.png"), (true, false));
    assert_eq!(sky("1900.png"), (false, true));
    // Above the beeper, only the hands of the clock on the wall.
    let same = |a: &str, b: &str| {
        let changed = differs(&shot(a), &shot(b), 60..420);
        changed.is_none_or(|[left, top, right, bottom]| right - left < 25 && bottom - top < 25)
    };
    assert!(same("1759.png", "1800.png"));
    assert!(!same("1800.png", "1830.png") && !same("1830.png", "1900.png"));
    assert!(same("1900.png", "2300.png"));
}

/// Another display is as warm as its monitor, and its lawn as dark as outside.
#[test]
fn night_falls_on_every_display() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "wait 300; screenshot 2 {}; time 22:00; wait 200; screenshot 2 {}",
        shot("day.png").display(),
        shot("night.png").display()
    );
    let extra = [
        "--no-terminal",
        "--display",
        DISPLAY,
        "--display",
        "640x400",
    ];
    if !run_from(Some(tmp.path()), Some(tmp.path()), &extra, &steps) {
        return;
    }
    let bright = |name: &str| {
        let (picture, _) = Picture::sized(&shot(name));
        picture.share(|_, g, _| g > 150)
    };
    assert!(bright("day.png") > 0.6 && bright("night.png") < 0.05);
}

/// Out there it is always evening, and a passer-by does not learn that you are
/// lit.
#[test]
fn the_porch_is_the_same_by_day_and_night() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "wait 300; {LOCK_UP}; wait 1500; screenshot {}; time 22:00; key a; wait 100;
         key backspace; wait 1000; screenshot {}",
        shot("day.png").display(),
        shot("night.png").display()
    );
    let home = Some(tmp.path());
    if run_from(home, home, &["--no-terminal"], &steps) {
        assert_eq!(differs(&shot("day.png"), &shot("night.png"), 0..500), None);
    }
}

/// Lamplight that is in a photo already does not fall on it again: in your hand it
/// looks the same by night as by day.
#[test]
fn a_photo_is_not_lit_twice() {
    let steps = format!(
        "time 22:00; {TAKE_CAMERA}; {RAISE}; click; wait 1500; {RAISE}; {KEEPSAKE}; wait 4000;
         screenshot TMP/night.png; time 12:00; wait 200; screenshot TMP/day.png"
    );
    let Some((tmp, _)) = with_lens(&steps) else {
        return;
    };
    let seen = |name: &str, x: std::ops::Range<usize>| {
        let picture = Picture::open(&tmp.path().join(name));
        let rows = (400..440).flat_map(|y| (y * 800 + x.start) * 4..(y * 800 + x.end) * 4);
        rows.map(|i| picture.0[i]).collect::<Vec<_>>()
    };
    // On the photo, and on the floor beside it.
    assert!(seen("night.png", 630..770) == seen("day.png", 630..770));
    assert!(seen("night.png", 100..200) != seen("day.png", 100..200));
}

/// Apps in there have an X server.
const X11: &[&str] = &["--x11", "own", "--no-terminal"];

/// Whether this machine can run apps that need X11.
fn has_x11() -> bool {
    let paths = env::var_os("PATH").unwrap_or_default();
    let found = env::split_paths(&paths).any(|dir| dir.join("xwayland-satellite").is_file());
    if !found {
        assert!(
            env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_none(),
            "there is no xwayland-satellite"
        );
        eprintln!("skipped: there is no xwayland-satellite");
    }
    found
}

impl Desk {
    /// What starts the little app that needs X11, which logs to this file.
    fn little_x11(&self, log: &str, set: &str) -> String {
        format!(
            "export LITTLE_X11_LOG='{}' {set}\nexec '{}' --exact --ignored little_x11_app",
            self.path(log).display(),
            env::current_exe().unwrap().display(),
        )
    }

    fn lines(&self, log: &str) -> Vec<String> {
        let log = fs::read_to_string(self.path(log)).unwrap();
        log.lines().map(str::to_owned).collect()
    }

    /// A command for `--terminal` that runs this script.
    fn terminal(&self, name: &str, script: &str) -> String {
        fs::write(self.path(name), format!("#!/bin/sh\n{script}\n")).unwrap();
        format!("sh {}", self.path(name).display())
    }
}

/// It goes where any other app would: on the wall if you start with it, to your
/// hands if you ask, on the tablet, and from a card. It draws at full sharpness.
#[test]
fn x11_apps_go_where_others_do() {
    if !has_x11() {
        return;
    }
    let cases = [
        ("first", "windows 1; wait 1000"),
        ("asked", "wait 200; key t; windows 1; wait 1200"),
        (
            "tablet",
            "wait 200; scroll 1; right-click; windows 1; wait 2500",
        ),
        (
            "card",
            "wait 200; scroll -1; scroll -1; scroll -1; wait 500; right-click; wait 600; key enter; windows 1; wait 2500",
        ),
    ];
    each(&cases, |(what, steps)| {
        let desk = Desk::new();
        let little = desk.little_x11("log", "");
        desk.install("Something", &little);
        let terminal = desk.terminal("terminal", &little);
        let shot = desk.path("shot.png");
        let steps = format!("{steps}; screenshot {}", shot.display());
        let none = ["--no-terminal"];
        let extra = [
            &["--x11", "own", "--terminal", &terminal][..],
            if *what == "first" { &[][..] } else { &none[..] },
        ]
        .concat();
        if !desk.run(&extra, &steps) {
            return;
        }
        let picture = Picture::open(&shot);
        assert_eq!(picture.corner(is_leather), 0.0, "{what}: in the bag");
        match *what {
            "first" => assert!(picture.share(is_blue) > 0.005 && picture.held(is_blue) == 0.0),
            "tablet" => {
                let blue = picture.share(is_blue) * SCREEN;
                let all = (WINDOW_SIZE.0 * WINDOW_SIZE.1) as f32;
                // Less the mouse pointer.
                assert!((all - 500.0..=all).contains(&blue), "{blue} of {all}");
            }
            _ => assert!(picture.held(is_blue) > 0.05, "{what}"),
        }
    });
}

/// From a terminal it drops into your bag, and the text says from which room, as
/// that terminal is its parent. The X server of the desktop outside never
/// reaches it, and without one of our own there is none.
#[test]
fn x11_apps_know_where_they_came_from() {
    if !has_x11() {
        return;
    }
    each(&["own", "none"], |which| {
        let desk = Desk::new();
        let told = desk.path("told");
        // It opens once you are in the other room, and there is a picture of that.
        let cue = desk.path("cue.png");
        // A shell that forgets its token, as in a terminal.
        let little = format!("unset XDG_ACTIVATION_TOKEN\n{}", desk.little_x11("log", ""));
        let script = desk.terminal("little", &little);
        let start = format!(
            "echo \"$DISPLAY $XAUTHORITY\" > '{}'; (until [ -e '{}' ]; do sleep 0.1; done; {script}) & exec foot --config=/dev/null",
            told.display(),
            cue.display()
        );
        let terminal = desk.terminal("terminal", &start);
        let shot = desk.path("shot.png");
        let comes = if *which == "own" {
            "windows 1"
        } else {
            "wait 3000; windows 0"
        };
        let steps = format!(
            "windows 1; {AT_A}; click; room {}; screenshot {}; {comes}; wait 600; screenshot {}",
            desk.path("room/a").display(),
            cue.display(),
            shot.display()
        );
        let set = [
            ("DISPLAY", "outside:99".into()),
            ("XAUTHORITY", "/outside".into()),
        ];
        let extra = ["--x11", which, "--terminal", &terminal];
        if !run_with(Some(&desk.path("room")), None, &set, &extra, &steps) {
            return;
        }
        let told = fs::read_to_string(told).unwrap();
        assert!(!told.contains("outside"), "{told}");
        assert_eq!(told.trim().starts_with(':'), *which == "own", "{told}");
        if *which == "own" {
            let picture = Picture::open(&shot);
            assert!(picture.corner(is_leather) > 0.05, "it is in your bag");
        }
    });
}

/// Two that open at the same time, one from a card and one from T. Each goes to
/// whoever asked for it, though they call themselves the same.
#[test]
fn x11_apps_do_not_mix_up_their_windows() {
    if !has_x11() {
        return;
    }
    let desk = Desk::new();
    let forget = "unset XDG_ACTIVATION_TOKEN; sleep 1";
    let set = "LITTLE_X11_CLASS=Same";
    let green = desk.little_x11("green", &format!("{set} LITTLE_X11_COLOUR=00ff00"));
    desk.install("Card", &format!("{forget}\n{green}"));
    let red = desk.little_x11("red", &format!("{set} LITTLE_X11_COLOUR=ff0000"));
    let terminal = desk.terminal("terminal", &format!("{forget}\n{red}"));
    let shot = |name| desk.path(name).display().to_string();
    // The card hangs on the wall, and the terminal comes up on the tablet.
    let steps = format!(
        "wait 200; {ROLODEX}; key enter; wait 100; key e; wait 100; scroll -1; right-click;
         windows 2; wait 2000; screenshot {}; key right-ctrl; wait 700; scroll -1; wait 700;
         screenshot {}",
        shot("tablet.png"),
        shot("wall.png"),
    );
    let extra = [X11, &["--terminal", &terminal]].concat();
    if desk.run(&extra, &steps) {
        let tablet = desk.picture("tablet.png");
        assert!(tablet.red() > 0.3 && tablet.share(is_green) == 0.0);
        assert!(desk.picture("wall.png").share(is_green) > 0.005);
    }
}

/// Menus, dialogs, keys and closing.
#[test]
fn x11_apps_have_menus_and_dialogs() {
    if !has_x11() {
        return;
    }
    let desk = Desk::new();
    let terminal = desk.terminal("terminal", &desk.little_x11("log", ""));
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "windows 1; wait 500; look -90 0; click; wait 500;
         click; menus 1; wait 200; screenshot {}; look 100 60; click; menus 0;
         type d; windows 2; wait 700; screenshot {}; type d; windows 1; wait 500; type a;
         key right-ctrl; wait 900; key q; windows 0",
        shot("menu.png"),
        shot("dialog.png"),
    );
    if !desk.run(&["--x11", "own", "--terminal", &terminal], &steps) {
        return;
    }
    let menu = desk.picture("menu.png").share(is_green) * SCREEN;
    assert!((29_600.0..=30_000.0).contains(&menu), "{menu} pixels");
    let dialog = desk.picture("dialog.png").red() * SCREEN;
    assert!((59_500.0..=60_000.0).contains(&dialog), "{dialog} pixels");
    assert_eq!(
        desk.lines("log"),
        [
            "click on Window",
            "click on Menu",
            "key 32 on Window",
            "key 32 on Dialog",
            "key 30 on Window",
            "key 97 on Window",
            "asked to close Window",
        ]
    );
}

/// The satellite would answer for an app that hangs. We ask the app, so that it
/// keeps you in only once. One that never answers such questions is not hung. With
/// the satellite hung, no app hears that it should close.
#[test]
fn a_hung_x11_app_is_left_behind_the_second_time() {
    if !has_x11() {
        return;
    }
    let cases = [
        ("hangs", "off"),
        ("stays", ""),
        ("stays mute", ""),
        ("is cut off", "off"),
    ];
    each(&cases, |(closing, wanted)| {
        let desk = Desk::new();
        let little = desk.little_x11("log", &format!("LITTLE_X11_CLOSING='{closing}'"));
        let terminal = desk.terminal("terminal", &little);
        let told_to = desk.path("told");
        let steps = format!(
            "windows 1; wait 2500; {AT_THE_BUTTON}; click; wait 700; click; wait 5500;
             wait 1000; look 0 0; click; wait 700; click; wait 8000"
        );
        let extra = [
            "--x11",
            "own",
            "--terminal",
            &terminal,
            "--power-log",
            &told_to.display().to_string(),
        ];
        let (room, home) = (desk.path("room"), desk.path("room"));
        if run_with(Some(&room), Some(&home), &[], &extra, &steps) {
            assert_eq!(told(&told_to), *wanted, "{closing}");
        }
    });
}

/// Every pixel it draws is one on the screen, whatever the scale.
#[test]
fn x11_apps_are_pixel_for_pixel() {
    if !has_x11() {
        return;
    }
    each(&["990x630@1", "990x630@1.5", "1980x1260@2"], |display| {
        let desk = Desk::new();
        let set = "LITTLE_X11_STRIPES=1";
        let terminal = desk.terminal("terminal", &desk.little_x11("log", set));
        let shot = desk.path("shot.png");
        let steps = format!(
            "windows 1; wait 500; look -90 0; click; wait 1500; look 300 200; wait 300; screenshot {}",
            shot.display()
        );
        let extra = [
            "--x11",
            "own",
            "--display",
            display,
            "--terminal",
            &terminal,
        ];
        if !desk.run(&extra, &steps) {
            return;
        }
        let picture = Picture::open(&shot);
        // One column blue and the next one red. Blurred, both are purple. Drawn
        // without a GPU each has a little of the other.
        let pure = picture.part((0.4, 0.4), (0.6, 0.6), |r, g, b| {
            g < 30 && r.max(b) > 190 && r.min(b) < 60
        });
        assert!(pure > 0.99, "{display}: {pure}");
    });
}

/// On a display of another scale it fills that, and back on the wall it is as it
/// was.
#[test]
fn x11_apps_fill_a_display_of_another_scale() {
    if !has_x11() {
        return;
    }
    let desk = Desk::new();
    let terminal = desk.terminal("terminal", &desk.little_x11("log", ""));
    let shot = |name| desk.path(name).display().to_string();
    let steps = format!(
        "{AT_THE_DESK}; wait 500; screenshot {}; key e; wait 1500; screenshot 2 {};
         key e; wait 1500; screenshot {}",
        shot("before.png"),
        shot("display.png"),
        shot("after.png"),
    );
    let extra = [X11, &["--terminal", &terminal]].concat();
    let extra = [
        &extra[..],
        &["--display", DISPLAY, "--display", "1312x832@2"],
    ]
    .concat();
    let home = desk.path("room");
    if !run_from(Some(&home), Some(&home), &extra, &steps) {
        return;
    }
    let (display, _) = Picture::sized(&desk.path("display.png"));
    let blue = display.share(is_blue);
    assert!(blue > 0.97, "{blue} of the display");
    let held = ["before.png", "after.png"].map(|name| desk.picture(name).held(is_blue));
    assert!(
        held[0] > 0.05 && (held[0] - held[1]).abs() < 0.005,
        "{held:?}"
    );
}

/// Long enough for a window to fill the screen, and for the caption about it to go.
const FILLED: &str = "wait 3700";

/// All of the picture, less the mouse.
fn is_filled(picture: &Picture, matches: impl Fn(u8, u8, u8) -> bool) -> bool {
    picture.share(matches) * SCREEN > SCREEN - 260.0
}

/// Whether both show the same above your hands, which may still swing.
fn same_above(a: &Path, b: &Path) -> bool {
    let above = SIZE.0 as usize * 300 * 4;
    Picture::open(a).0[..above] == Picture::open(b).0[..above]
}

fn states(log: &[String]) -> Vec<&str> {
    let all = log.iter().map(String::as_str);
    all.filter(|l| l.contains("fullscreen")).collect()
}

/// F fills the screen with the window you aim at, and with the one you just let go of.
/// The release key takes you back to where you stood.
#[test]
fn f_fills_the_screen_and_the_release_key_ends_it() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 3500; look -90 0; wait 300; screenshot {}; key f; wait 1200; screenshot {};
         wait 2500; screenshot {}; type a; key right-ctrl; wait 800; screenshot {};
         click; wait 600; key right-ctrl; wait 100; key f; {FILLED}; screenshot {};
         key right-ctrl; wait 800; screenshot {}",
        shot("before.png").display(),
        shot("caption.png").display(),
        shot("full.png").display(),
        shot("back.png").display(),
        shot("again.png").display(),
        shot("end.png").display(),
    );
    let Some(log) = with_little_app(tmp.path(), false, &steps) else {
        return;
    };
    assert!(
        same_above(&shot("before.png"), &shot("end.png")),
        "you moved on the second time"
    );
    assert!(is_filled(&Picture::open(&shot("full.png")), is_blue));
    assert!(is_filled(&Picture::open(&shot("again.png")), is_blue));
    let caption = Picture::open(&shot("caption.png"));
    assert!(!is_filled(&caption, is_blue), "no word on how to get back");
    assert!(
        same_above(&shot("before.png"), &shot("back.png")),
        "you moved"
    );
    assert_eq!(
        states(&log),
        [
            "fullscreen at 800x500",
            "no longer fullscreen",
            "fullscreen at 800x500",
            "no longer fullscreen"
        ]
    );
    assert!(log.contains(&"key 30 on Some(Window)".into()), "{log:?}");
    assert!(!log.contains(&"key 33 on Some(Window)".into()), "{log:?}");
}

/// Super+F does it while you type, and undoes it, where Super is the release key. With
/// another one that stays the app's.
#[test]
fn super_f_goes_there_and_back() {
    each(&[true, false], |is_release| {
        let tmp = tempfile::tempdir().unwrap();
        let shot = |name: &str| tmp.path().join(name);
        let (key, name) = if *is_release {
            ("super", "super")
        } else {
            ("right-ctrl", "right-ctrl")
        };
        let steps = format!(
            "windows 1; wait 300; look -90 0; click; wait 600; chord {key} v; chord {key} f;
             {FILLED}; screenshot {}; chord {key} f; wait 900; screenshot {}; type a; wait 200",
            shot("full.png").display(),
            shot("snapped.png").display(),
        );
        let extra = ["--release-key", name];
        let Some(log) = little_app_with(tmp.path(), None, false, &extra, &steps) else {
            return;
        };
        let app_got_it = log.contains(&"key 33 on Some(Window)".into());
        assert_eq!(app_got_it, !is_release, "{log:?}");
        assert!(log.contains(&"key 30 on Some(Window)".into()), "{log:?}");
        if *is_release {
            let share = |name| Picture::open(&shot(name)).share(is_blue) * SCREEN;
            let usual = (WINDOW_SIZE.0 * WINDOW_SIZE.1) as f32;
            assert!(share("full.png") > SCREEN - 260.0);
            assert!((usual - 260.0..=usual).contains(&share("snapped.png")));
        }
    });
}

/// An app you type in gets the screen when it asks, also if you type from afar, and
/// leaves you in front of its window.
#[test]
fn an_app_fills_the_screen_and_gives_it_back() {
    each(&["click", "shift-click"], |click| {
        let tmp = tempfile::tempdir().unwrap();
        let shot = |name: &str| tmp.path().join(name);
        let steps = format!(
            "windows 1; wait 3500; look -90 0; wait 300; screenshot {}; {click}; wait 600; type f;
             {FILLED}; screenshot {}; type g; wait 900; screenshot {}; type a;
             key right-ctrl; wait 800; screenshot {}",
            shot("before.png").display(),
            shot("full.png").display(),
            shot("snapped.png").display(),
            shot("back.png").display(),
        );
        let Some(log) = with_little_app(tmp.path(), false, &steps) else {
            return;
        };
        assert!(is_filled(&Picture::open(&shot("full.png")), is_blue));
        let snapped = Picture::open(&shot("snapped.png")).share(is_blue) * SCREEN;
        let usual = (WINDOW_SIZE.0 * WINDOW_SIZE.1) as f32;
        assert!((usual - 260.0..=usual).contains(&snapped), "{snapped}");
        assert!(
            same_above(&shot("before.png"), &shot("back.png")),
            "you moved"
        );
        assert!(log.contains(&"key 30 on Some(Window)".into()), "{log:?}");
        assert_eq!(
            states(&log),
            ["fullscreen at 800x500", "no longer fullscreen"]
        );
    });
}

/// An app that asks while you do not type in it has to wait for a click.
#[test]
fn an_app_cannot_take_the_screen() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("set"), "export LITTLE_APP_FILLS=1").unwrap();
    let shot = |name: &str| tmp.path().join(name);
    // Off the wall and back up first.
    let steps = format!(
        "windows 1; wait 1000; look -90 0; key e; wait 500; key e; wait 500; screenshot {};
         click; {FILLED}; screenshot {}; key right-ctrl; wait 800; click; wait 900; screenshot {}",
        shot("before.png").display(),
        shot("full.png").display(),
        shot("once.png").display(),
    );
    let Some(log) = with_little_app(tmp.path(), false, &steps) else {
        return;
    };
    assert!(Picture::open(&shot("before.png")).share(is_blue) < 0.3);
    assert!(is_filled(&Picture::open(&shot("full.png")), is_blue));
    assert!(Picture::open(&shot("once.png")).share(is_blue) < 0.7);
    assert_eq!(
        states(&log),
        ["fullscreen at 800x500", "no longer fullscreen"]
    );
}

/// On a monitor at home an app gets what it asks for, and your own view stays.
#[test]
fn an_app_on_the_desk_is_fullscreen_there() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("set"), "export LITTLE_APP_FILLS=1").unwrap();
    let (shot, later) = (tmp.path().join("shot.png"), tmp.path().join("later.png"));
    let steps = format!(
        "{AT_THE_DESK}; key e; wait 900; key f; wait 900; screenshot {}; key e; wait 900;
         look 640 -45; key e; wait 900; click; wait 900; screenshot {}",
        shot.display(),
        later.display()
    );
    let Some(log) = little_app_at_desk(tmp.path(), false, &steps) else {
        return;
    };
    assert!(Picture::open(&shot).share(is_blue) < 0.5);
    // Back on a wall, a click only selects it.
    let usual = (WINDOW_SIZE.0 * WINDOW_SIZE.1) as f32;
    let snapped = Picture::open(&later).share(is_blue) * SCREEN;
    assert!((usual - 260.0..=usual).contains(&snapped), "{snapped}");
    let states = states(&log);
    assert_eq!(states.len(), 2, "{log:?}");
    assert!(states[0].starts_with("fullscreen at"), "{log:?}");
    assert_eq!(states[1], "no longer fullscreen");
}

/// Dialogs and menus of a window that fills the screen are as sharp as it is, all of
/// them shows, and clicks land where the mouse is.
#[test]
fn menus_and_dialogs_open_on_a_whole_screen() {
    each(
        &[("990x630", 1.0), ("1485x945@1.5", 1.5)],
        |(display, scale)| {
            let tmp = tempfile::tempdir().unwrap();
            let shot = |name: &str| tmp.path().join(name);
            let steps = format!(
                "windows 1; wait 300; look -90 0; click; wait 500; type f; {FILLED}; screenshot {};
             look 380 230; click; menus 1; wait 300; screenshot {}; look -60 -60; click; menus 0;
             type d; windows 2; wait 500; screenshot {}; type a; look -700 -400; click; wait 500;
             type b; wait 200; screenshot {}",
                shot("full.png").display(),
                shot("menu.png").display(),
                shot("dialog.png").display(),
                shot("window.png").display(),
            );
            let extra = ["--display", display];
            let Some(log) = little_app_with(tmp.path(), None, false, &extra, &steps) else {
                return;
            };
            assert!(
                is_filled(&Picture::open(&shot("full.png")), is_blue),
                "{display}"
            );
            let menu = Picture::open(&shot("menu.png")).share(is_green) * SCREEN;
            let all = 200.0 * 150.0 * scale * scale;
            assert!(
                (all - 260.0..=all + 1.0).contains(&menu),
                "{display}: {menu} of {all}"
            );
            let all = 300.0 * 200.0 * scale * scale;
            for name in ["dialog.png", "window.png"] {
                let dialog = Picture::open(&shot(name)).red() * SCREEN;
                assert!(
                    (all - 260.0..=all + 1.0).contains(&dialog),
                    "{display}: {dialog} of {all}"
                );
            }
            for line in [
                "click on Some(Menu)",
                "key 30 on Some(Dialog)",
                "key 48 on Some(Window)",
            ] {
                assert!(
                    log.iter().any(|l| l == line),
                    "{display}: no {line}: {log:?}"
                );
            }
            assert_eq!(states(&log).len(), 1, "{log:?}");
        },
    );
}

/// Only what is critical comes up over it. The rest does once you are out.
#[test]
fn messages_wait_until_you_are_out() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; key f; {FILLED}; screenshot {};
         notify Signal | Lunch? | At noon; wait 800; screenshot {};
         notify Power | Nearly empty | Plug it in | critical; wait 800; screenshot {};
         wait 10500; screenshot {}; key right-ctrl; wait 1500; screenshot {}",
        shot("full.png").display(),
        shot("normal.png").display(),
        shot("critical.png").display(),
        shot("later.png").display(),
        shot("out.png").display(),
    );
    if with_little_app(tmp.path(), false, &steps).is_none() {
        return;
    }
    assert!(same(&shot("full.png"), &shot("normal.png")), "it came up");
    assert!(!same(&shot("full.png"), &shot("critical.png")));
    assert!(same(&shot("full.png"), &shot("later.png")), "it stayed up");
    assert!(Picture::open(&shot("out.png")).share(is_top) > 0.003);
}

/// Locked there is nothing of it to see, and then it fills the screen again.
#[test]
fn locks_over_a_whole_screen() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; key f; {FILLED}; screenshot {}; {LOCK}; screenshot {};
         wait 600; click; wait 300; screenshot {}; {UNLOCK}; screenshot {}; type b; wait 200",
        shot("before.png").display(),
        shot("first.png").display(),
        shot("locked.png").display(),
        shot("after.png").display(),
    );
    let Some(log) = with_little_app(tmp.path(), false, &steps) else {
        return;
    };
    for name in ["first.png", "locked.png"] {
        assert_eq!(Picture::open(&shot(name)).share(is_blue), 0.0, "{name}");
    }
    assert!(same(&shot("before.png"), &shot("after.png")));
    assert!(log.contains(&"key 48 on Some(Window)".into()), "{log:?}");
    assert_eq!(states(&log), ["fullscreen at 800x500"]);
}

/// A window that closes leaves you in the room, and a video still keeps you awake.
#[test]
fn closing_or_playing_on_a_whole_screen() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = tmp.path().join("shot.png");
    let steps = format!(
        "windows 1; wait 300; look -90 0; key f; wait 900; type exit; key enter; windows 0;
         wait 1500; screenshot {}",
        shot.display()
    );
    if !run(
        tmp.path(),
        &["--terminal", "foot --config=/dev/null"],
        &steps,
    ) {
        return;
    }
    let wood = Picture::open(&shot).share(|r, g, b| r > 140 && r > g && g > b);
    assert!(wood > 0.4, "only {wood} of it is wood");

    fs::write(tmp.path().join("set"), "export LITTLE_APP_PLAYS=1").unwrap();
    let steps = format!(
        "windows 1; wait 300; look -90 0; key f; {FILLED}; nod 11000; wait 1500; screenshot {}",
        shot.display()
    );
    if with_little_app(tmp.path(), false, &steps).is_some() {
        assert!(is_filled(&Picture::open(&shot), is_blue));
    }
}

/// It follows the picture's size. But on another display you start over.
#[test]
fn a_whole_screen_follows_the_picture_but_not_the_display() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; key f; {FILLED}; size 640x400; wait 1200; screenshot {};
         size 800x500; wait 1200; display 1 870x540; wait 1500; screenshot {}; type a; wait 200",
        shot("small.png").display(),
        shot("other.png").display(),
    );
    let Some(log) = with_little_app(tmp.path(), false, &steps) else {
        return;
    };
    let (small, size) = Picture::sized(&shot("small.png"));
    assert_eq!(size, (640, 400));
    assert!(small.share(is_blue) > 0.998);
    assert!(Picture::open(&shot("other.png")).share(is_blue) < 0.7);
    assert!(log.contains(&"key 30 on Some(Window)".into()), "{log:?}");
    assert_eq!(states(&log).last(), Some(&"no longer fullscreen"));
}

/// An app that hides the mouse hides ours, but only on a whole screen.
#[test]
fn a_video_can_do_without_the_mouse() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; key f; {FILLED}; look 5 5; type v; wait 300;
         screenshot {}; type g; wait 900; screenshot {}",
        shot("full.png").display(),
        shot("snapped.png").display(),
    );
    if with_little_app(tmp.path(), false, &steps).is_some() {
        assert_eq!(Picture::open(&shot("full.png")).share(is_blue), 1.0);
        let snapped = Picture::open(&shot("snapped.png")).share(is_blue) * SCREEN;
        assert!(snapped < (WINDOW_SIZE.0 * WINDOW_SIZE.1) as f32);
    }
}

/// An app that needs X11 may ask too. What it draws then is as sharp as any other.
#[test]
fn an_x11_app_fills_the_screen() {
    if !has_x11() {
        return;
    }
    each(&[DISPLAY, "1485x945@1.5"], |display| {
        let desk = Desk::new();
        let terminal = desk.terminal("terminal", &desk.little_x11("log", ""));
        let shot = |name: &str| desk.path(name);
        let steps = format!(
            "windows 1; wait 1000; look -90 0; click; wait 800; type f; {FILLED}; screenshot {};
             look 90 60; click; wait 500; type g; wait 1200; screenshot {}; type a; wait 300",
            shot("full.png").display(),
            shot("snapped.png").display(),
        );
        let extra = [
            "--x11",
            "own",
            "--terminal",
            &terminal,
            "--display",
            display,
        ];
        if !desk.run(&extra, &steps) {
            return;
        }
        let full = Picture::open(&shot("full.png"));
        assert!(is_filled(&full, is_blue), "{display}");
        assert!(Picture::open(&shot("snapped.png")).share(is_blue) < 0.9);
        let log = desk.lines("log");
        assert!(log.iter().any(|l| l == "click on Window"), "{log:?}");
        assert!(log.iter().any(|l| l == "key 30 on Window"), "{log:?}");
    });
}

/// An app that asks while you are locked out gets the screen once you are back.
#[test]
fn a_wish_from_behind_the_lock_is_granted_after_it() {
    let tmp = tempfile::tempdir().unwrap();
    let shot = |name: &str| tmp.path().join(name);
    let steps = format!(
        "windows 1; wait 300; look -90 0; click; wait 600; type l; wait 100; {LOCK}; wait 2000;
         screenshot {}; {UNLOCK}; {FILLED}; screenshot {}",
        shot("locked.png").display(),
        shot("full.png").display(),
    );
    let Some(log) = with_little_app(tmp.path(), false, &steps) else {
        return;
    };
    assert_eq!(Picture::open(&shot("locked.png")).share(is_blue), 0.0);
    assert!(is_filled(&Picture::open(&shot("full.png")), is_blue));
    assert_eq!(states(&log), ["fullscreen at 800x500"]);
}

/// A tape films a whole screen too, so its red dot and counter stay.
#[test]
fn a_whole_screen_shows_that_a_tape_runs() {
    let steps = format!(
        "{TAKE_CAMCORDER}; {RAISE}; click; wait 1000; {RAISE}; key t; windows 1; wait 1200;
         key e; wait 900; look -77 -17; key f; {FILLED}; screenshot TMP/full.png"
    );
    let Some((tmp, _)) = with_lens(&steps) else {
        return;
    };
    let full = Picture::open(&tmp.path().join("full.png"));
    let wood = full.share(|r, g, b| r > 140 && r > g && g > b);
    assert!(
        wood < 0.01,
        "{wood} of it is wood: nothing fills the screen"
    );
    let corner = full.part((0.0, 0.0), (0.25, 0.12), |r, g, b| {
        r > 200 && g > 200 && b > 200
    });
    assert!(corner > 0.005, "no counter: {corner}");
}

/// Up to the clock, from wherever in a room you came in. The wall stops you.
const CLIMB: &str = "key w 2600; look 0 -600; wait 200; click; wait 1800";
/// From where your glove is then to the red middle, and to the plug in its socket.
const TO_MIDDLE: &str = "look -184 -122";
const TO_PLUG: &str = "look 146 -122";

fn is_glove(r: u8, g: u8, b: u8) -> bool {
    (60..=90).contains(&r) && (110..=150).contains(&g) && (95..=130).contains(&b)
}

/// Run `steps` in an empty room with something that could set the time. Returns what it
/// was told, every sound, and the last picture.
fn at_clock(extra: &[&str], steps: &str) -> Option<(Vec<String>, String, Picture)> {
    let tmp = tempfile::tempdir().unwrap();
    let path = |name: &str| tmp.path().join(name).display().to_string();
    let (log, sounds, shot) = (path("time"), path("sounds"), path("shot.png"));
    let room = tmp.path().join("room");
    fs::create_dir(&room).unwrap();
    let all = [
        &["--no-terminal", "--time-log", &log, "--sound-log", &sounds],
        extra,
    ]
    .concat();
    run(&room, &all, &format!("{steps}; screenshot {shot}")).then(|| {
        let told = fs::read_to_string(&log).unwrap();
        (
            told.lines().map(str::to_owned).collect(),
            fs::read_to_string(&sounds).unwrap(),
            Picture::open(Path::new(&shot)),
        )
    })
}

/// Winding sets nothing before you say so. Then it is by as much as you wound, however
/// you did that.
#[test]
fn the_clock_sets_the_time() {
    let quarter = "press; look 90 0; look 0 90; let-go";
    let cases = [
        ("key enter", vec![]),
        ("key up; key right; key right; key esc; wait 900", vec![]),
        ("key up; key right; key right; key enter", vec!["move 62"]),
        ("key down; key enter", vec!["move -60"]),
        ("scroll -3; scroll 1; key enter", vec!["move 2"]),
        // Past midnight.
        ("key left 20; scroll -900; key enter", vec!["move 899"]),
        ("key up; look -184 -122; wait 100; click", vec!["move 60"]),
        // The minute hand, from twelve to three.
        (
            &*format!("look -184 -212; {quarter}; key enter"),
            vec!["move 15"],
        ),
        // What it is asked once it is not asked again.
        (
            "timedate slow 1500; key up; key enter; key up; key enter; wait 1800",
            vec!["move 60"],
        ),
    ];
    each(&cases, |(steps, told)| {
        let steps = format!("timedate sync off; {CLIMB}; {steps}; wait 300");
        if let Some((log, sounds, _)) = at_clock(&[], &steps) {
            assert_eq!(log, *told, "{steps}");
            assert_eq!(sounds.contains("tick"), !told.is_empty(), "{steps}");
            assert!(sounds.contains("ladder"), "{steps}");
        }
    });
}

/// While it is plugged in the hands stay. The plug can be out or in again, if whoever
/// it is up to lets you.
#[test]
fn the_plug_holds_the_hands() {
    let cases = [
        ("key up; key enter", vec![], false),
        (
            &*format!("{TO_MIDDLE}; look 0 -90; press; look 90 90; let-go; key enter"),
            vec![],
            false,
        ),
        (
            &*format!("{TO_PLUG}; click; wait 300; key up; key enter"),
            vec!["sync off", "move 60"],
            true,
        ),
        (
            &*format!(
                "{TO_PLUG}; press; look -60 0; wait 100; let-go; wait 300; key left; key enter"
            ),
            vec!["sync off", "move -1"],
            true,
        ),
        (
            &*format!(
                "{TO_PLUG}; click; wait 400; look -50 15; click; wait 400; key up; key enter"
            ),
            vec!["sync off", "sync on"],
            true,
        ),
        (
            &*format!("timedate refuses; {TO_PLUG}; click; wait 300; key up; key enter"),
            vec!["sync off"],
            false,
        ),
        // There is no such thing, so nothing holds them, and there is nothing to pull.
        (
            &*format!(
                "timedate sync none; wait 100; {TO_PLUG}; click; wait 300; key up; key enter"
            ),
            vec!["move 60"],
            false,
        ),
    ];
    each(&cases, |(steps, told, plugs)| {
        let steps = format!("{CLIMB}; {steps}; wait 300");
        if let Some((log, sounds, _)) = at_clock(&[], &steps) {
            assert_eq!(log, *told, "{steps}");
            assert_eq!(sounds.contains("plug"), *plugs, "{steps}");
        }
    });
}

/// If it does not work out, the hands whirl, and you can try again. You are never told
/// that it is another time.
#[test]
fn hands_that_may_not_move_whirl_back() {
    each(&["refuses", "no agent"], |pace| {
        let steps = format!(
            "timedate sync off; timedate {pace}; {CLIMB}; key up; key enter; wait 2600;
             timedate fine; key right; key enter; wait 200"
        );
        if let Some((log, sounds, _)) = at_clock(&[], &steps) {
            assert_eq!(log, ["move 60", "move 1"], "{pace}");
            assert!(sounds.contains("whirl") && sounds.contains("tick"));
        }
    });
    // Nothing could set it here at all.
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("sounds");
    let extra = ["--no-terminal", "--sound-log", log.to_str().unwrap()];
    if run(
        tmp.path(),
        &extra,
        &format!("{CLIMB}; key up; key enter; wait 300"),
    ) {
        let sounds = fs::read_to_string(&log).unwrap();
        assert!(sounds.contains("whirl") && !sounds.contains("tick"));
    }
}

/// Nodding off up there ends on the floor. Being locked out does not.
#[test]
fn you_fall_off_the_ladder_in_your_sleep() {
    let up = "key a; key enter; wait 2500";
    let cases = [
        (format!("nod 11500; wait 900; {up}"), true),
        ("nod 9000; wait 300; key a; wait 600".into(), false),
        (format!("lock now; wait 300; {up}"), false),
    ];
    each(&cases, |(steps, falls)| {
        let steps = format!("{CLIMB}; {steps}");
        if let Some((_, sounds, picture)) = at_clock(&[], &steps) {
            assert_eq!(sounds.contains("clatter"), *falls, "{steps}");
            assert_eq!(picture.share(is_glove) < 0.005, *falls, "{steps}");
        }
    });
}

/// What asks for your password comes to your hands up there. When it is done, so are
/// they, and you are still at the clock.
#[test]
fn a_prompt_does_not_bring_you_down() {
    each(
        &["type d; windows 1; wait 500", "key right-ctrl; wait 500"],
        |done| {
            let desk = Desk::new();
            let terminal = with_another(&desk, &format!("{PROMPT}; sleep 6"));
            let shot = |name| desk.path(name).display().to_string();
            let log = desk.path("time").display().to_string();
            let steps = format!(
                "windows 1; timedate sync off; {CLIMB}; windows 2; wait 700; screenshot {};
             right-click; wait 500; type a; {done}; screenshot {}; key up; key enter; wait 300;
             key esc; wait 900; screenshot {}",
                shot("held.png"),
                shot("after.png"),
                shot("down.png"),
            );
            if !desk.run(&["--terminal", &terminal, "--time-log", &log], &steps) {
                return;
            }
            assert!(desk.picture("held.png").held(is_red) > IN_HAND, "{done}");
            assert_eq!(keys(&desk, "other")[0], "key 30 on Some(Prompt)", "{done}");
            assert!(desk.picture("after.png").share(is_glove) > 0.005, "{done}");
            assert_eq!(fs::read_to_string(&log).unwrap(), "move 60\n", "{done}");
            assert!(desk.picture("down.png").share(is_glove) < 0.005, "{done}");
        },
    );
}
