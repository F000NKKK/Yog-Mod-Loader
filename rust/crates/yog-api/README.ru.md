# yog-api

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-api.svg)](https://crates.io/crates/yog-api) [![docs.rs](https://docs.rs/yog-api/badge.svg)](https://docs.rs/yog-api)

Главный фасад Rust API для модов: Registry и доменные API, шина событий и сервисов, мир, сущности, UI, ресурсы и регистрация. Обычным модам нужен прежде всего этот крейт, а не внутренние части загрузчика.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-api@0.110.15
```

## Первый мод

```sh
cargo install --locked yog-cli --version 0.64.20
yog new my-mod
cd my-mod
yog build
```

Проверьте ABI установленного загрузчика перед запуском.

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-api
```

Прямые зависимости рабочего пространства: [`yog-abi`](../yog-abi/README.ru.md), [`yog-body`](../yog-body/README.ru.md), [`yog-book`](../yog-book/README.ru.md), [`yog-command`](../yog-command/README.ru.md), [`yog-config`](../yog-config/README.ru.md), [`yog-core`](../yog-core/README.ru.md), [`yog-data`](../yog-data/README.ru.md), [`yog-dimensions`](../yog-dimensions/README.ru.md), [`yog-event`](../yog-event/README.ru.md), [`yog-formats`](../yog-formats/README.ru.md), [`yog-gfx`](../yog-gfx/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-interop`](../yog-interop/README.ru.md), [`yog-inventory`](../yog-inventory/README.ru.md), [`yog-logging`](../yog-logging/README.ru.md), [`yog-mirror`](../yog-mirror/README.ru.md), [`yog-network`](../yog-network/README.ru.md), [`yog-registry`](../yog-registry/README.ru.md), [`yog-storage`](../yog-storage/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md), [`yog-ui`](../yog-ui/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-api), [Yog](../../../README.ru.md), [design/bus.md](../../../docs/design/bus.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
