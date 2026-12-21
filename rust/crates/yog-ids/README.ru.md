# yog-ids

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-ids.svg)](https://crates.io/crates/yog-ids) [![docs.rs](https://docs.rs/yog-ids/badge.svg)](https://docs.rs/yog-ids)

Единые имена Yog: пространства имён, виды контента, схемы ресурсов, разделители и системные ID, экспортируемые в TypeScript и Java.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-ids
```

Прямые зависимости рабочего пространства: [`yog-codegen`](../yog-codegen/README.ru.md), [`yog-codegen-java`](../yog-codegen-java/README.ru.md), [`yog-codegen-typescript`](../yog-codegen-typescript/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-ids), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
