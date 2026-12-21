# yog-core

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-core.svg)](https://crates.io/crates/yog-core) [![docs.rs](https://docs.rs/yog-core/badge.svg)](https://docs.rs/yog-core)

Небольшое общее ядро типов и handle-объектов всех доменных API, записей Yog Data и позиций зеркал, экспортируемое через yog-api.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-core@0.15.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-core
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-mirror`](../yog-mirror/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-core), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
