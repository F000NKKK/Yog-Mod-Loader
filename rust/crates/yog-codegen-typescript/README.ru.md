# yog-codegen-typescript

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-codegen-typescript.svg)](https://crates.io/crates/yog-codegen-typescript) [![docs.rs](https://docs.rs/yog-codegen-typescript/badge.svg)](https://docs.rs/yog-codegen-typescript)

Реализация TypeScript для yog-codegen, используемая при генерации кода IDE.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-codegen-typescript
```

Прямые зависимости рабочего пространства: [`yog-codegen`](../yog-codegen/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-codegen-typescript), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
