# yog-body

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-body.svg)](https://crates.io/crates/yog-body) [![docs.rs](https://docs.rs/yog-body/badge.svg)](https://docs.rs/yog-body)

Скелеты .ymodel и анимации .yanim, подготовка модели, позирование, слои, маскировка и морфинг, камера и движение. Wire описывает кадр сущности и операции модов.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-body@0.13.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-body
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-graphics`](../yog-graphics/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-body), [Yog](../../../README.ru.md), [design/yog-body.md](../../../docs/design/yog-body.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
