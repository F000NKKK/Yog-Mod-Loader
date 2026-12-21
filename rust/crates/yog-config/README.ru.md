# yog-config

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-config.svg)](https://crates.io/crates/yog-config) [![docs.rs](https://docs.rs/yog-config/badge.svg)](https://docs.rs/yog-config)

Типизированные key/value настройки модов в yog-config; пары key = value, комментарии #, удаление краевых пробелов.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-config@0.7.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Пример из документации API

```text
# mymod configuration
max_players = 20
welcome_message = Hello World!
pvp_enabled = true
damage_multiplier = 1.5
```

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-config
```

Документация: [docs.rs](https://docs.rs/yog-config), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
