# yog-home

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-home.svg)](https://crates.io/crates/yog-home) [![docs.rs](https://docs.rs/yog-home/badge.svg)](https://docs.rs/yog-home)

Домашний каталог Yog (~/.yog или YOG_HOME), компоненты Installer в components.ydata, ручные локальные переопределения local.toml и цели запуска.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-home
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-logging`](../yog-logging/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-home), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
