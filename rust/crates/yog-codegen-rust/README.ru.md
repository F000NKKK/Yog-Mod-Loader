# yog-codegen-rust

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-codegen-rust.svg)](https://crates.io/crates/yog-codegen-rust) [![docs.rs](https://docs.rs/yog-codegen-rust/badge.svg)](https://docs.rs/yog-codegen-rust)

Реализация Rust для yog-codegen: комментарии, литералы, имена и блоки генерируемого кода модов.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-codegen-rust
```

Прямые зависимости рабочего пространства: [`yog-codegen`](../yog-codegen/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-codegen-rust), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
