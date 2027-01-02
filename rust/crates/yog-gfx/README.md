# yog-gfx

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-gfx.svg)](https://crates.io/crates/yog-gfx) [![docs.rs](https://docs.rs/yog-gfx/badge.svg)](https://docs.rs/yog-gfx)

Yog graphics — low-level GPU pipeline access for mods.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-gfx@0.39.5
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Example from the API documentation

```ignore
use yog_gfx::{GfxContext, gl::{Buffer, ShaderProgram, VertexArray}};

struct MyRenderer {
    vbo: Option<Buffer>,
    vao: Option<VertexArray>,
    prog: Option<ShaderProgram>,
}

impl MyRenderer {
    fn ensure_init(&mut self, ctx: &GfxContext) {
        if self.vbo.is_some() { return; }
        let vbo = ctx.create_buffer();
        vbo.upload(ctx, &MY_VERTICES, false);
        let prog = ctx.create_shader(VERT_SRC, FRAG_SRC).unwrap();
        let vao = ctx.create_vao();
        vao.attrib(ctx, &vbo, yog_gfx::gl::Attrib { index: 0, components: 3, dtype: yog_gfx::core::DataType::F32, normalized: false, stride: 24, offset: 0 });
        self.vbo = Some(vbo);
        self.vao = Some(vao);
        self.prog = Some(prog);
    }

    fn render(&mut self, ctx: &GfxContext) {
        self.ensure_init(ctx);
        let vao = self.vao.as_ref().unwrap();
        let prog = self.prog.as_ref().unwrap();
        prog.uniform_mat4(ctx, "uViewProj", &ctx.view_proj());
        ctx.draw_arrays(vao, prog, yog_gfx::core::DrawMode::Triangles, 0, 3);
    }
}
```

## Textured world quads

`core::textured_quad_bytes(origin, right, up, camera)` packs six camera-relative
XYZ/UV vertices into a fixed 120-byte array, without allocating or calling
the GPU. Use the shared `TEXTURED_VERTEX_STRIDE`, `TEXTURED_VERTEX_UV_OFFSET`
and `TEXTURED_QUAD_VERTICES` constants with the vertex buffer; the UV origin
is at the top left. The vectors use the shared `graphics::Vec3` type.

`gl::WorldQuadRenderer` owns the reusable shader, vertex array and streaming
buffer. Create it on the render thread, call `begin(ctx)` once per world frame,
then `draw(ctx, texture, &vertices)` for each packed quad. Depth and blending
remain caller policies; the renderer never owns the textures or frame context.
Call `release(ctx)` on the render thread when finished; partial initialization
is rolled back automatically.

For a typed render target, borrow `renderer.surface(ctx, texture)` and pass it
as `&dyn gl::WorldSurface` (or `in Yog.Graphics.IWorldSurface` in Yog Script).
`Draw(origin, right, up)` uses the current frame camera and the borrowed
texture. The target cannot outlive the renderer, frame context or texture,
and does not transfer texture ownership.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-gfx
```

Direct workspace dependencies: [`yog-abi`](../yog-abi/README.md), [`yog-data`](../yog-data/README.md), [`yog-graphics`](../yog-graphics/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-sync`](../yog-sync/README.md).

Documentation: [docs.rs](https://docs.rs/yog-gfx), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
