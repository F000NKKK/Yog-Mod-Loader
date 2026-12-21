# yog-inventory

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-inventory.svg)](https://crates.io/crates/yog-inventory) [![docs.rs](https://docs.rs/yog-inventory/badge.svg)](https://docs.rs/yog-inventory)

Настоящие Container/Menu интерфейсы Minecraft с серверными слотами и инвентарём игрока, перетаскиванием и сетевым взаимодействием; не просто HUD-оверлей.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-inventory@0.29.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-inventory
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-inventory), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
