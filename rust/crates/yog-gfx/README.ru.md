# yog-gfx

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-gfx.svg)](https://crates.io/crates/yog-gfx) [![docs.rs](https://docs.rs/yog-gfx/badge.svg)](https://docs.rs/yog-gfx)

Обёртки над YogGfxApi для графики модов: буферы, шейдеры, текстуры, вызовы рисования, состояния и GfxContext для HUD/мира.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-gfx@0.39.5
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Пример из документации API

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

## Текстурированные поверхности в мире

`core::textured_quad_bytes(origin, right, up, camera)` формирует шесть
XYZ/UV-вершин относительно камеры в массиве из 120 байт без аллокаций
и вызовов GPU. Общие константы `TEXTURED_VERTEX_STRIDE`,
`TEXTURED_VERTEX_UV_OFFSET` и `TEXTURED_QUAD_VERTICES` задают формат
буфера; начало UV находится в левом верхнем углу. Векторы имеют общий тип
`graphics::Vec3`.

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-gfx
```

Прямые зависимости рабочего пространства: [`yog-abi`](../yog-abi/README.ru.md), [`yog-data`](../yog-data/README.ru.md), [`yog-graphics`](../yog-graphics/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-gfx), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
