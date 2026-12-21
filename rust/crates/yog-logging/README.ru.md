# yog-logging

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-logging.svg)](https://crates.io/crates/yog-logging) [![docs.rs](https://docs.rs/yog-logging/badge.svg)](https://docs.rs/yog-logging)

Лёгкие макросы журналирования с единым [yog] форматом поверх log; форматирование выполняется только для активного вызова.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-logging@0.8.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Пример из документации API

```rust
yog_logging::info!("loaded {} mods", 3);
yog_logging::warn!("slow tick: {}ms", 51);
yog_logging::error!("failed: {}", "boom");
```

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-logging
```

Прямые зависимости рабочего пространства: [`yog-sync`](../yog-sync/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-logging), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
