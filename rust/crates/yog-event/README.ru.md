# yog-event

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-event.svg)](https://crates.io/crates/yog-event) [![docs.rs](https://docs.rs/yog-event/badge.svg)](https://docs.rs/yog-event)

Типизированный словарь событий и сервисов шины, организованный по доменам; подписка и предоставление сервисов осуществляются через yog-api Registry.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-event@0.16.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-event
```

Прямые зависимости рабочего пространства: [`yog-body`](../yog-body/README.ru.md), [`yog-codegen`](../yog-codegen/README.ru.md), [`yog-codegen-java`](../yog-codegen-java/README.ru.md), [`yog-core`](../yog-core/README.ru.md), [`yog-data`](../yog-data/README.ru.md), [`yog-dimensions`](../yog-dimensions/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-mirror`](../yog-mirror/README.ru.md), [`yog-registry`](../yog-registry/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-event), [Yog](../../../README.ru.md), [design/bus.md](../../../docs/design/bus.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
