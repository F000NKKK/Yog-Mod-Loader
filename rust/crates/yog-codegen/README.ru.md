# yog-codegen

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-codegen.svg)](https://crates.io/crates/yog-codegen) [![docs.rs](https://docs.rs/yog-codegen/badge.svg)](https://docs.rs/yog-codegen)

Общие примитивы генерации исходников: Comments, Literals, Identifiers, Blocks, преобразование имён, строковые экранирования, заголовки, отступы и запись только изменившихся файлов.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-codegen
```

Документация: [docs.rs](https://docs.rs/yog-codegen), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
