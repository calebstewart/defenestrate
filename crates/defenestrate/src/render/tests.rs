//! That a picture shows what its `Contents` say. What should be in there is for the tests
//! in `stage`, which draw nothing.

use super::{
    clock::{Clock, clock},
    display::{Sheet, Show, flat},
    porch::{Porch, porch},
    *,
};
use crate::backend::headless;
use defenestrate_world::{
    clerk::{Arm, Spot},
    scan::Listing,
};
use smithay::backend::renderer::glow::GlowRenderer;
use std::sync::Arc;

const SIZE: (i32, i32) = (400, 250);
const VIEW: Vec2 = vec2(400.0, 250.0);
const SCREEN: DisplayId = 7;

/// Something to draw with.
struct Easel {
    /// This owns what is drawn with.
    _renderer: GlowRenderer,
    gl: Arc<glow::Context>,
    scene: Scene,
}

/// Its pixels, a row after another from the top left.
type Pixels = Vec<[u8; 4]>;

impl Easel {
    /// None where nothing can draw, unless it must.
    fn new() -> Option<Easel> {
        let mut renderer = match headless::open() {
            Ok(renderer) => renderer,
            Err(error) => {
                let must = std::env::var_os("DEFENESTRATE_REQUIRE_HEADLESS").is_some();
                assert!(!must, "{error:#}");
                eprintln!("skipped: {error:#}");
                return None;
            }
        };
        let gl = renderer.with_context(Arc::clone).unwrap();
        let scene = Scene::new(&gl).unwrap();
        Some(Easel {
            _renderer: renderer,
            gl,
            scene,
        })
    }

    fn draw(&mut self, camera: &Camera, contents: &Contents) -> Pixels {
        let Easel { gl, scene, .. } = self;
        scene.draw(gl, SIZE, camera, contents, None).unwrap();
        pixels(scene.read(gl).unwrap())
    }

    fn show(&mut self, show: &Show) -> Pixels {
        let Easel { gl, scene, .. } = self;
        scene.show(gl, SCREEN, show).unwrap();
        pixels(scene.read_display(gl, SCREEN).unwrap())
    }

    /// A picture that could be an app's, and has no two pixels the same next to each other.
    fn picture(&self, (w, h): (i32, i32)) -> (glow::Texture, Pixels) {
        let at = |i: i32| [(i % w * 7) as u8, (i / w * 11) as u8, (i * 89) as u8, 255];
        let pixels: Pixels = (0..w * h).map(at).collect();
        let gl = &self.gl;
        unsafe {
            let bytes = pixels.as_flattened();
            let texture = upload(gl, (w, h), glow::RGBA8, glow::RGBA, bytes).unwrap();
            (texture, pixels)
        }
    }
}

fn pixels((w, h, bytes): (u32, u32, Vec<u8>)) -> Pixels {
    assert_eq!((w as i32, h as i32), SIZE);
    // They come with the lowest row first.
    let rows = bytes.as_chunks().0.chunks(w as usize).rev();
    rows.flatten().copied().collect()
}

/// The part of a picture that starts here and is this large.
fn part(all: &Pixels, (x, y): (i32, i32), (w, h): (i32, i32)) -> Pixels {
    let rows = all
        .chunks(SIZE.0 as usize)
        .skip(y as usize)
        .take(h as usize);
    rows.flat_map(|row| row[x as usize..(x + w) as usize].iter().copied())
        .collect()
}

/// Whether each pixel is where it belongs. Drawn without a GPU, a little of the next one
/// can get into it, but half a pixel to the side is far off.
fn same(a: &Pixels, b: &Pixels) -> bool {
    assert_eq!(a.len(), b.len());
    let mut channels = a.as_flattened().iter().zip(b.as_flattened());
    channels.all(|(a, b)| a.abs_diff(*b) < 32)
}

fn share(all: &Pixels, colour: Colour) -> f32 {
    let wanted = colour.rgb() * 255.0;
    let is = |p: &&[u8; 4]| {
        let off = vec3(p[0].into(), p[1].into(), p[2].into()) - wanted;
        off.abs().max_element() < 1.5
    };
    all.iter().filter(is).count() as f32 / all.len() as f32
}

fn room() -> Room {
    Room::new(&Listing {
        path: "/some/where".into(),
        entries: vec![],
        crowded_above: false,
        home: false,
    })
}

/// A room with a window in it, and a caption.
fn inside(room: &Room, texture: glow::Texture) -> Contents {
    let mut contents = Contents {
        panes: vec![Pane {
            place: room.slots[0],
            texture: Some(texture),
            mark: Mark::Focused,
        }],
        pointer: Some(VIEW / 2.0),
        ..Contents::default()
    };
    clock(
        &mut contents.overlay,
        VIEW,
        &Clock {
            hour: 1.0,
            turned: 0.0,
            hammer: 0.0,
            shaken: 0.0,
            glow: 1.0,
        },
    );
    contents
}

fn on_porch() -> Contents {
    let mut contents = Contents {
        outside: true,
        ..Contents::default()
    };
    let seen = Porch {
        light: true,
        swing: 0.3,
        key: None,
    };
    porch(&mut contents.props, &mut contents.signs, &seen);
    contents
}

/// It is you who is on the porch, and not whoever sits down at the computer.
#[test]
fn outside_shows_nothing_of_what_was_inside() {
    let (Some(mut before), Some(mut fresh)) = (Easel::new(), Easel::new()) else {
        return;
    };
    let room = room();
    let porch_view = defenestrate_world::porch::view();
    let (texture, _) = before.picture((60, 40));
    before.scene.enter(&before.gl.clone(), &room, Light::DAY);
    let inside = before.draw(&Camera::entering(&room), &inside(&room, texture));
    let outside = before.draw(&porch_view, &on_porch());
    assert!(outside != inside);
    assert!(outside == fresh.draw(&porch_view, &on_porch()));
    // Some of it can be seen at all.
    let first = outside[0];
    assert!(outside.iter().filter(|p| **p != first).count() > outside.len() / 10);
}

#[test]
fn a_veil_and_closed_eyes_hide_all_of_it() {
    let Some(mut easel) = Easel::new() else {
        return;
    };
    let room = room();
    let (texture, _) = easel.picture((60, 40));
    easel.scene.enter(&easel.gl.clone(), &room, Light::DAY);
    let dark = Colour(DARK, 1.0);
    let mut shut = inside(&room, texture);
    // That is on the inside of your eyes.
    shut.pointer = None;
    let camera = Camera::entering(&room);
    assert!(share(&easel.draw(&camera, &shut), dark) < 0.1);
    shut.lids = Some(0.0);
    assert_eq!(share(&easel.draw(&camera, &shut), dark), 1.0);

    shut.lids = None;
    shut.overlay = Mesh::default();
    shut.veil = Some(dark);
    assert_eq!(share(&easel.draw(&camera, &shut), dark), 1.0);
}

/// Which is all that there is to see while you sleep.
#[test]
fn the_alarm_clock_is_seen_in_the_dark() {
    let Some(mut easel) = Easel::new() else {
        return;
    };
    let room = room();
    let asleep = Contents {
        outside: true,
        veil: Some(Colour(DARK, 1.0)),
        ..Contents::default()
    };
    let camera = Camera::entering(&room);
    assert_eq!(share(&easel.draw(&camera, &asleep), rgb(clock::DIAL)), 0.0);
    let (texture, _) = easel.picture((60, 40));
    let woken = Contents {
        overlay: inside(&room, texture).overlay,
        ..asleep
    };
    assert!(share(&easel.draw(&camera, &woken), rgb(clock::DIAL)) > 0.02);
}

/// So that its text is sharp.
#[test]
fn a_window_you_face_shows_every_pixel_of_its_app() {
    let Some(mut easel) = Easel::new() else {
        return;
    };
    let room = room();
    easel.scene.enter(&easel.gl.clone(), &room, Light::DAY);
    for size in [(240, 150), (241, 151)] {
        let (texture, wanted) = easel.picture(size);
        let pixels = vec2(size.0 as f32, size.1 as f32);
        let slot = room.slots[0];
        let place = Place {
            size: pixels * (slot.size / pixels).min_element(),
            ..slot
        };
        let contents = Contents {
            panes: vec![Pane {
                place,
                texture: Some(texture),
                mark: Mark::None,
            }],
            ..Contents::default()
        };
        let camera = Camera::snapped(&room, &place.raised(HANG), pixels, 1.0, VIEW);
        let all = easel.draw(&camera, &contents);
        // Half a pixel left over goes to the right, and to the top.
        let corner = ((SIZE.0 - size.0) / 2, (SIZE.1 - size.1 + 1) / 2);
        assert!(same(&part(&all, corner, size), &wanted), "{size:?}");
    }
}

#[test]
fn a_display_shows_every_pixel_of_the_app_on_it() {
    let Some(mut easel) = Easel::new() else {
        return;
    };
    let size = (240, 150);
    let ((first, a), (second, b)) = (easel.picture(size), easel.picture((150, 240)));
    let show = |texture, size: (i32, i32)| Show {
        size: SIZE,
        sheets: vec![Sheet {
            quad: flat(vec2(30.0, 5.0), vec2(size.0 as f32, size.1 as f32)),
            texture,
            version: 1,
            framed: false,
        }],
        ..Show::default()
    };
    let all = easel.show(&show(first, size));
    assert!(same(&part(&all, (30, 5), size), &a));
    // And then that of another.
    let all = easel.show(&show(second, (150, 240)));
    assert!(same(&part(&all, (30, 5), (150, 240)), &b));
    // Unless it is dark, when nobody can see any.
    let dark = Show {
        dark: Some(Colour(DARK, 1.0)),
        ..show(second, (150, 240))
    };
    assert_eq!(share(&easel.show(&dark), Colour(DARK, 1.0)), 1.0);
}

/// A screen reads the top row first. It gets the picture that is meant for it.
#[test]
fn a_screen_gets_its_picture_the_right_way_up() {
    let Some(mut easel) = Easel::new() else {
        return;
    };
    let room = room();
    let (texture, _) = easel.picture((60, 40));
    easel.scene.enter(&easel.gl.clone(), &room, Light::DAY);
    let view = easel.draw(&Camera::entering(&room), &inside(&room, texture));
    let display = easel.show(&Show {
        size: SIZE,
        ..Show::default()
    });
    assert!(view != display);
    for (id, wanted) in [(None, view), (Some(SCREEN), display)] {
        let gl = &easel.gl;
        let got = unsafe {
            let buffer = gl.create_framebuffer().unwrap();
            let texture = upload(
                gl,
                SIZE,
                glow::RGBA8,
                glow::RGBA,
                &vec![0; (SIZE.0 * SIZE.1 * 4) as usize],
            )
            .unwrap();
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(buffer));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(texture),
                0,
            );
            easel.scene.present_from_top(gl, id);
            read(gl, buffer, SIZE)
        };
        // Rows come from the bottom, which is the top of it here.
        let rows = got.2.as_chunks::<4>().0;
        let opaque = |p: &[u8; 4]| [p[0], p[1], p[2]];
        assert!(
            rows.iter().map(opaque).eq(wanted.iter().map(opaque)),
            "{id:?}"
        );
    }
}

/// A tape shows that somebody holds out a slip, and nothing of what is on it.
#[test]
fn a_slip_has_words_but_not_on_tape() {
    let Some(mut easel) = Easel::new() else {
        return;
    };
    let room = room();
    easel.scene.enter(&easel.gl.clone(), &room, Light::DAY);
    let camera = Camera::entering(&room);
    let says = lens::Lettering {
        runs: Some(1),
        lit: true,
        bars: None,
        time: "10:10".into(),
        date: "31 DEC".into(),
    };
    let mut arm = Arm::default();
    arm.work(Spot::Edge, true, 1.0);
    let mut look = |slip: Option<(&str, usize)>| {
        let board = slip.map(|(message, signed)| clerk::Board {
            pose: arm.pose(VIEW),
            shade: 0.5,
            below: Vec::new(),
            page: clerk::Page {
                message: vec![message.into()],
                ..clerk::Page::default()
            },
            signed,
            struck: false,
            dim: 1.0,
        });
        let contents = Contents {
            slip: board,
            ..Contents::default()
        };
        let Easel { gl, scene, .. } = &mut easel;
        let mut reel = reel::Reel::new(gl, SIZE, says.clone()).unwrap();
        let film = Some(&mut reel);
        scene.draw(gl, SIZE, &camera, &contents, film).unwrap();
        let seen = pixels(scene.read(gl).unwrap());
        let mut taped = reel.collect(gl, std::time::Duration::from_secs(1));
        reel.delete(gl);
        (seen, taped.remove(0).1)
    };
    let (empty, tape_of_nothing) = look(None);
    let (one, tape_of_one) = look(Some(("Restart the computer", 0)));
    let (other, tape_of_other) = look(Some(("Format the disk", 0)));
    let (signed, tape_of_signed) = look(Some(("Format the disk", 8)));
    assert!(empty != one && one != other && other != signed);
    assert!(tape_of_nothing != tape_of_one);
    assert!(tape_of_one == tape_of_other && tape_of_other == tape_of_signed);

    // Nor is anything kept of it once it is gone, as there may be a code on it.
    let kept = |easel: &Easel| easel.scene.faces.keys().any(|f| matches!(f, Face::Slip(_)));
    assert!(kept(&easel));
    easel.draw(&camera, &Contents::default());
    assert!(!kept(&easel));
}

/// The clipboard shows its page, a flag beside it, and whether that page is gone.
#[test]
fn a_clipboard_shows_its_page_and_flags() {
    use super::clipboard::{Flag, Kind, Page, Shows, board};
    use defenestrate_world::carry::Arms;

    let Some(mut easel) = Easel::new() else {
        return;
    };
    let room = room();
    easel.scene.enter(&easel.gl.clone(), &room, Light::DAY);
    let camera = Camera::entering(&room);
    let pose = Arms::default().hold_clipboard(&camera, 1.0, VIEW);
    let page = |shows| {
        let foot = "foot in ~/plans, 10:10".into();
        Face::Copied(Box::new(Page { shows, foot }))
    };
    let text = |start: &str| {
        let start = start.to_owned();
        page(Shows::Text { start, lines: 1 })
    };
    let file = |gone| {
        page(Shows::Files {
            names: vec![("menu.txt".into(), gone)],
            below: "In ~/plans".into(),
            gone,
        })
    };
    let mut look = |shown: Option<Face>, flag: Option<Flag>| {
        let mut contents = Contents::default();
        if let Some(face) = shown {
            board(&mut contents.props, &pose, false);
            contents.faces.push((pose.page(), face));
        }
        if let Some(flag) = flag {
            contents.faces.push((pose.flag(0, false), Face::Flag(flag)));
        }
        easel.draw(&camera, &contents)
    };
    let empty = look(None, None);
    let pages = [
        page(Shows::Nothing),
        page(Shows::Secret),
        text("Buy balloons"),
        text("Sell balloons"),
        file(false),
        file(true),
    ];
    let pages = pages.map(|page| look(Some(page), None));
    for (i, seen) in pages.iter().enumerate() {
        assert!(*seen != empty, "page {i}");
        assert!(!pages[..i].contains(seen), "page {i} looks like another");
    }
    let flag = Flag {
        says: "Buy balloons".into(),
        kind: Kind::Text,
        now: false,
        hot: false,
    };
    assert!(look(Some(text("Buy balloons")), Some(flag)) != pages[2]);
}
