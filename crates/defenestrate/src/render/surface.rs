//! Flattening an app's window, subsurfaces and all, into one texture.
//!
//! Costs a copy whenever a window changes. In return every kind of buffer an
//! app can send looks the same to the scene, and the texture can have mipmaps,
//! without which distant text shimmers.

use anyhow::Result;
use glow::HasContext;
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, Color32F, Frame, Offscreen, Renderer,
            element::{
                Kind,
                surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            },
            gles::GlesTexture,
            glow::GlowRenderer,
            utils::draw_render_elements,
        },
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Physical, Rectangle, Size, Transform},
};
use std::sync::atomic::{AtomicU64, Ordering};

static VERSIONS: AtomicU64 = AtomicU64::new(1);

pub struct Flat {
    texture: GlesTexture,
    version: u64,
    size: Size<i32, Physical>,
}

impl Flat {
    pub fn id(&self) -> Option<glow::Texture> {
        std::num::NonZeroU32::new(self.texture.tex_id()).map(glow::NativeTexture)
    }

    /// Another number whenever there is something else on it.
    pub fn version(&self) -> u64 {
        self.version
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub scale: f32,
    /// Black where the app drew nothing, rather than see-through.
    pub opaque: bool,
}

/// Draw the `geometry` part of a surface, reusing `old` if it is still the
/// right size. `None` if the app has shown nothing yet.
pub fn flatten(
    renderer: &mut GlowRenderer,
    surface: &WlSurface,
    // Without its shadow or anything else outside the window proper.
    geometry: Rectangle<i32, Logical>,
    look: Look,
    old: Option<Flat>,
) -> Result<Option<Flat>> {
    let scale = f64::from(look.scale);
    if geometry.is_empty() {
        return Ok(None);
    }
    let size = geometry.size.to_f64().to_physical(scale).to_i32_round();
    let origin = geometry
        .loc
        .to_f64()
        .to_physical(scale)
        .to_i32_round()
        .upscale(-1);
    let elements: Vec<WaylandSurfaceRenderElement<GlowRenderer>> =
        render_elements_from_surface_tree(renderer, surface, origin, scale, 1.0, Kind::Unspecified);

    let mut flat = match old {
        Some(flat) if flat.size == size => flat,
        _ => Flat {
            texture: renderer.create_buffer(Fourcc::Abgr8888, (size.w, size.h).into())?,
            version: 0,
            size,
        },
    };
    flat.version = VERSIONS.fetch_add(1, Ordering::Relaxed);
    {
        let all = [Rectangle::from_size(size)];
        let mut target = renderer.bind(&mut flat.texture)?;
        let mut frame = renderer.render(&mut target, size, Transform::Normal)?;
        frame.clear(Color32F::new(0.0, 0.0, 0.0, look.opaque as u8 as f32), &all)?;
        draw_render_elements::<GlowRenderer, _, _>(&mut frame, scale, &elements, &all)?;
        // Drawing to the scene follows in the same context, so in order.
        let _ = frame.finish()?;
    }
    let id = flat.id();
    renderer.with_context(|gl| unsafe {
        gl.bind_texture(glow::TEXTURE_2D, id);
        smooth(gl);
        gl.bind_texture(glow::TEXTURE_2D, None);
    })?;
    Ok(Some(flat))
}

/// Give the bound texture mipmaps, and the best filtering there is.
///
/// # Safety
/// The context must be current, with a finished texture bound.
pub unsafe fn smooth(gl: &glow::Context) {
    unsafe {
        gl.generate_mipmap(glow::TEXTURE_2D);
        for (name, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
        }
        if gl
            .supported_extensions()
            .contains("GL_EXT_texture_filter_anisotropic")
        {
            gl.tex_parameter_f32(glow::TEXTURE_2D, glow::TEXTURE_MAX_ANISOTROPY_EXT, 8.0);
        }
    }
}
