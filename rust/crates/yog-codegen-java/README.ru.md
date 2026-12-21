# yog-codegen-java

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-codegen-java.svg)](https://crates.io/crates/yog-codegen-java) [![docs.rs](https://docs.rs/yog-codegen-java/badge.svg)](https://docs.rs/yog-codegen-java)

Реализация языка Java для yog-codegen: комментарии, литералы, имена, ключевые слова и блоки при генерации кода хостов.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-codegen-java
```

Прямые зависимости рабочего пространства: [`yog-codegen`](../yog-codegen/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-codegen-java), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
