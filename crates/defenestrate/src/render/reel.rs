//! Copies of the picture for the camcorder, at the size of its video and with
//! its lettering, fetched from the graphics card without waiting for it.

use super::{gl_err, lens::Lettering};
use crate::ticks;
use anyhow::{Result, anyhow};
use glow::HasContext;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// How many can be on their way.
const BUFFERS: usize = 3;
/// Between two of them, a little less than what the video shows.
pub const APART: Duration = Duration::from_millis(30);

/// A picture as rows of RGBA from the top, and when that was what you saw.
pub type Still = (Instant, Vec<u8>);

pub struct Reel {
    /// Of the video, whatever becomes of the window.
    pub size: (i32, i32),
    pub(super) framebuffer: glow::Framebuffer,
    colour: glow::Renderbuffer,
    free: Vec<glow::Buffer>,
    coming: VecDeque<(glow::Buffer, glow::Fence, Instant)>,
    last: Option<Instant>,
    /// Something was drawn that it has not seen.
    pub owed: bool,
    pub says: Lettering,
}

/// The largest video there is, and the smallest.
const LARGEST: (i32, i32) = (1920, 1080);
const SMALLEST: i32 = 16;

/// The size of the video of a window this large. Encoders want even numbers.
pub fn size_for((w, h): (i32, i32)) -> (i32, i32) {
    let shrink = |a: i32, b: i32| (b as f32 / a.max(1) as f32).min(1.0);
    let by = shrink(w, LARGEST.0).min(shrink(h, LARGEST.1));
    let side = |a: i32| ((a as f32 * by).round() as i32 & !1).max(SMALLEST);
    (side(w), side(h))
}

/// Where a picture goes in a video of another shape: its corner and its size.
fn fitted(from: (i32, i32), to: (i32, i32)) -> (i32, i32, i32, i32) {
    let by = (to.0 as f32 / from.0 as f32).min(to.1 as f32 / from.1 as f32);
    let (w, h) = (
        ((from.0 as f32 * by).round() as i32).min(to.0),
        ((from.1 as f32 * by).round() as i32).min(to.1),
    );
    ((to.0 - w) / 2, (to.1 - h) / 2, w, h)
}

impl Reel {
    /// Call with the context current, as for everything here.
    pub fn new(gl: &glow::Context, view: (i32, i32), says: Lettering) -> Result<Reel> {
        let size = size_for(view);
        unsafe {
            let framebuffer = gl.create_framebuffer().map_err(gl_err)?;
            let colour = gl.create_renderbuffer().map_err(gl_err)?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(colour));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, size.0, size.1);
            gl.framebuffer_renderbuffer(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::RENDERBUFFER,
                Some(colour),
            );
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_renderbuffer(glow::RENDERBUFFER, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            let mut reel = Reel {
                size,
                framebuffer,
                colour,
                free: Vec::new(),
                coming: VecDeque::new(),
                last: None,
                owed: false,
                says,
            };
            if status != glow::FRAMEBUFFER_COMPLETE {
                reel.delete(gl);
                return Err(anyhow!("OpenGL: no picture for the tape ({status:#x})"));
            }
            for _ in 0..BUFFERS {
                let buffer = gl.create_buffer().map_err(gl_err)?;
                gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(buffer));
                let bytes = size.0 * size.1 * 4;
                gl.buffer_data_size(glow::PIXEL_PACK_BUFFER, bytes, glow::STREAM_READ);
                reel.free.push(buffer);
            }
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            Ok(reel)
        }
    }

    /// Whether it wants the picture that is being drawn. If not, it asks for
    /// another soon.
    pub(super) fn ready(&mut self) -> bool {
        self.owed = self.early() || self.free.is_empty();
        !self.owed
    }

    /// Whether it got one just now.
    pub fn early(&self) -> bool {
        let since = |last| ticks::stamp().saturating_duration_since(last);
        self.last.is_some_and(|last| since(last) < APART)
    }

    /// Copy a finished picture, upside down so that its rows come from the top.
    /// What is written on it comes after this.
    pub(super) unsafe fn expose(
        &self,
        gl: &glow::Context,
        from: glow::Framebuffer,
        size: (i32, i32),
    ) {
        let (x, y, w, h) = fitted(size, self.size);
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            gl.viewport(0, 0, self.size.0, self.size.1);
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(from));
            let (colours, smooth) = (glow::COLOR_BUFFER_BIT, glow::LINEAR);
            gl.blit_framebuffer(0, 0, size.0, size.1, x, y + h, x + w, y, colours, smooth);
        }
    }

    /// Have it sent over.
    pub(super) unsafe fn send(&mut self, gl: &glow::Context) {
        let Some(buffer) = self.free.pop() else {
            return;
        };
        let now = ticks::stamp();
        self.last = Some(now);
        unsafe {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.framebuffer));
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(buffer));
            let (w, h) = self.size;
            let to = glow::PixelPackData::BufferOffset(0);
            gl.read_pixels(0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, to);
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            match gl.fence_sync(glow::SYNC_GPU_COMMANDS_COMPLETE, 0) {
                Ok(fence) => self.coming.push_back((buffer, fence, now)),
                Err(_) => self.free.push(buffer),
            }
        }
    }

    /// Those that have arrived, after waiting this long for each.
    pub fn collect(&mut self, gl: &glow::Context, patience: Duration) -> Vec<Still> {
        let mut stills = Vec::new();
        while let Some((buffer, fence, taken)) = self.coming.front().copied() {
            unsafe {
                let wait = patience.as_nanos() as i32;
                let state = gl.client_wait_sync(fence, glow::SYNC_FLUSH_COMMANDS_BIT, wait);
                if state == glow::TIMEOUT_EXPIRED {
                    break;
                }
                self.coming.pop_front();
                gl.delete_sync(fence);
                gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(buffer));
                let bytes = self.size.0 * self.size.1 * 4;
                let read = glow::MAP_READ_BIT;
                let from = gl.map_buffer_range(glow::PIXEL_PACK_BUFFER, 0, bytes, read);
                if !from.is_null() {
                    // SAFETY: that many bytes are mapped, and the card is done
                    // writing them.
                    let still = std::slice::from_raw_parts(from, bytes as usize).to_vec();
                    stills.push((taken, still));
                    gl.unmap_buffer(glow::PIXEL_PACK_BUFFER);
                }
                gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
                self.free.push(buffer);
            }
        }
        stills
    }

    pub fn delete(self, gl: &glow::Context) {
        unsafe {
            gl.delete_framebuffer(self.framebuffer);
            gl.delete_renderbuffer(self.colour);
            for (buffer, fence, _) in self.coming {
                gl.delete_sync(fence);
                gl.delete_buffer(buffer);
            }
            for buffer in self.free {
                gl.delete_buffer(buffer);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_is_even_and_not_too_large() {
        assert_eq!(size_for((1920, 1080)), (1920, 1080));
        assert_eq!(size_for((3840, 2160)), (1920, 1080));
        assert_eq!(size_for((1281, 801)), (1280, 800));
        assert_eq!(size_for((1000, 3000)), (360, 1080));
        assert_eq!(size_for((1, 1)), (16, 16));
    }

    #[test]
    fn a_window_of_another_shape_gets_black_bars() {
        assert_eq!(fitted((1280, 800), (1280, 800)), (0, 0, 1280, 800));
        assert_eq!(fitted((800, 800), (1280, 800)), (240, 0, 800, 800));
        assert_eq!(fitted((2560, 800), (1280, 800)), (0, 200, 1280, 400));
    }
}
