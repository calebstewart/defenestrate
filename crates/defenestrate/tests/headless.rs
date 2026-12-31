//! Runs the real program without a display, with a real terminal in it.
//!
//! These need a working EGL and foot. `nix develop` and the flake's check have
//! both. Elsewhere the tests skip themselves, unless
//! DEFENESTRATE_REQUIRE_HEADLESS is set.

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
