//! Where pictures go and input comes from.

pub mod headless;
pub mod tty;
pub mod window;

/// Input, however it arrived. Key and button codes are the kernel's
/// (linux/input-event-codes.h).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Key {
        code: u32,
        pressed: bool,
    },
    /// Mouse movement in pixels, right and down.
    Motion {
        x: f64,
        y: f64,
    },
    Button {
        code: u32,
        pressed: bool,
    },
    /// Wheel notches, right and down.
    Scroll {
        x: f64,
        y: f64,
    },
    /// Input stopped coming: whatever was held no longer counts.
    Lost,
}
