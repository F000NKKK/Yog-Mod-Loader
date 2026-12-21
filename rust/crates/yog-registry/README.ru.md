# yog-registry

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-registry.svg)](https://crates.io/crates/yog-registry) [![docs.rs](https://docs.rs/yog-registry/badge.svg)](https://docs.rs/yog-registry)

Регистрация предметов, блоков, рецептов и прочего контента; определения собираются на стадии регистрации и передаются Java-хосту до заморозки реестров.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-registry@0.46.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Пример из документации API

```rust
# use yog_registry::{ItemDef, BlockDef, FoodDef};
ItemDef::new("mymod:ruby").name("Ruby").tooltip("A shiny gem.").max_stack(16);
ItemDef::new("mymod:pie").food(FoodDef::new(4, 0.3));
BlockDef::new("mymod:lamp").light_level(15).sound("stone");
```

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-registry
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-graphics`](../yog-graphics/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-registry), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
