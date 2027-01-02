# yog-gfx

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-gfx.svg)](https://crates.io/crates/yog-gfx) [![docs.rs](https://docs.rs/yog-gfx/badge.svg)](https://docs.rs/yog-gfx)

面向模组 GPU 的 YogGfxApi 封装：缓冲区、着色器、纹理、绘制调用、状态以及 HUD/世界的 GfxContext。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-gfx@0.39.5
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## API 文档示例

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

## 世界空间纹理四边形

`core::textured_quad_bytes(origin, right, up, camera)` 将相对于相机的六个
XYZ/UV 顶点打包到固定的 120 字节数组，无堆分配或 GPU 调用。
顶点缓冲区使用共享常量 `TEXTURED_VERTEX_STRIDE`、
`TEXTURED_VERTEX_UV_OFFSET` 和 `TEXTURED_QUAD_VERTICES`；UV 原点在左上角，
向量使用共享的 `graphics::Vec3` 类型。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-gfx
```

直接工作区依赖：[`yog-abi`](../yog-abi/README.zh-CN.md), [`yog-data`](../yog-data/README.zh-CN.md), [`yog-graphics`](../yog-graphics/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-gfx), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
