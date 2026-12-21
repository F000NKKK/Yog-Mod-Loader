# yog-script-ids

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script-ids.svg)](https://crates.io/crates/yog-script-ids) [![docs.rs](https://docs.rs/yog-script-ids/badge.svg)](https://docs.rs/yog-script-ids)

Общие имена Yog Script: System, CLR, библиотечные члены, единицы, Java и JVM runtime — единый источник для анализатора, компиляторов и инструментов.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-script-ids
```

Документация: [docs.rs](https://docs.rs/yog-script-ids), [Yog](../../../README.ru.md), [design/ys-system-library.md](../../../docs/design/ys-system-library.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
