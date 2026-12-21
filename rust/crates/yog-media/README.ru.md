# yog-media

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-media.svg)](https://crates.io/crates/yog-media) [![docs.rs](https://docs.rs/yog-media/badge.svg)](https://docs.rs/yog-media)

Единая обработка медиа для игры и редактора: декодирование изображений в RGBA/PNG, растрирование SVG и декодирование AV1 в RGBA-кадры.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-media@0.12.1
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-media
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-graphics`](../yog-graphics/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-media), [Yog](../../../README.ru.md), [design/video.md](../../../docs/design/video.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
