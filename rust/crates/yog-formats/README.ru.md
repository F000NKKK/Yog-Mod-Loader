# yog-formats

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-formats.svg)](https://crates.io/crates/yog-formats) [![docs.rs](https://docs.rs/yog-formats/badge.svg)](https://docs.rs/yog-formats)

Схемы исходных форматов Yog: .yblock/.yitem, .yrecipe, .ydef, .yres, .yui связанные данные, .ybook и yog.toml; применяются сборкой и редакторами.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-formats
```

Прямые зависимости рабочего пространства: [`yog-body`](../yog-body/README.ru.md), [`yog-codegen`](../yog-codegen/README.ru.md), [`yog-codegen-typescript`](../yog-codegen-typescript/README.ru.md), [`yog-core`](../yog-core/README.ru.md), [`yog-data`](../yog-data/README.ru.md), [`yog-font`](../yog-font/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-registry`](../yog-registry/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md), [`yog-worldgen`](../yog-worldgen/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-formats), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
