# yog-command

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-command.svg)](https://crates.io/crates/yog-command) [![docs.rs](https://docs.rs/yog-command/badge.svg)](https://docs.rs/yog-command)

Контекст обработчика чат-команды CommandContext; команда регистрируется через Registry, результат может стать ответом источнику.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-command@0.9.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-command
```

Прямые зависимости рабочего пространства: [`yog-ids`](../yog-ids/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-command), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
