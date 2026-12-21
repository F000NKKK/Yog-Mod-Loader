# yog-hot-reload

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-hot-reload.svg)](https://crates.io/crates/yog-hot-reload) [![docs.rs](https://docs.rs/yog-hot-reload/badge.svg)](https://docs.rs/yog-hot-reload)

Примитивы безопасной замены нативной библиотеки и протокол управляющего сокета. Знание реестров и регистрации модов принадлежит хосту, реализующему ModuleRegistry.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-hot-reload
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-hot-reload), [Yog](../../../README.ru.md).

## Лицензия

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
