# yog-runtime

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-runtime.svg)](https://crates.io/crates/yog-runtime) [![docs.rs](https://docs.rs/yog-runtime/badge.svg)](https://docs.rs/yog-runtime)

Нативный движок Java-хостов: JNI-входы, загрузка Rust-модов, C ABI YogApi и маршрутизация вызовов, событий и сервисов через YogBus.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-runtime
```

Прямые зависимости рабочего пространства: [`yog-abi`](../yog-abi/README.ru.md), [`yog-body`](../yog-body/README.ru.md), [`yog-book`](../yog-book/README.ru.md), [`yog-core`](../yog-core/README.ru.md), [`yog-data`](../yog-data/README.ru.md), [`yog-dimensions`](../yog-dimensions/README.ru.md), [`yog-event`](../yog-event/README.ru.md), [`yog-font`](../yog-font/README.ru.md), [`yog-formats`](../yog-formats/README.ru.md), [`yog-gfx`](../yog-gfx/README.ru.md), [`yog-graphics`](../yog-graphics/README.ru.md), [`yog-hot-reload`](../yog-hot-reload/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-inventory`](../yog-inventory/README.ru.md), [`yog-logging`](../yog-logging/README.ru.md), [`yog-media`](../yog-media/README.ru.md), [`yog-mirror`](../yog-mirror/README.ru.md), [`yog-registry`](../yog-registry/README.ru.md), [`yog-ui`](../yog-ui/README.ru.md), [`yog-worldgen`](../yog-worldgen/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-runtime), [Yog](../../../README.ru.md), [design/bus.md](../../../docs/design/bus.md).

## Лицензия

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
