# yog-mappings

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-mappings.svg)](https://crates.io/crates/yog-mappings) [![docs.rs](https://docs.rs/yog-mappings/badge.svg)](https://docs.rs/yog-mappings)

Таблицы имён Minecraft: Mojang и runtime-имена Fabric/Forge, загрузки jar и маппингов, единое кеширование для инструментов и сборки.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-mappings
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-event`](../yog-event/README.ru.md), [`yog-home`](../yog-home/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-mappings), [Yog](../../../README.ru.md), [design/nanites.md](../../../docs/design/nanites.md).

## Лицензия

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
