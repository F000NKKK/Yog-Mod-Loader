# yog-font

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-font.svg)](https://crates.io/crates/yog-font) [![docs.rs](https://docs.rs/yog-font/badge.svg)](https://docs.rs/yog-font)

Формат .yfont, глифы как векторное и растровое рисование, shaping, лигатуры, контекстные формы и растеризация для UI, книг и игры.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-font@0.12.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-font
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-graphics`](../yog-graphics/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-font), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
