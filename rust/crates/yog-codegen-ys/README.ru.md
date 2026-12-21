# yog-codegen-ys

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-codegen-ys.svg)](https://crates.io/crates/yog-codegen-ys) [![docs.rs](https://docs.rs/yog-codegen-ys/badge.svg)](https://docs.rs/yog-codegen-ys)

Генерация Yog Script для биндингов модов, ID контента и .yui code-behind, с правилами написания из yog-script-analyze.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-codegen-ys
```

Прямые зависимости рабочего пространства: [`yog-codegen`](../yog-codegen/README.ru.md), [`yog-script-analyze`](../yog-script-analyze/README.ru.md), [`yog-script-ids`](../yog-script-ids/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-codegen-ys), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
