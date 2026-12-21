# yog-storage

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-storage.svg)](https://crates.io/crates/yog-storage) [![docs.rs](https://docs.rs/yog-storage/badge.svg)](https://docs.rs/yog-storage)

Where a mod keeps its data: typed values by key, in stores scoped the way web storage is — a session's (while the game runs), the game's (the install, whatever world), the world's and its parts' (a dimension, a player, an entity, a chunk).

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-storage@0.10.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Example from the API documentation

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

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-storage
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-sync`](../yog-sync/README.md).

Documentation: [docs.rs](https://docs.rs/yog-storage), [Yog](../../../README.md), [design/storage.md](../../../docs/design/storage.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
