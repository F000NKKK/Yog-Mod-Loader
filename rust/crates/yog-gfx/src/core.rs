//! Core graphics constants and enumerations.

/// Primitive topology for draw calls.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DrawMode {
    Triangles = 0,
    Lines = 1,
    LineStrip = 2,
    TriangleStrip = 3,
    TriangleFan = 4,
}

/// Vertex attribute component data type.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DataType {
    /// 32-bit float (`GL_FLOAT`).
    F32 = 0,
    /// Unsigned byte, optionally normalized to 0.0–1.0 (`GL_UNSIGNED_BYTE`).
    U8 = 1,
    /// Signed 32-bit integer (`GL_INT`).
    I32 = 2,
    /// Unsigned 32-bit integer (`GL_UNSIGNED_INT`).
    U32 = 3,
}

/// OpenGL blend factor constants for use with [`crate::GfxContext::set_blend`].
pub mod blend {
    pub const ZERO: u32 = 0;
    pub const ONE: u32 = 1;
    pub const SRC_COLOR: u32 = 0x0300;
    pub const ONE_MINUS_SRC_COLOR: u32 = 0x0301;
    pub const SRC_ALPHA: u32 = 0x0302;
    pub const ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
    pub const DST_ALPHA: u32 = 0x0304;
    pub const ONE_MINUS_DST_ALPHA: u32 = 0x0305;
    pub const DST_COLOR: u32 = 0x0306;
    pub const ONE_MINUS_DST_COLOR: u32 = 0x0307;
}

/// How wide an index buffer's indices are.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IndexWidth {
    U16,
    U32,
}

/// Number of vertices in a textured quad rendered as two triangles.
pub const TEXTURED_QUAD_VERTICES: u32 = 6;
/// Interleaved XYZ and UV float components, in bytes.
pub const TEXTURED_VERTEX_STRIDE: u32 = 5 * size_of::<f32>() as u32;
/// UV byte offset in a textured vertex.
pub const TEXTURED_VERTEX_UV_OFFSET: u32 = 3 * size_of::<f32>() as u32;
/// Fixed byte size of a textured quad, with no heap allocation.
pub const TEXTURED_QUAD_BYTES: usize = (TEXTURED_QUAD_VERTICES * TEXTURED_VERTEX_STRIDE) as usize;

/// Packs a world-space quad as two camera-relative triangles for a vertex buffer.
///
/// The origin is at the bottom left, the two axis vectors contain the width
/// and height. The UV origin is at the top left. No GPU calls or allocation
/// are performed; callers own the transform and the texture.
pub fn textured_quad_bytes(
    origin: yog_graphics::Vec3,
    right: yog_graphics::Vec3,
    up: yog_graphics::Vec3,
    camera: yog_graphics::Vec3,
) -> [u8; TEXTURED_QUAD_BYTES] {
    const CORNERS: [(f32, f32); TEXTURED_QUAD_VERTICES as usize] = [
        (0.0, 0.0),
        (1.0, 0.0),
        (1.0, 1.0),
        (0.0, 0.0),
        (1.0, 1.0),
        (0.0, 1.0),
    ];
    let mut result = [0; TEXTURED_QUAD_BYTES];
    for ((a, b), vertex) in CORNERS.into_iter().zip(
        result
            .as_chunks_mut::<{ TEXTURED_VERTEX_STRIDE as usize }>()
            .0,
    ) {
        let p = origin + right * a + up * b - camera;
        for (value, bytes) in [p.x, p.y, p.z, a, 1.0 - b]
            .into_iter()
            .zip(vertex.as_chunks_mut::<{ size_of::<f32>() }>().0)
        {
            bytes.copy_from_slice(&value.to_ne_bytes());
        }
    }
    result
}
