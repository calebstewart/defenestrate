//! The one size every window has, and how it is scaled to be shown.
//!
//! App pixels are the ones an app counts in. A display has fewer of those than
//! real ones when it is dense.

use crate::{
    camera::Camera,
    room::{Place, Room},
};
use glam::{Vec2, vec2};

/// How much of the display's width and height a window gets.
const SHARE: f32 = 2.0 / 3.0;
/// The widest a window may be for its height. Neither may it be taller than
/// wide, or it would hang as a thin strip.
const WIDEST: f32 = 2.0;
/// Sizes are a multiple of this, and so come out in whole real pixels at any
/// scale in steps of an eighth.
const STEP: f32 = 8.0;
/// How much of the picture a window may fill once you have snapped to it.
const ROOM: Vec2 = vec2(0.95, 0.94);

/// App pixels to an inch, on a screen of its own and on that of a laptop, which is
/// nearer to your eyes.
const DENSITY: f32 = 110.0;
const NEAR_DENSITY: f32 = 135.0;
/// Scales come in steps of this. It has to be a multiple of an eighth.
const SCALES: f32 = 0.25;

/// The scale for a display of this many pixels on this many millimetres, where no
/// desktop says. 1 if it does not know its size.
pub fn likely_scale(pixels: (i32, i32), millimetres: (u32, u32), laptop: bool) -> f32 {
    // Some give the shape of their picture for a size.
    let shape = matches!(millimetres, (160, 90) | (160, 100) | (16, 9) | (16, 10));
    if shape || millimetres.0 == 0 || millimetres.1 == 0 {
        return 1.0;
    }
    let pixels = vec2(pixels.0 as f32, pixels.1 as f32).length();
    let inches = vec2(millimetres.0 as f32, millimetres.1 as f32).length() / 25.4;
    let density = if laptop { NEAR_DENSITY } else { DENSITY };
    let scale = pixels / inches / density;
    ((scale / SCALES).round() * SCALES).clamp(1.0, 4.0)
}

/// The real display, not the desktop window we may be in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    /// In app pixels.
    pub size: Vec2,
    /// Real pixels to an app pixel.
    pub scale: f32,
}

impl Monitor {
    /// One with this many real pixels.
    pub fn new(pixels: (i32, i32), scale: f32) -> Monitor {
        Monitor {
            size: vec2(pixels.0 as f32, pixels.1 as f32) / scale,
            scale,
        }
    }

    /// The size apps are asked to give their windows, in app pixels.
    pub fn window(&self) -> Vec2 {
        let size = self.size * SHARE;
        let size = size.min(vec2(size.y * WIDEST, size.x));
        // A hair more, for what a scale like 1.2 leaves of a whole number.
        ((size / STEP + 0.001).floor() * STEP).max(Vec2::splat(STEP))
    }

    /// The size of a window that fills it, in app pixels. If that is not whole, up
    /// to one pixel is cut off rather than left over.
    pub fn filled(&self) -> Vec2 {
        (self.size - 0.01).ceil().max(Vec2::ONE)
    }

    /// How densely an app draws a window that fills it.
    pub fn sharpest(&self) -> f32 {
        self.scale.max(1.0)
    }

    /// How densely apps should draw to be sharp once you have snapped to them,
    /// in a picture of this many real pixels: like the display, if a window
    /// then fits. Else less, but never below 1.
    pub fn density(&self, view: Vec2) -> f32 {
        let fits = (view * ROOM / self.window()).min_element();
        if fits >= self.scale {
            self.scale.max(1.0)
        } else {
            ((fits * STEP).floor() / STEP).max(1.0)
        }
    }
}

/// How much smaller than its `pixels` you see a window once you have snapped to
/// it: 1, unless it would not fit the picture.
pub fn shrunk(pixels: Vec2, view: Vec2) -> f32 {
    (view * ROOM / pixels).min_element().min(1.0)
}

/// The same for a window that fills the picture, if it can. It may be cut off by less
/// than one of the app's pixels, each of which is this many of its own.
pub fn shrunk_to_fill(pixels: Vec2, density: f32, view: Vec2) -> f32 {
    if (pixels - view).max_element() < density {
        1.0
    } else {
        (view / pixels).min_element()
    }
}

/// Metres to an app pixel for a window of `pixels` in a spot of size `spot`.
/// One of the `usual` size just fits. A smaller one is not blown up, and a
/// larger one is made to fit.
pub fn metres_per_pixel(spot: Vec2, usual: Vec2, pixels: Vec2) -> f32 {
    (spot / usual.max(pixels)).min_element()
}

impl Camera {
    /// The view of a window you snapped to, of this many app pixels, drawn this
    /// densely. One of its pixels covers one of the picture's if all of it then
    /// fits. Else you stand back until it does.
    pub fn snapped(room: &Room, place: &Place, pixels: Vec2, density: f32, view: Vec2) -> Camera {
        let drawn = (pixels * density).round();
        Camera::facing(room, place, drawn * shrunk(drawn, view), view)
    }

    /// The same, but so that it fills the view if it is as large.
    pub fn filled(room: &Room, place: &Place, pixels: Vec2, density: f32, view: Vec2) -> Camera {
        let drawn = (pixels * density).round();
        let shrunk = shrunk_to_fill(drawn, density, view);
        Camera::facing(room, place, drawn * shrunk, view)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A window of the usual size in this spot, and the view once you have
    /// snapped to it. On several displays, some of which show only a part of
    /// the picture.
    pub(crate) fn snaps(room: &Room, spot: &Place) -> Vec<(Place, Camera)> {
        let pictures = [
            ((1280, 800), 1.0, vec2(1280.0, 800.0)),
            ((3840, 2160), 1.5, vec2(3840.0, 2160.0)),
            ((3840, 2160), 1.5, vec2(1920.0, 2160.0)),
            ((3440, 1440), 1.0, vec2(3440.0, 1000.0)),
            ((1080, 1920), 1.0, vec2(1080.0, 1920.0)),
        ];
        let snap = |(pixels, scale, view)| {
            let monitor = Monitor::new(pixels, scale);
            let window = monitor.window();
            let place = Place {
                size: window * metres_per_pixel(spot.size, window, window),
                ..*spot
            };
            let density = monitor.density(view);
            let camera = Camera::snapped(room, &place, window, density, view);
            (place, camera)
        };
        pictures.map(snap).to_vec()
    }

    #[test]
    fn dense_displays_get_a_scale() {
        for (pixels, millimetres, laptop, scale) in [
            // Framework 13.
            ((2256, 1504), (285, 190), true, 1.5),
            ((2880, 1920), (285, 190), true, 2.0),
            ((1920, 1080), (309, 174), true, 1.25),
            // On a desk: 24, 27, 27 and 32 inches.
            ((1920, 1080), (531, 299), false, 1.0),
            ((2560, 1440), (597, 336), false, 1.0),
            ((3840, 2160), (597, 336), false, 1.5),
            ((3840, 2160), (708, 398), false, 1.25),
            // A projector, and one that means 16:9.
            ((1920, 1080), (0, 0), false, 1.0),
            ((1920, 1080), (160, 90), false, 1.0),
        ] {
            let likely = likely_scale(pixels, millimetres, laptop);
            assert_eq!(likely, scale, "{pixels:?} on {millimetres:?}");
        }
    }

    #[test]
    fn windows_are_two_thirds_of_the_display() {
        for (pixels, scale, window) in [
            ((1920, 1080), 1.0, (1280.0, 720.0)),
            ((3840, 2160), 1.5, (1704.0, 960.0)),
            ((3840, 2160), 2.0, (1280.0, 720.0)),
            ((2880, 1800), 2.0, (960.0, 600.0)),
            // Not as wide, nor as tall, as the display would have them.
            ((3440, 1440), 1.0, (1920.0, 960.0)),
            ((1080, 1920), 1.0, (720.0, 720.0)),
            // 1.2 is not a round number to a computer.
            ((2304, 1296), 1.2, (1280.0, 720.0)),
        ] {
            let monitor = Monitor::new(pixels, scale);
            assert_eq!(monitor.window(), window.into(), "{pixels:?} at {scale}");
        }
    }

    #[test]
    fn a_window_can_fill_a_display() {
        for (pixels, scale, window) in [
            ((1920, 1080), 1.0, (1920.0, 1080.0)),
            ((1080, 1920), 1.0, (1080.0, 1920.0)),
            ((3840, 2160), 2.0, (1920.0, 1080.0)),
            ((2304, 1296), 1.2, (1920.0, 1080.0)),
            // 1706 and two thirds.
            ((2560, 1440), 1.5, (1707.0, 960.0)),
        ] {
            let monitor = Monitor::new(pixels, scale);
            assert_eq!(monitor.filled(), window.into(), "{pixels:?} at {scale}");
            let over = monitor.filled() * monitor.sharpest() - monitor.size * scale;
            assert!(over.min_element() > -0.5 && over.max_element() < scale);
        }
    }

    #[test]
    fn apps_draw_like_the_display_if_that_fits() {
        let monitor = Monitor::new((3840, 2160), 1.5);
        for (view, density) in [
            ((3840.0, 2160.0), 1.5),
            ((2700.0, 1540.0), 1.5),
            // Beside something else on the desktop.
            ((1920.0, 2160.0), 1.0),
            ((2400.0, 2160.0), 1.25),
            ((3840.0, 1200.0), 1.125),
            ((300.0, 200.0), 1.0),
        ] {
            assert_eq!(monitor.density(view.into()), density, "{view:?}");
        }
        // Every eighth makes for whole pixels.
        for eighths in 8..=24 {
            let pixels = monitor.window() * eighths as f32 / 8.0;
            assert_eq!(pixels, pixels.round());
        }
    }

    #[test]
    fn what_does_not_fit_the_picture_shrinks() {
        let view = vec2(1000.0, 1000.0);
        assert_eq!(shrunk(vec2(900.0, 500.0), view), 1.0);
        assert_eq!(shrunk(vec2(1900.0, 500.0), view), 0.5);
        assert_eq!(shrunk(vec2(500.0, 1880.0), view), 0.5);
    }

    #[test]
    fn what_fills_the_picture_shrinks_only_if_it_must() {
        let view = vec2(800.0, 500.0);
        assert_eq!(shrunk_to_fill(view, 1.0, view), 1.0);
        // 534 by 334 app pixels, drawn at 1.5.
        assert_eq!(shrunk_to_fill(vec2(801.0, 501.0), 1.5, view), 1.0);
        assert_eq!(shrunk_to_fill(vec2(300.0, 200.0), 1.0, view), 1.0);
        assert_eq!(shrunk_to_fill(vec2(1600.0, 500.0), 1.0, view), 0.5);
    }

    #[test]
    fn windows_fit_their_spots() {
        let (spot, usual) = (vec2(3.0, 2.0), vec2(1500.0, 750.0));
        let shown = |pixels: Vec2| pixels * metres_per_pixel(spot, usual, pixels);
        assert!((shown(usual) - vec2(3.0, 1.5)).length() < 1e-4);
        // At the scale of the usual one.
        assert!((shown(vec2(500.0, 250.0)) - vec2(1.0, 0.5)).length() < 1e-4);
        assert!((shown(vec2(1500.0, 3000.0)) - vec2(1.0, 2.0)).length() < 1e-4);
        assert!((shown(vec2(3000.0, 300.0)) - vec2(3.0, 0.3)).length() < 1e-4);
    }
}
