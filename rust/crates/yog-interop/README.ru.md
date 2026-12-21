# yog-interop

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-interop.svg)](https://crates.io/crates/yog-interop) [![docs.rs](https://docs.rs/yog-interop/badge.svg)](https://docs.rs/yog-interop)

Макросы межмодового взаимодействия: yog_export для сервисов шины и схем данных, import! для вызывающей стороны; код генерируется на этапе компиляции.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-interop@0.30.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-interop
```

Прямые зависимости рабочего пространства: [`yog-codegen`](../yog-codegen/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-interop), [Yog](../../../README.ru.md), [design/bus.md](../../../docs/design/bus.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
