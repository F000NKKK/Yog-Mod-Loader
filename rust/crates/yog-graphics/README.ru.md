# yog-graphics

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-graphics.svg)](https://crates.io/crates/yog-graphics) [![docs.rs](https://docs.rs/yog-graphics/badge.svg)](https://docs.rs/yog-graphics)

Единые графические примитивы: Color, Vec2/Vec3/Mat4, Rect, Seg, RGBA Image, Op и Canvas для рендеринга общей модели в пиксели.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-graphics@0.12.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-graphics
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-graphics), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
