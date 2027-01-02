//! Drawing the world with OpenGL ES 3, in the context Smithay's renderer owns.

pub mod antenna;
pub mod beeper;
pub mod boom;
pub mod buds;
pub mod clerk;
pub mod clipboard;
pub mod clock;
pub mod coffee;
pub mod console;
pub mod cozy;
pub mod display;
mod dots;
pub mod flying;
pub mod folder;
pub mod gun;
pub mod hands;
pub mod home;
pub mod ladder;
pub mod lens;
pub mod lift;
pub mod light;
pub mod map;
pub mod matches;
pub mod mesh;
mod outdoors;
pub mod porch;
pub mod reel;
pub mod rolodex;
pub mod roof;
pub mod servers;
pub mod surface;
pub mod text;
pub mod trash;
pub mod walkman;

use crate::{displays::DisplayId, doze::DARK};
use anyhow::{Context, Result, anyhow};
use defenestrate_world::{
    camera::Camera,
    outlook::Outlook,
    room::{Place, Quad, Room},
};
use flying::{Flyer, Front};
use glam::{Mat4, Vec2, Vec3, vec2, vec3};
use glow::HasContext;
use light::Light;
use mesh::{Colour, Mesh, Vertex, rgb};
use reel::Reel;
use rolodex::{Face, Painter};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use text::{Text, Writer};

const SAMPLES: i32 = 4;
/// How far a hung window stands out from the wall, and its frame from that.
pub const HANG: f32 = 0.03;
pub const FRAME: f32 = 0.06;

const COLOUR_VERTEX: &str = "#version 300 es
layout(location = 0) in vec3 at;
layout(location = 1) in vec3 normal;
layout(location = 2) in vec4 colour;
uniform mat4 view;
uniform bool lit;
uniform vec3 lamps;
flat out vec4 shade;
void main() {
    // One soft light, from above and a little behind your left shoulder.
    float facing = dot(normal, normalize(vec3(-0.35, 0.8, 0.5)));
    float light = lit ? 0.96 + 0.07 * facing : 1.0;
    shade = vec4(min(colour.rgb * light, 1.0) * lamps, colour.a);
    gl_Position = view * vec4(at, 1.0);
}";
const COLOUR_FRAGMENT: &str = "#version 300 es
precision mediump float;
flat in vec4 shade;
out vec4 colour;
void main() { colour = shade; }";

const WINDOW_VERTEX: &str = "#version 300 es
uniform mat4 view;
uniform vec3 corner;
uniform vec3 across;
uniform vec3 down;
out highp vec2 uv;
void main() {
    uv = vec2(gl_VertexID & 1, gl_VertexID >> 1);
    gl_Position = view * vec4(corner + across * uv.x + down * uv.y, 1.0);
}";
// The bias keeps text a touch sharper at a distance than plain mipmapping.
const WINDOW_FRAGMENT: &str = "#version 300 es
precision mediump float;
uniform sampler2D image;
uniform float shown;
uniform vec3 lamps;
in highp vec2 uv;
out vec4 colour;
void main() {
    // A photo that is still coming up starts out dark and green.
    colour = mix(vec4(0.14, 0.15, 0.12, 1.0), texture(image, uv, -0.35), shown);
    colour.rgb *= lamps;
    // Or what is behind the corners of a folder would not show there.
    if (colour.a < 0.01) discard;
}";

const LABEL_FRAGMENT: &str = "#version 300 es
precision mediump float;
uniform sampler2D image;
uniform vec3 paper;
uniform vec3 ink;
uniform vec3 marker;
uniform vec3 lamps;
in highp vec2 uv;
out vec4 colour;
void main() {
    vec2 on = texture(image, uv, -0.35).rg;
    colour = vec4(mix(mix(paper, marker, on.g), ink, on.r) * lamps, 1.0);
}";

/// How a window stands out from the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    None,
    /// Under the crosshair: a click would select it.
    Aimed,
    /// Has the keyboard.
    Focused,
}

/// An app window to draw.
#[derive(Debug, PartialEq)]
pub struct Pane {
    pub place: Place,
    /// Missing until the app has drawn something.
    pub texture: Option<glow::Texture>,
    pub mark: Mark,
}

/// The view of the lawn on a monitor.
#[derive(Debug, PartialEq)]
pub struct Lawn {
    pub display: DisplayId,
    /// That of the display, in pixels.
    pub size: (i32, i32),
    pub outlook: Outlook,
    pub quad: Quad,
}

/// An app's picture that hangs on no wall, and may be partly see-through.
#[derive(Debug, PartialEq)]
pub struct Leaf {
    pub quad: Quad,
    pub texture: Option<glow::Texture>,
    pub framed: bool,
}

/// The picture on a photo.
#[derive(Debug, PartialEq)]
pub struct Print {
    pub quad: Quad,
    pub texture: glow::Texture,
    /// How far it has come up, from 0 to 1.
    pub shown: f32,
    /// What the light left of its colours when it was taken.
    pub taken: Vec3,
}

/// Textures nobody needs any more. They can only go while drawing.
type Scraps = Rc<RefCell<Vec<glow::Texture>>>;

/// A picture that was kept, for as long as this is.
pub struct Kept {
    pub texture: glow::Texture,
    pub shape: Vec2,
    /// What the light had left of its colours.
    pub light: Vec3,
    scraps: Scraps,
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.scraps.borrow_mut().push(self.texture);
    }
}

/// A label in the world, or on the screen.
#[derive(Debug, PartialEq)]
pub struct Sign {
    pub text: Text,
    pub centre: Vec3,
    /// How much of it is to the left of `centre`: half, unless it lines up
    /// with others.
    pub before: f32,
    /// The way its text runs, as long as one of its pixels.
    pub right: Vec3,
    pub down: Vec3,
    pub paper: Colour,
    pub ink: Colour,
    /// The marker pen's colour.
    pub marker: Colour,
}

impl Sign {
    /// Of its first line, in pixels.
    pub fn height(&self) -> f32 {
        self.text.lines.first().map_or(0.0, |line| line.1.into())
    }

    /// Hung flat on a wall, with `density` pixels to the metre.
    pub fn hung(text: Text, on: &Place, density: f32) -> Sign {
        Sign {
            text,
            centre: on.centre,
            before: 0.5,
            right: on.right() / density,
            down: -Vec3::Y / density,
            paper: cozy::CREAM,
            ink: cozy::INK,
            marker: cozy::CREAM,
        }
    }
}

/// Everything in a picture that is not the room itself.
#[derive(Default, Debug, PartialEq)]
pub struct Contents {
    /// You are not in the room at all, so leave it out.
    pub outside: bool,
    /// What falls on all of it but what `shines` and the veil.
    pub light: Light,
    /// Like the room's own shapes that its lamps do not light.
    pub shining: Mesh,
    pub panes: Vec<Pane>,
    /// The farthest first.
    pub leaves: Vec<Leaf>,
    pub prints: Vec<Print>,
    /// What is on its way out of the real window.
    pub flying: Vec<Flyer>,
    /// How far the real window is open for it, from 0 to 1. Not for the home room's,
    /// which always is.
    pub ajar: f32,
    pub signs: Vec<Sign>,
    /// Cards, and where they are.
    pub faces: Vec<(Quad, Face)>,
    /// Things that move, lit like the room.
    pub props: Mesh,
    /// Steam, which is see-through and before all else in the room.
    pub steam: Mesh,
    /// Outlines other than the panes' own.
    pub marks: Vec<(Place, Mark)>,
    /// The same for what is on a monitor: small, and seen from up close.
    pub rims: Vec<(Place, Mark)>,
    pub lawns: Vec<Lawn>,
    /// The windows on the monitors, in front of those.
    pub screens: Vec<(Quad, Option<glow::Texture>)>,
    /// On the screen, in pixels from its top left.
    pub captions: Vec<Sign>,
    /// The same for shapes, below the captions. The camcorder sees none of this.
    pub overlay: Mesh,
    pub pointer: Option<Vec2>,
    /// The room goes dark, but for what is lit in it.
    pub night: Option<Night>,
    /// Over everything but the captions.
    pub veil: Option<Colour>,
    /// Black closes in from all sides: how far it is still open, from 1 to 0.
    pub iris: Option<f32>,
    /// The mic that hangs in front of you. The camcorder sees no names on it.
    pub boom: Option<boom::Boom>,
    /// Pam's clipboard. The camcorder sees only a blank page on it.
    pub slip: Option<clerk::Board>,
    /// Your eyelids, over all but the captions: how open they are, from 1 to 0. The
    /// camcorder has none.
    pub lids: Option<f32>,
}

/// What you still see when the lights are low.
#[derive(Default, Debug, PartialEq)]
pub struct Night {
    pub shade: Colour,
    pub props: Mesh,
    pub signs: Vec<Sign>,
}

struct Label {
    texture: glow::Texture,
    size: Vec2,
    used: bool,
}

/// Labels kept for next time, beyond those in use.
const SPARE_LABELS: usize = 256;
/// The same for cards, which are much larger.
const SPARE_FACES: usize = 24;

struct Target {
    size: (i32, i32),
    /// Drawn to: multisampled, with depth.
    draw: glow::Framebuffer,
    draw_colour: glow::Renderbuffer,
    draw_depth: glow::Renderbuffer,
    /// The finished picture.
    done: glow::Framebuffer,
    done_colour: glow::Renderbuffer,
}

pub struct Scene {
    colour: glow::Program,
    window: glow::Program,
    label: glow::Program,
    writer: Writer,
    labels: HashMap<Text, Label>,
    painter: Painter,
    faces: HashMap<Face, Label>,
    room: Buffer,
    /// What in it the lamps do not light.
    shining: Buffer,
    /// What is outside of its window.
    view: Buffer,
    /// That window, if the view is only painted on it.
    painted: Option<Place>,
    /// The light that those are made for.
    made_for: Light,
    /// What falls on what is drawn now.
    light: Light,
    /// How much of that is left for it, from 0 to 1.
    dim: f32,
    /// Rebuilt every frame: frames, outlines, the crosshair.
    moving: Buffer,
    /// For quads made in the vertex shader, which read no buffer.
    empty: glow::VertexArray,
    target: Option<Target>,
    scraps: Scraps,
    /// What the other displays show.
    sights: HashMap<DisplayId, display::Sight>,
    /// The same of those that are gone.
    gone: Vec<display::Sight>,
    /// All there is to see from an empty one, once that has been needed.
    land: Option<(Buffer, Light)>,
}

struct Buffer {
    array: glow::VertexArray,
    vertices: glow::Buffer,
    count: i32,
}

fn gl_err(message: String) -> anyhow::Error {
    anyhow!("OpenGL: {message}")
}

impl Buffer {
    unsafe fn new(gl: &glow::Context) -> Result<Buffer> {
        unsafe {
            let array = gl.create_vertex_array().map_err(gl_err)?;
            let vertices = gl.create_buffer().map_err(gl_err)?;
            gl.bind_vertex_array(Some(array));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertices));
            let stride = size_of::<Vertex>() as i32;
            for (index, floats, offset) in [(0, 3, 0), (1, 3, 12), (2, 4, 24)] {
                gl.enable_vertex_attrib_array(index);
                gl.vertex_attrib_pointer_f32(index, floats, glow::FLOAT, false, stride, offset);
            }
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            Ok(Buffer {
                array,
                vertices,
                count: 0,
            })
        }
    }

    unsafe fn upload(&mut self, gl: &glow::Context, mesh: &Mesh, usage: u32) {
        let vertices = &mesh.vertices;
        // SAFETY: Vertex is repr(C) and all floats, so it has no padding.
        let bytes = unsafe {
            std::slice::from_raw_parts(vertices.as_ptr().cast::<u8>(), size_of_val(&vertices[..]))
        };
        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vertices));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, usage);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
        self.count = vertices.len() as i32;
    }

    unsafe fn draw(&self, gl: &glow::Context) {
        unsafe {
            gl.bind_vertex_array(Some(self.array));
            gl.draw_arrays(glow::TRIANGLES, 0, self.count);
        }
    }
}

unsafe fn program(gl: &glow::Context, vertex: &str, fragment: &str) -> Result<glow::Program> {
    unsafe {
        let program = gl.create_program().map_err(gl_err)?;
        for (kind, source) in [
            (glow::VERTEX_SHADER, vertex),
            (glow::FRAGMENT_SHADER, fragment),
        ] {
            let shader = gl.create_shader(kind).map_err(gl_err)?;
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                return Err(gl_err(gl.get_shader_info_log(shader)));
            }
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(gl_err(gl.get_program_info_log(program)));
        }
        Ok(program)
    }
}

impl Target {
    unsafe fn new(gl: &glow::Context, size: (i32, i32)) -> Result<Target> {
        let (w, h) = size;
        let attach = |samples, format, point| unsafe {
            let buffer = gl.create_renderbuffer().map_err(gl_err)?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(buffer));
            gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, samples, format, w, h);
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, point, glow::RENDERBUFFER, Some(buffer));
            Ok::<_, anyhow::Error>(buffer)
        };
        let framebuffer = || unsafe {
            let framebuffer = gl.create_framebuffer().map_err(gl_err)?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            Ok::<_, anyhow::Error>(framebuffer)
        };
        let check = || unsafe {
            match gl.check_framebuffer_status(glow::FRAMEBUFFER) {
                glow::FRAMEBUFFER_COMPLETE => Ok(()),
                status => Err(anyhow!("OpenGL: unusable framebuffer ({status:#x})")),
            }
        };
        let draw = framebuffer()?;
        let draw_colour = attach(SAMPLES, glow::RGBA8, glow::COLOR_ATTACHMENT0)?;
        let draw_depth = attach(SAMPLES, glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT)?;
        check()?;
        let done = framebuffer()?;
        let done_colour = attach(0, glow::RGBA8, glow::COLOR_ATTACHMENT0)?;
        check()?;
        Ok(Target {
            size,
            draw,
            draw_colour,
            draw_depth,
            done,
            done_colour,
        })
    }

    unsafe fn delete(self, gl: &glow::Context) {
        unsafe {
            gl.delete_framebuffer(self.draw);
            gl.delete_framebuffer(self.done);
            for buffer in [self.draw_colour, self.draw_depth, self.done_colour] {
                gl.delete_renderbuffer(buffer);
            }
        }
    }
}

impl Scene {
    /// Call with the renderer's context current, as for everything here.
    pub fn new(gl: &glow::Context) -> Result<Scene> {
        unsafe {
            Ok(Scene {
                colour: program(gl, COLOUR_VERTEX, COLOUR_FRAGMENT).context("colour shader")?,
                window: program(gl, WINDOW_VERTEX, WINDOW_FRAGMENT).context("window shader")?,
                label: program(gl, WINDOW_VERTEX, LABEL_FRAGMENT).context("label shader")?,
                writer: Writer::new(),
                labels: HashMap::new(),
                painter: Painter::new(),
                faces: HashMap::new(),
                room: Buffer::new(gl)?,
                shining: Buffer::new(gl)?,
                view: Buffer::new(gl)?,
                painted: None,
                made_for: Light::DAY,
                light: Light::DAY,
                dim: 1.0,
                moving: Buffer::new(gl)?,
                empty: gl.create_vertex_array().map_err(gl_err)?,
                target: None,
                scraps: Scraps::default(),
                sights: HashMap::new(),
                gone: Vec::new(),
                land: None,
            })
        }
    }

    pub fn enter(&mut self, gl: &glow::Context, room: &Room, light: Light) {
        let shapes = cozy::room(room, light);
        unsafe {
            self.room.upload(gl, &shapes.inside, glow::STATIC_DRAW);
            self.shining.upload(gl, &shapes.shining, glow::STATIC_DRAW);
            self.view.upload(gl, &shapes.view, glow::STATIC_DRAW);
        }
        let painted = room.home.is_none() && !room.is_roof();
        self.painted = painted.then_some(room.outside);
        self.made_for = light;
    }

    /// The same room, if its light has changed since.
    pub fn relight(&mut self, gl: &glow::Context, room: &Room, light: Light) {
        if self.made_for != light {
            self.enter(gl, room, light);
        }
    }

    pub fn draw(
        &mut self,
        gl: &glow::Context,
        size: (i32, i32),
        camera: &Camera,
        contents: &Contents,
        film: Option<&mut Reel>,
    ) -> Result<()> {
        let Contents { panes, .. } = contents;
        unsafe {
            self.sweep(gl);
            self.write_labels(gl, contents)?;
            let tag = contents.boom.as_ref().and_then(boom::Boom::face);
            let slip = contents.slip.as_ref().map(clerk::Board::face);
            let faces = contents.faces.iter().map(|(_, face)| face);
            let flying = contents.flying.iter().filter_map(|f| f.front.face());
            self.paint_faces(gl, faces.chain(flying).chain(&tag).chain(&slip))?;
            let mut lawns = Vec::new();
            for lawn in &contents.lawns {
                let texture =
                    self.lawn(gl, lawn.display, lawn.size, lawn.outlook, contents.light)?;
                lawns.push((lawn.quad, Some(texture)));
            }
            if self.target.as_ref().is_none_or(|t| t.size != size) {
                if let Some(old) = self.target.take() {
                    old.delete(gl);
                }
                self.target = Some(Target::new(gl, size)?);
            }
            let target = self.target.as_ref().expect("made above");
            let (draw, done) = (target.draw, target.done);
            let view_size = vec2(size.0 as f32, size.1 as f32);
            let view = camera.view_projection(view_size);

            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(draw));
            gl.viewport(0, 0, size.0, size.1);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::CULL_FACE);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.enable(glow::BLEND);
            // The picture's own alpha stays 1, or the desktop outside shows
            // through anything translucent.
            gl.blend_func_separate(
                glow::SRC_ALPHA,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ZERO,
                glow::ONE,
            );
            gl.clear_color(0.95, 0.9, 0.8, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);

            self.light = Light::DAY;
            self.set_view(gl, &view, true);
            if !contents.outside {
                self.view.draw(gl);
                self.fly(gl, &view, camera.at, contents);
                self.light = Light::DAY;
                self.set_view(gl, &view, true);
                self.shining.draw(gl);
            }
            self.moving.upload(gl, &contents.shining, glow::STREAM_DRAW);
            self.moving.draw(gl);
            self.light = contents.light;
            self.set_view(gl, &view, true);
            if !contents.outside {
                self.room.draw(gl);
            }

            self.moving.upload(gl, &contents.props, glow::STREAM_DRAW);
            self.moving.draw(gl);
            let mut frames = Mesh::default();
            for pane in panes {
                let place = pane.place;
                frames.frame(&place, FRAME, HANG + 0.03, cozy::FRAME);
                if pane.texture.is_none() {
                    frames.fill(&place.raised(HANG), rgb(0x16181d));
                }
            }
            if let Some(window) = self.painted.filter(|_| !contents.outside)
                && contents.ajar <= 0.0
            {
                cozy::crossbars(&mut frames, &window);
            }
            for leaf in contents.leaves.iter().filter(|l| l.framed) {
                backing(&mut frames, &leaf.quad, leaf_edge(&leaf.quad));
            }
            self.moving.upload(gl, &frames, glow::STREAM_DRAW);
            self.moving.draw(gl);

            let mut marks = Mesh::default();
            for pane in panes {
                outline(&mut marks, &pane.place, pane.mark, HUNG);
            }
            for (place, mark) in &contents.marks {
                outline(&mut marks, place, *mark, HUNG);
            }
            for (place, mark) in &contents.rims {
                let edge = match mark {
                    Mark::Focused => SAT_AT,
                    _ => ON_DESK,
                };
                outline(&mut marks, place, *mark, edge);
            }
            self.set_view(gl, &view, false);
            self.moving.upload(gl, &marks, glow::STREAM_DRAW);
            self.moving.draw(gl);

            let hung = panes
                .iter()
                .map(|pane| (pane.place.raised(HANG).quad(), pane.texture));
            self.draw_windows(gl, &view, hung);
            self.draw_windows(gl, &view, lawns.into_iter());
            self.draw_windows(gl, &view, contents.screens.iter().copied());
            self.draw_labels(gl, &view, &contents.signs);
            let faces = contents.faces.iter().map(|(quad, face)| {
                let label = self.faces.get(face);
                (*quad, label.map(|label| label.texture))
            });
            self.draw_windows(gl, &view, faces);
            let leaves = contents.leaves.iter().map(|l| (l.quad, l.texture));
            self.draw_windows(gl, &view, leaves);
            for print in &contents.prints {
                self.draw_print(gl, &view, self.light.on(false), print);
            }
            if !contents.steam.vertices.is_empty() {
                self.set_view(gl, &view, true);
                self.moving.upload(gl, &contents.steam, glow::STREAM_DRAW);
                self.moving.draw(gl);
            }

            gl.disable(glow::DEPTH_TEST);
            let flat = Mat4::orthographic_rh_gl(0.0, size.0 as f32, size.1 as f32, 0.0, -1.0, 1.0);
            if let Some(night) = &contents.night {
                self.cover(gl, &flat, view_size, night.shade);
                self.set_view(gl, &view, false);
                self.moving.upload(gl, &night.props, glow::STREAM_DRAW);
                self.moving.draw(gl);
                self.draw_labels(gl, &view, &night.signs);
            }
            if let Some(veil) = contents.veil {
                // This is in your eyes, wherever it comes from.
                self.light = Light::DAY;
                self.cover(gl, &flat, view_size, veil);
                self.light = contents.light;
            }
            if let Some(open) = contents.iris {
                self.set_view(gl, &flat, false);
                self.moving
                    .upload(gl, &iris(view_size, open), glow::STREAM_DRAW);
                self.moving.draw(gl);
            }
            if let Some(boom) = &contents.boom {
                self.draw_boom(gl, &view, boom, contents.light);
            }
            if let Some(board) = &contents.slip {
                self.draw_board(gl, &flat, view_size, board, contents.light);
            }
            if let Some(reel) = film
                && reel.ready()
            {
                self.film(gl, reel);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(draw));
                gl.viewport(0, 0, size.0, size.1);
            }
            if let Some(boom) = &contents.boom {
                self.write_tag(gl, &view, boom, contents.light);
            }
            if let Some(board) = &contents.slip {
                self.write_slip(gl, &flat, board, contents.light);
            }
            if !contents.overlay.vertices.is_empty() {
                self.set_view(gl, &flat, false);
                self.moving.upload(gl, &contents.overlay, glow::STREAM_DRAW);
                self.moving.draw(gl);
            }
            if let Some(open) = contents.lids {
                self.set_view(gl, &flat, false);
                self.moving
                    .upload(gl, &lids(view_size, open), glow::STREAM_DRAW);
                self.moving.draw(gl);
            }
            self.draw_labels(gl, &flat, &contents.captions);
            if let Some(at) = contents.pointer {
                self.set_view(gl, &flat, false);
                self.moving.upload(gl, &crosshair(at), glow::STREAM_DRAW);
                self.moving.draw(gl);
            }

            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(draw));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(done));
            blit(gl, size);

            // Smithay draws in this context too, and expects these.
            gl.disable(glow::DEPTH_TEST);
            gl.bind_vertex_array(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.use_program(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        Ok(())
    }

    /// Draw what flies out of the window, right after the view. That may only be painted
    /// on the wall, and then what has left is in front of all of it, but behind
    /// everything in the room. So the opening cuts it off.
    unsafe fn fly(&mut self, gl: &glow::Context, view: &Mat4, eye: Vec3, contents: &Contents) {
        let window = self.painted.filter(|_| contents.ajar > 0.0);
        if contents.flying.is_empty() && window.is_none() {
            return;
        }
        let mut mesh = Mesh::default();
        for flyer in &contents.flying {
            flying::body(&mut mesh, &flyer.solid, contents.light);
        }
        let mut glass = Mesh::default();
        for flyer in &contents.flying {
            flying::glint(&mut glass, &flyer.solid, eye);
        }
        if let Some(window) = window {
            flying::sashes(&mut glass, &window, contents.ajar, contents.light);
        }
        unsafe {
            if self.painted.is_some() {
                gl.clear(glow::DEPTH_BUFFER_BIT);
                self.draw_flying(gl, view, contents, [&mesh, &glass]);
                // Back to what the room is drawn around.
                gl.clear(glow::DEPTH_BUFFER_BIT);
                gl.color_mask(false, false, false, false);
                self.set_view(gl, view, false);
                self.view.draw(gl);
                gl.color_mask(true, true, true, true);
                // And what is still on this side of the glass.
                glass.vertices.clear();
                for flyer in &contents.flying {
                    flying::glint(&mut glass, &flyer.solid, eye);
                }
            }
            self.draw_flying(gl, view, contents, [&mesh, &glass]);
        }
    }

    unsafe fn draw_flying(
        &mut self,
        gl: &glow::Context,
        view: &Mat4,
        contents: &Contents,
        [bodies, glass]: [&Mesh; 2],
    ) {
        unsafe {
            // They know themselves how much light there is where they are.
            self.light = Light::DAY;
            self.set_view(gl, view, false);
            self.moving.upload(gl, bodies, glow::STREAM_DRAW);
            self.moving.draw(gl);
            for Flyer { solid, front } in &contents.flying {
                let light = front.light(contents.light, solid.outdoors);
                let texture = match front {
                    Front::Mug => continue,
                    Front::Window(texture) => *texture,
                    Front::Face(face) | Front::Keepsake(face, _) => {
                        self.faces.get(face).map(|label| label.texture)
                    }
                };
                self.draw_pictures(gl, view, light, [(solid.quad, texture)].into_iter());
                if let Front::Keepsake(_, Some(print)) = front {
                    self.draw_print(gl, view, light, print);
                }
            }
            self.set_view(gl, view, false);
            self.moving.upload(gl, glass, glow::STREAM_DRAW);
            self.moving.draw(gl);
        }
    }

    /// Give the camcorder what is drawn so far, with its lettering on it.
    unsafe fn film(&mut self, gl: &glow::Context, reel: &mut Reel) {
        let Some(target) = &self.target else {
            return;
        };
        let (w, h) = reel.size;
        unsafe {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(target.draw));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(target.done));
            blit(gl, target.size);
            reel.expose(gl, target.done, target.size);
            let size = vec2(w as f32, h as f32);
            let mut mesh = Mesh::default();
            lens::lettering(&mut mesh, size, &reel.says);
            // Its rows come from the top.
            let flat = Mat4::orthographic_rh_gl(0.0, size.x, 0.0, size.y, -1.0, 1.0);
            self.set_view(gl, &flat, false);
            self.moving.upload(gl, &mesh, glow::STREAM_DRAW);
            self.moving.draw(gl);
            reel.send(gl);
        }
    }

    /// The whole picture in one colour, more or less.
    unsafe fn cover(&mut self, gl: &glow::Context, flat: &Mat4, size: Vec2, colour: Colour) {
        let mut veil = Mesh::default();
        let corners = [Vec2::ZERO, vec2(size.x, 0.0), size, vec2(0.0, size.y)];
        veil.polygon(&corners.map(|at| at.extend(0.0)), Vec3::Z, colour);
        unsafe {
            self.set_view(gl, flat, false);
            self.moving.upload(gl, &veil, glow::STREAM_DRAW);
            self.moving.draw(gl);
        }
    }

    unsafe fn set_view(&self, gl: &glow::Context, view: &Mat4, lit: bool) {
        unsafe {
            gl.use_program(Some(self.colour));
            let at = gl.get_uniform_location(self.colour, "view");
            gl.uniform_matrix_4_f32_slice(at.as_ref(), false, &view.to_cols_array());
            let at = gl.get_uniform_location(self.colour, "lit");
            gl.uniform_1_i32(at.as_ref(), lit as i32);
            self.shine(gl, self.colour, self.light.on(lit));
        }
    }

    /// Tell this program, which is in use, what the light leaves of colours.
    unsafe fn shine(&self, gl: &glow::Context, program: glow::Program, v: Vec3) {
        unsafe {
            let v = v * self.dim;
            let at = gl.get_uniform_location(program, "lamps");
            gl.uniform_3_f32(at.as_ref(), v.x, v.y, v.z);
        }
    }

    /// Make textures for the labels in this picture that have none yet.
    unsafe fn write_labels(&mut self, gl: &glow::Context, contents: &Contents) -> Result<()> {
        for label in self.labels.values_mut() {
            label.used = false;
        }
        let lit = contents.night.iter().flat_map(|night| &night.signs);
        let signs = contents.signs.iter().chain(&contents.captions).chain(lit);
        for sign in signs {
            if let Some(label) = self.labels.get_mut(&sign.text) {
                label.used = true;
                continue;
            }
            let bitmap = self.writer.write(&sign.text);
            let size = (bitmap.width, bitmap.height);
            let texture = unsafe { upload(gl, size, glow::RG8, glow::RG, &bitmap.ink)? };
            let label = Label {
                texture,
                size: vec2(bitmap.width as f32, bitmap.height as f32),
                used: true,
            };
            self.labels.insert(sign.text.clone(), label);
        }
        if self.labels.len() > SPARE_LABELS {
            self.labels.retain(|_, label| {
                if !label.used {
                    unsafe { gl.delete_texture(label.texture) };
                }
                label.used
            });
        }
        Ok(())
    }

    /// The same for the cards.
    unsafe fn paint_faces<'a>(
        &mut self,
        gl: &glow::Context,
        faces: impl Iterator<Item = &'a Face>,
    ) -> Result<()> {
        for label in self.faces.values_mut() {
            label.used = false;
        }
        for face in faces {
            if let Some(label) = self.faces.get_mut(face) {
                label.used = true;
                continue;
            }
            let picture = self.painter.paint(&mut self.writer, face);
            let size = (picture.width() as i32, picture.height() as i32);
            let label = Label {
                texture: unsafe { upload(gl, size, glow::RGBA8, glow::RGBA, picture.data())? },
                size: vec2(size.0 as f32, size.1 as f32),
                used: true,
            };
            self.faces.insert(face.clone(), label);
        }
        let used = self.faces.values().filter(|label| label.used).count();
        let crowded = self.faces.len() > used + SPARE_FACES;
        self.faces.retain(|face, label| {
            // There may be a code on a slip, of which nothing is to stay.
            let stays = label.used || !(crowded || matches!(face, Face::Slip(_)));
            if !stays {
                unsafe { gl.delete_texture(label.texture) };
            }
            stays
        });
        Ok(())
    }

    unsafe fn draw_labels(&self, gl: &glow::Context, view: &Mat4, signs: &[Sign]) {
        unsafe {
            gl.use_program(Some(self.label));
            self.shine(gl, self.label, self.light.on(false));
            gl.bind_vertex_array(Some(self.empty));
            gl.active_texture(glow::TEXTURE0);
            let uniform = |name| gl.get_uniform_location(self.label, name);
            gl.uniform_matrix_4_f32_slice(uniform("view").as_ref(), false, &view.to_cols_array());
            gl.uniform_1_i32(uniform("image").as_ref(), 0);
            let set = |name, v: Vec3| gl.uniform_3_f32(uniform(name).as_ref(), v.x, v.y, v.z);
            for sign in signs {
                let Some(label) = self.labels.get(&sign.text) else {
                    continue;
                };
                gl.bind_texture(glow::TEXTURE_2D, Some(label.texture));
                let across = sign.right * label.size.x;
                let down = sign.down * label.size.y;
                set("corner", sign.centre - across * sign.before - down / 2.0);
                set("across", across);
                set("down", down);
                set("marker", sign.marker.rgb());
                set("paper", sign.paper.rgb());
                set("ink", sign.ink.rgb());
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
        }
    }

    unsafe fn draw_windows(
        &self,
        gl: &glow::Context,
        view: &Mat4,
        pictures: impl Iterator<Item = (Quad, Option<glow::Texture>)>,
    ) {
        unsafe { self.draw_pictures(gl, view, self.light.on(false), pictures) }
    }

    /// The same where the light leaves this much of colours.
    unsafe fn draw_pictures(
        &self,
        gl: &glow::Context,
        view: &Mat4,
        light: Vec3,
        pictures: impl Iterator<Item = (Quad, Option<glow::Texture>)>,
    ) {
        unsafe {
            gl.use_program(Some(self.window));
            self.shine(gl, self.window, light);
            gl.bind_vertex_array(Some(self.empty));
            gl.active_texture(glow::TEXTURE0);
            let uniform = |name| gl.get_uniform_location(self.window, name);
            gl.uniform_matrix_4_f32_slice(uniform("view").as_ref(), false, &view.to_cols_array());
            gl.uniform_1_i32(uniform("image").as_ref(), 0);
            gl.uniform_1_f32(uniform("shown").as_ref(), 1.0);
            let set = |name, v: Vec3| gl.uniform_3_f32(uniform(name).as_ref(), v.x, v.y, v.z);
            // Wayland's colours come already multiplied by their alpha.
            let blend = |source| {
                let keep = glow::ONE_MINUS_SRC_ALPHA;
                gl.blend_func_separate(source, keep, glow::ZERO, glow::ONE);
            };
            blend(glow::ONE);
            for (quad, texture) in pictures {
                let Some(texture) = texture else {
                    continue;
                };
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                set("corner", quad.centre - (quad.across + quad.down) / 2.0);
                set("across", quad.across);
                set("down", quad.down);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            blend(glow::SRC_ALPHA);
        }
    }

    unsafe fn draw_print(&self, gl: &glow::Context, view: &Mat4, light: Vec3, print: &Print) {
        unsafe {
            gl.use_program(Some(self.window));
            // Lamplight that is in the picture already does not fall on it again.
            let light = (light / print.taken).min(Vec3::ONE);
            self.shine(gl, self.window, light);
            gl.bind_vertex_array(Some(self.empty));
            gl.active_texture(glow::TEXTURE0);
            let uniform = |name| gl.get_uniform_location(self.window, name);
            let view = view.to_cols_array();
            gl.uniform_matrix_4_f32_slice(uniform("view").as_ref(), false, &view);
            gl.uniform_1_i32(uniform("image").as_ref(), 0);
            gl.uniform_1_f32(uniform("shown").as_ref(), print.shown);
            gl.bind_texture(glow::TEXTURE_2D, Some(print.texture));
            let quad = &print.quad;
            for (name, v) in [
                ("corner", quad.centre - (quad.across + quad.down) / 2.0),
                ("across", quad.across),
                ("down", quad.down),
            ] {
                gl.uniform_3_f32(uniform(name).as_ref(), v.x, v.y, v.z);
            }
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }

    /// A texture of the finished picture, not much larger than you will see it.
    pub fn keep(&self, gl: &glow::Context) -> Result<Kept> {
        const WIDEST: f32 = 1600.0;
        let target = self.target.as_ref().context("nothing drawn yet")?;
        let (w, h) = target.size;
        let by = (WIDEST / w as f32).min(1.0);
        let small = |side: i32| ((side as f32 * by) as i32).max(1);
        let (sw, sh) = (small(w), small(h));
        Ok(Kept {
            texture: unsafe { copied(gl, target, (sw, sh))? },
            shape: vec2(w as f32, h as f32),
            light: self.light.on(false),
            scraps: self.scraps.clone(),
        })
    }

    /// Copy the finished picture to the framebuffer now bound for drawing.
    pub fn present(&self, gl: &glow::Context) {
        if let Some(target) = &self.target {
            unsafe {
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(target.done));
                blit(gl, target.size);
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
            }
        }
    }

    /// The same for a buffer that a screen reads, which starts at the top. Of the
    /// finished picture, or that of another display.
    pub fn present_from_top(&self, gl: &glow::Context, id: Option<DisplayId>) {
        let finished = match id {
            None => self
                .target
                .as_ref()
                .map(|target| (target.done, target.size)),
            Some(id) => self.display_picture(id),
        };
        if let Some((framebuffer, (w, h))) = finished {
            unsafe {
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(framebuffer));
                let (colours, near) = (glow::COLOR_BUFFER_BIT, glow::NEAREST);
                gl.blit_framebuffer(0, 0, w, h, 0, h, w, 0, colours, near);
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
            }
        }
    }

    /// The finished picture as RGBA rows, from the bottom.
    pub fn read(&self, gl: &glow::Context) -> Option<(u32, u32, Vec<u8>)> {
        let target = self.target.as_ref()?;
        Some(unsafe { read(gl, target.done, target.size) })
    }
}

unsafe fn read(
    gl: &glow::Context,
    framebuffer: glow::Framebuffer,
    (w, h): (i32, i32),
) -> (u32, u32, Vec<u8>) {
    let mut rows = vec![0; (w * h * 4) as usize];
    unsafe {
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(framebuffer));
        gl.read_pixels(
            0,
            0,
            w,
            h,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelPackData::Slice(Some(&mut rows)),
        );
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
    }
    (w as u32, h as u32, rows)
}

/// A texture of a finished picture, at this size.
unsafe fn copied(
    gl: &glow::Context,
    target: &Target,
    (sw, sh): (i32, i32),
) -> Result<glow::Texture> {
    let (w, h) = target.size;
    unsafe {
        let texture = gl.create_texture().map_err(gl_err)?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.tex_storage_2d(
            glow::TEXTURE_2D,
            (sw.max(sh) as u32).ilog2() as i32 + 1,
            glow::RGBA8,
            sw,
            sh,
        );
        let framebuffer = gl.create_framebuffer().map_err(gl_err)?;
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(framebuffer));
        gl.framebuffer_texture_2d(
            glow::DRAW_FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(texture),
            0,
        );
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(target.done));
        // Upside down, as textures start at the top here.
        let (colours, soft) = (glow::COLOR_BUFFER_BIT, glow::LINEAR);
        gl.blit_framebuffer(0, 0, w, h, 0, sh, sw, 0, colours, soft);
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        gl.delete_framebuffer(framebuffer);
        surface::smooth(gl);
        gl.bind_texture(glow::TEXTURE_2D, None);
        Ok(texture)
    }
}

/// A PNG of what `Scene::read` gives.
pub fn png(w: u32, h: u32, rows: &[u8]) -> Result<Vec<u8>> {
    let mut from_top = Vec::with_capacity(rows.len());
    for row in rows.chunks_exact(w as usize * 4).rev() {
        from_top.extend_from_slice(row);
    }
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&from_top)?;
    Ok(file)
}

/// A texture of these pixels, with mipmaps.
unsafe fn upload(
    gl: &glow::Context,
    (width, height): (i32, i32),
    inside: u32,
    format: u32,
    pixels: &[u8],
) -> Result<glow::Texture> {
    unsafe {
        let texture = gl.create_texture().map_err(gl_err)?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            inside as i32,
            width,
            height,
            0,
            format,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(pixels)),
        );
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        surface::smooth(gl);
        gl.bind_texture(glow::TEXTURE_2D, None);
        Ok(texture)
    }
}

unsafe fn blit(gl: &glow::Context, (w, h): (i32, i32)) {
    unsafe {
        gl.blit_framebuffer(
            0,
            0,
            w,
            h,
            0,
            0,
            w,
            h,
            glow::COLOR_BUFFER_BIT,
            glow::NEAREST,
        );
    }
}

/// How wide the frame of a loose window is.
pub fn leaf_edge(quad: &Quad) -> f32 {
    quad.across.length().min(quad.down.length()) * 0.05
}

/// A wooden board just behind a loose window, sticking out as a frame.
pub fn backing(m: &mut Mesh, quad: &Quad, edge: f32) {
    let normal = quad.down.cross(quad.across).normalize_or_zero();
    let across = quad.across / 2.0 + quad.across.normalize_or_zero() * edge;
    let down = quad.down / 2.0 + quad.down.normalize_or_zero() * edge;
    let c = quad.centre - normal * edge * 0.1;
    let corners = [
        c - across - down,
        c + across - down,
        c + across + down,
        c - across + down,
    ];
    m.polygon(&corners, normal, cozy::FRAME);
}

/// How an outline is drawn, in metres.
#[derive(Clone, Copy)]
struct Edge {
    /// How far outside of its place it starts, and before it.
    out: f32,
    off: f32,
    width: f32,
    dash: f32,
}

const HUNG: Edge = Edge {
    out: FRAME,
    off: HANG + 0.035,
    width: 0.035,
    dash: 0.12,
};
/// On a monitor, as you see it from across the room.
const ON_DESK: Edge = Edge {
    out: 0.0,
    off: 0.004,
    width: 0.014,
    dash: 0.045,
};
/// The same when you sit at it.
const SAT_AT: Edge = Edge {
    out: 0.0,
    off: 0.001,
    width: 0.002,
    dash: 0.0,
};

fn outline(m: &mut Mesh, place: &Place, mark: Mark, edge: Edge) {
    let dash = match mark {
        Mark::None => return,
        Mark::Aimed => edge.dash,
        Mark::Focused => f32::INFINITY,
    };
    let width = edge.width;
    let place = place.raised(edge.off);
    let outer = place.size / 2.0 + edge.out + width / 2.0;
    // Two edges along the top and bottom, two up the sides.
    for (along, edge, length, offset) in [
        (place.right(), Vec3::Y, outer.x, outer.y),
        (Vec3::Y, place.right(), outer.y, outer.x),
    ] {
        let length = length + width / 2.0;
        for side in [-1.0, 1.0] {
            let mut from = -length;
            while from < length {
                let to = (from + dash).min(length);
                let middle = place.centre + edge * offset * side;
                let (a, b) = (middle + along * from, middle + along * to);
                let half = edge * width / 2.0;
                m.polygon(
                    &[a - half, b - half, b + half, a + half],
                    place.normal(),
                    cozy::HIGHLIGHT,
                );
                from = to + dash;
            }
        }
    }
}

/// Everything but a circle in the middle of the picture, in black.
fn iris(size: Vec2, open: f32) -> Mesh {
    const SIDES: i32 = 64;
    let mut m = Mesh::default();
    let corner = size.length() / 2.0;
    let point = |i: i32, r: f32| {
        let turn = Vec2::from_angle(i as f32 / SIDES as f32 * std::f32::consts::TAU);
        (size / 2.0 + turn * r).extend(0.0)
    };
    // Its sides cut the corners a little.
    let (inner, outer) = (corner * 1.01 * open, corner * 1.1);
    for i in 0..SIDES {
        let ring = [
            point(i, inner),
            point(i, outer),
            point(i + 1, outer),
            point(i + 1, inner),
        ];
        m.polygon(&ring, Vec3::Z, rgb(0x080614));
    }
    m
}

/// Your eyelids, closing on a line below the middle: the upper one does most of
/// the way. What is still to see between them goes dim.
fn lids(size: Vec2, open: f32) -> Mesh {
    const SIDES: i32 = 40;
    /// Where they meet, and where each is when open: at the sides, and how much
    /// farther in the middle. All as shares of the height.
    const MEET: f32 = 0.58;
    const UPPER: (f32, f32) = (-0.04, -0.22);
    const LOWER: (f32, f32) = (1.04, 0.18);
    let mut m = Mesh::default();
    let mut part = |edge: &dyn Fn(f32) -> f32, end: f32, alpha: f32| {
        for i in 0..SIDES {
            let [a, b] = [i, i + 1].map(|i| i as f32 / SIDES as f32);
            let at = |x: f32, y: f32| (vec2(x, y) * size).extend(0.0);
            let corners = [at(a, end), at(b, end), at(b, edge(b)), at(a, edge(a))];
            m.polygon(&corners, Vec3::Z, Colour(DARK, alpha));
        }
    };
    if open >= 1.0 {
        return m;
    }
    part(&|_| 1.0, 0.0, (1.0 - open) * 0.55);
    // Lashes: the edge is not sharp.
    for (soft, alpha) in [(0.035, 0.35), (0.018, 0.5), (0.0, 1.0)] {
        for ((side, bulge), end, soft) in [(UPPER, -0.01, soft), (LOWER, 1.01, -soft)] {
            let edge = |x: f32| {
                let away = side + bulge * (1.0 - (2.0 * x - 1.0).powi(2));
                MEET + (away - MEET) * open + soft
            };
            part(&edge, end, alpha);
        }
    }
    m
}

fn crosshair(at: Vec2) -> Mesh {
    let mut m = Mesh::default();
    let mut ring = |inner: f32, outer: f32, colour: Colour| {
        let point = |i: i32, r: f32| {
            let angle = i as f32 / 24.0 * std::f32::consts::TAU;
            vec3(at.x + angle.cos() * r, at.y + angle.sin() * r, 0.0)
        };
        for i in 0..24 {
            m.polygon(
                &[
                    point(i, inner),
                    point(i, outer),
                    point(i + 1, outer),
                    point(i + 1, inner),
                ],
                Vec3::Z,
                colour,
            );
        }
    };
    ring(3.5, 8.5, Colour(0x101018, 0.55));
    ring(4.5, 7.5, rgb(0xffffff));
    m
}

#[cfg(test)]
mod tests;
