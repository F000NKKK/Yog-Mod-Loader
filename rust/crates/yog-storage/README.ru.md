# yog-storage

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-storage.svg)](https://crates.io/crates/yog-storage) [![docs.rs](https://docs.rs/yog-storage/badge.svg)](https://docs.rs/yog-storage)

Типизированное хранилище по ключам с областями сеанса, игры, мира, измерения, игрока, сущности и чанка.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-storage@0.10.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Пример из документации API

```no_run
use yog_storage::{Scope, Store};
# #[derive(yog_data::Schema, Default)] struct Board { tier: u8 }
# let world = std::path::Path::new("/path/to/world");
let boards = Store::open(world, "mymod", Scope::World);
boards.set("alu-1", &Board { tier: 2 });
let board: Option<Board> = boards.get("alu-1");
yog_storage::flush_all().unwrap(); // the world being saved
```

```text
<game>/yog-data/<mod>/game.ydata
<world>/yog-data/<mod>/world.ydata
<world>/yog-data/<mod>/dimension/<dim>.ydata
<world>/yog-data/<mod>/player/<uuid>.ydata
<world>/yog-data/<mod>/entity/<uuid>.ydata
<world>/yog-data/<mod>/chunk/<dim>_<cx>_<cz>.ydata
```

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-storage
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-storage), [Yog](../../../README.ru.md), [design/storage.md](../../../docs/design/storage.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
