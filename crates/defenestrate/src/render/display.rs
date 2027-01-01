//! The flat pictures on the other displays: a lawn, or the window over it.

use super::{
    Buffer, Scene, Target, blit, copied,
    cozy::{FRAME, HIGHLIGHT},
    crosshair, gl_err, leaf_edge,
    light::Light,
    mesh::{Colour, Mesh},
    outdoors::land,
    read,
    rolodex::Face,
};
use crate::displays::DisplayId;
use anyhow::{Result, anyhow};
use defenestrate_world::{outlook::Outlook, room::Quad};
use glam::{Mat4, Vec2, Vec3, vec2};
use glow::HasContext;

/// How wide the line around the picture is while you type in its window.
const EDGE: f32 = 3.0;

/// All there is to see on a display. One that equals the last needs no drawing.
#[derive(Debug, Default, PartialEq)]
#[cfg_attr(test, derive(Clone))]
pub struct Show {
    /// In pixels, as everything here.
    pub size: (i32, i32),
    pub outlook: Outlook,
    pub light: Light,
    /// The lowest first.
    pub sheets: Vec<Sheet>,
    pub faces: Vec<(Quad, Face)>,
    /// Where the mouse is, if you type in the window there.
    pub pointer: Option<Vec2>,
    /// Over all of it.
    pub dark: Option<Colour>,
}

impl Show {
    /// Whether there is nothing to see at all.
    pub fn black(&self) -> bool {
        self.dark.is_some_and(|dark| dark.1 >= 1.0)
    }
}

#[derive(Debug, PartialEq)]
#[cfg_attr(test, derive(Clone))]
pub struct Sheet {
    pub quad: Quad,
    pub texture: glow::Texture,
    /// Another number is another picture in the same texture.
    pub version: u64,
    pub framed: bool,
}

/// Part of the picture, from its top left.
pub fn flat(from: Vec2, size: Vec2) -> Quad {
    Quad {
        centre: (from + size / 2.0).extend(0.0),
        across: Vec3::X * size.x,
        down: Vec3::Y * size.y,
    }
}

/// What the scene keeps for a display.
#[derive(Default)]
pub struct Sight {
    lawn: Option<(glow::Texture, (i32, i32), Outlook, Light)>,
    picture: Option<Picture>,
}

struct Picture {
    size: (i32, i32),
    framebuffer: glow::Framebuffer,
    colour: glow::Renderbuffer,
}

impl Picture {
    unsafe fn new(gl: &glow::Context, size: (i32, i32)) -> Result<Picture> {
        unsafe {
            let colour = gl.create_renderbuffer().map_err(gl_err)?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(colour));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, size.0, size.1);
            let framebuffer = gl.create_framebuffer().map_err(gl_err)?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.framebuffer_renderbuffer(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::RENDERBUFFER,
                Some(colour),
            );
            match gl.check_framebuffer_status(glow::FRAMEBUFFER) {
                glow::FRAMEBUFFER_COMPLETE => Ok(Picture {
                    size,
                    framebuffer,
                    colour,
                }),
                status => Err(anyhow!("OpenGL: unusable framebuffer ({status:#x})")),
            }
        }
    }

    unsafe fn delete(self, gl: &glow::Context) {
        unsafe {
            gl.delete_framebuffer(self.framebuffer);
            gl.delete_renderbuffer(self.colour);
        }
    }
}

impl Scene {
    /// The lawn as this display sees it. Nothing there moves, so it is drawn only
    /// when the display is new or another size, or night falls. Leaves the light as
    /// it is outdoors.
    pub(super) unsafe fn lawn(
        &mut self,
        gl: &glow::Context,
        id: DisplayId,
        size: (i32, i32),
        outlook: Outlook,
        light: Light,
    ) -> Result<glow::Texture> {
        self.light = Light::DAY;
        // The lamps do not reach out there.
        let light = Light {
            warm: true,
            ..light
        };
        let sight = self.sights.entry(id).or_default();
        if let Some((texture, had, looked, by)) = sight.lawn
            && (had, looked, by) == (size, outlook, light)
        {
            return Ok(texture);
        }
        let old = sight.lawn.take();
        unsafe {
            if let Some((texture, ..)) = old {
                gl.delete_texture(texture);
            }
            if self.land.as_ref().is_none_or(|(_, by)| *by != light) {
                let mut mesh = Mesh::default();
                land(&mut mesh, light);
                let mut buffer = match self.land.take() {
                    Some((buffer, _)) => buffer,
                    None => Buffer::new(gl)?,
                };
                buffer.upload(gl, &mesh, glow::STATIC_DRAW);
                self.land = Some((buffer, light));
            }
            let target = Target::new(gl, size)?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.draw));
            gl.viewport(0, 0, size.0, size.1);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::BLEND);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.clear_color(0.56, 0.8, 0.92, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            let view = outlook.view_projection(vec2(size.0 as f32, size.1 as f32));
            self.set_view(gl, &view, true);
            if let Some((land, _)) = &self.land {
                land.draw(gl);
            }
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(target.draw));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(target.done));
            blit(gl, size);
            let texture = copied(gl, &target, size);
            target.delete(gl);
            let texture = texture?;
            self.sights.entry(id).or_default().lawn = Some((texture, size, outlook, light));
            Ok(texture)
        }
    }

    /// Draw the picture for a display.
    pub fn show(&mut self, gl: &glow::Context, id: DisplayId, show: &Show) -> Result<()> {
        let size = show.size;
        let view = vec2(size.0 as f32, size.1 as f32);
        unsafe {
            self.sweep(gl);
            let lawn = if show.black() {
                None
            } else {
                Some(self.lawn(gl, id, size, show.outlook, show.light)?)
            };
            self.light = show.light;
            self.paint_faces(gl, show.faces.iter().map(|(_, face)| face))?;
            let sight = self.sights.entry(id).or_default();
            if sight.picture.as_ref().is_none_or(|p| p.size != size) {
                if let Some(old) = sight.picture.take() {
                    old.delete(gl);
                }
                sight.picture = Some(Picture::new(gl, size)?);
            }
            let framebuffer = sight.picture.as_ref().map(|p| p.framebuffer);
            gl.bind_framebuffer(glow::FRAMEBUFFER, framebuffer);
            gl.viewport(0, 0, size.0, size.1);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func_separate(
                glow::SRC_ALPHA,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ZERO,
                glow::ONE,
            );
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);

            let whole = Mat4::orthographic_rh_gl(0.0, view.x, view.y, 0.0, -1.0, 1.0);
            self.draw_windows(gl, &whole, [(flat(Vec2::ZERO, view), lawn)].into_iter());
            for sheet in &show.sheets {
                if sheet.framed {
                    let mut frame = Mesh::default();
                    let edge = leaf_edge(&sheet.quad);
                    rectangle(&mut frame, &grown(&sheet.quad, edge), FRAME);
                    self.set_view(gl, &whole, false);
                    self.moving.upload(gl, &frame, glow::STREAM_DRAW);
                    self.moving.draw(gl);
                }
                let picture = (sheet.quad, Some(sheet.texture));
                self.draw_windows(gl, &whole, [picture].into_iter());
            }
            let faces = show.faces.iter().map(|(quad, face)| {
                let label = self.faces.get(face);
                (*quad, label.map(|label| label.texture))
            });
            self.draw_windows(gl, &whole, faces);
            if let Some(at) = show.pointer {
                let mut marks = Mesh::default();
                for (from, size) in [
                    (Vec2::ZERO, vec2(view.x, EDGE)),
                    (vec2(0.0, view.y - EDGE), vec2(view.x, EDGE)),
                    (Vec2::ZERO, vec2(EDGE, view.y)),
                    (vec2(view.x - EDGE, 0.0), vec2(EDGE, view.y)),
                ] {
                    rectangle(&mut marks, &flat(from, size), HIGHLIGHT);
                }
                marks.vertices.extend(crosshair(at).vertices);
                self.set_view(gl, &whole, false);
                self.moving.upload(gl, &marks, glow::STREAM_DRAW);
                self.moving.draw(gl);
            }
            if let Some(dark) = show.dark {
                self.cover(gl, &whole, view, dark);
            }

            // Smithay draws in this context too, and expects these.
            gl.bind_vertex_array(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.use_program(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        Ok(())
    }

    fn picture(&self, id: DisplayId) -> Option<&Picture> {
        self.sights.get(&id)?.picture.as_ref()
    }

    pub(super) fn display_picture(&self, id: DisplayId) -> Option<(glow::Framebuffer, (i32, i32))> {
        self.picture(id)
            .map(|picture| (picture.framebuffer, picture.size))
    }

    /// Copy a display's picture to the framebuffer now bound for drawing.
    pub fn present_display(&self, gl: &glow::Context, id: DisplayId) {
        if let Some(picture) = self.picture(id) {
            unsafe {
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(picture.framebuffer));
                blit(gl, picture.size);
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
            }
        }
    }

    /// The same as `Scene::read`, of a display.
    pub fn read_display(&self, gl: &glow::Context, id: DisplayId) -> Option<(u32, u32, Vec<u8>)> {
        let picture = self.picture(id)?;
        Some(unsafe { read(gl, picture.framebuffer, picture.size) })
    }

    /// It is gone. What was kept for it goes with the next picture.
    pub fn forget_display(&mut self, id: DisplayId) {
        self.gone.extend(self.sights.remove(&id));
    }

    /// Delete what nobody needs any more.
    pub(super) unsafe fn sweep(&mut self, gl: &glow::Context) {
        unsafe {
            for texture in self.scraps.borrow_mut().drain(..) {
                gl.delete_texture(texture);
            }
            for sight in self.gone.drain(..) {
                if let Some((texture, ..)) = sight.lawn {
                    gl.delete_texture(texture);
                }
                if let Some(picture) = sight.picture {
                    picture.delete(gl);
                }
            }
        }
    }
}

fn grown(quad: &Quad, by: f32) -> Quad {
    Quad {
        across: quad.across + Vec3::X * 2.0 * by,
        down: quad.down + Vec3::Y * 2.0 * by,
        ..*quad
    }
}

fn rectangle(m: &mut Mesh, quad: &Quad, colour: Colour) {
    let (across, down) = (quad.across / 2.0, quad.down / 2.0);
    let corners = [
        quad.centre - across - down,
        quad.centre + across - down,
        quad.centre + across + down,
        quad.centre - across + down,
    ];
    m.polygon(&corners, Vec3::Z, colour);
}
