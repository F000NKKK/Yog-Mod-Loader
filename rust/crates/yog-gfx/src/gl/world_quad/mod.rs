//! Reusable textured world geometry, independent of the mod's picture source.

use super::{Attrib, Buffer, ShaderProgram, Texture, VertexArray};
use crate::GfxContext;
use crate::core::{
    DataType, DrawMode, TEXTURED_QUAD_BYTES, TEXTURED_QUAD_VERTICES, TEXTURED_VERTEX_STRIDE,
    TEXTURED_VERTEX_UV_OFFSET,
};
use crate::graphics::Vec3;

const VERTEX_SHADER: &str = "#version 330 core
layout(location = 0) in vec3 pos;
layout(location = 1) in vec2 uv;
uniform mat4 view_proj;
out vec2 v_uv;
void main() {
v_uv = uv;
gl_Position = view_proj * vec4(pos, 1.0);
}";
const FRAGMENT_SHADER: &str = "#version 330 core
in vec2 v_uv;
uniform sampler2D screen;
out vec4 color;
void main() {
color = texture(screen, v_uv);
}";

/// Which required GPU resource could not be created.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum WorldQuadInitError {
    Shader,
    VertexArray,
    Buffer,
}

impl std::fmt::Display for WorldQuadInitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Shader => "world quad shader creation failed",
            Self::VertexArray => "world quad vertex array creation failed",
            Self::Buffer => "world quad buffer creation failed",
        })
    }
}

impl std::error::Error for WorldQuadInitError {}

/// Owns the shader, vertex array and streaming buffer for textured world quads.
///
/// Create and release on the graphics thread. The renderer can be reused
/// between frames, but never stores the borrowed graphics context or textures.
/// Call `begin` once per render callback, then `draw` for each quad. Depth and
/// blending are caller policies. Since destruction requires a live context,
/// explicitly consume the renderer with `release`.
#[must_use = "release GPU resources on the graphics thread"]
pub struct WorldQuadRenderer {
    program: ShaderProgram,
    vao: VertexArray,
    vbo: Buffer,
}

impl WorldQuadRenderer {
    /// Allocates the pipeline, rolling back partial allocation on failure.
    pub fn create(ctx: &GfxContext) -> Result<Self, WorldQuadInitError> {
        let program = ctx
            .create_shader(VERTEX_SHADER, FRAGMENT_SHADER)
            .map_err(|()| WorldQuadInitError::Shader)?;
        let vao = ctx.create_vao();
        if vao.handle == 0 {
            ctx.delete_shader(program);
            return Err(WorldQuadInitError::VertexArray);
        }
        let vbo = ctx.create_buffer();
        if vbo.handle == 0 {
            ctx.delete_vao(vao);
            ctx.delete_shader(program);
            return Err(WorldQuadInitError::Buffer);
        }
        vbo.upload_bytes(ctx, &[0; TEXTURED_QUAD_BYTES], true);
        let attrib = |index, components, offset| Attrib {
            index,
            components,
            dtype: DataType::F32,
            normalized: false,
            stride: TEXTURED_VERTEX_STRIDE,
            offset,
        };
        vao.attrib(ctx, &vbo, attrib(0, 3, 0));
        vao.attrib(ctx, &vbo, attrib(1, 2, TEXTURED_VERTEX_UV_OFFSET));
        Ok(Self { program, vao, vbo })
    }

    /// Updates the projection and sampler for this render callback.
    pub fn begin(&self, ctx: &GfxContext) {
        self.program
            .uniform_mat4(ctx, "view_proj", &ctx.view_proj());
        self.program.uniform_1i(ctx, "screen", 0);
    }

    /// Streams one packed camera-relative quad and samples the borrowed texture.
    pub fn draw(&self, ctx: &GfxContext, texture: &Texture, vertices: &[u8; TEXTURED_QUAD_BYTES]) {
        self.vbo.subdata_bytes(ctx, 0, vertices);
        ctx.bind_texture(0, texture);
        ctx.draw_arrays(
            &self.vao,
            &self.program,
            DrawMode::Triangles,
            0,
            TEXTURED_QUAD_VERTICES,
        );
    }

    /// Borrows a texture and this frame's context for world-space drawing.
    /// The caller must have begun this frame and retains texture ownership.
    pub fn surface<'a>(&'a self, ctx: &'a GfxContext, texture: &'a Texture) -> TexturedSurface<'a> {
        TexturedSurface {
            renderer: self,
            ctx,
            texture,
        }
    }

    /// Releases the owned pipeline; borrowed textures are never deleted.
    pub fn release(self, ctx: &GfxContext) {
        ctx.delete_vao(self.vao);
        ctx.delete_buffer(self.vbo);
        ctx.delete_shader(self.program);
    }
}

/// Draws a textured world-space rectangle through a frame-scoped capability.
/// The origin is at the bottom left; the axes include width and height.
/// Texture identity is bound by the host, never exposed as a raw handle.
pub trait WorldSurface {
    fn draw(&self, origin: Vec3, right: Vec3, up: Vec3);
}

/// A borrowed drawing target. It owns neither the pipeline nor the texture.
pub struct TexturedSurface<'a> {
    renderer: &'a WorldQuadRenderer,
    ctx: &'a GfxContext,
    texture: &'a Texture,
}

impl WorldSurface for TexturedSurface<'_> {
    fn draw(&self, origin: Vec3, right: Vec3, up: Vec3) {
        let vertices = crate::core::textured_quad_bytes(
            origin,
            right,
            up,
            Vec3::from_array(self.ctx.camera_pos()),
        );
        self.renderer.draw(self.ctx, self.texture, &vertices);
    }
}

#[cfg(test)]
mod tests;
