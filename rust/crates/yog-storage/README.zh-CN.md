# yog-storage

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-storage.svg)](https://crates.io/crates/yog-storage) [![docs.rs](https://docs.rs/yog-storage/badge.svg)](https://docs.rs/yog-storage)

按键存储类型化数据，作用域包括会话、游戏、世界、维度、玩家、实体和区块。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-storage@0.10.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## API 文档示例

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

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-storage
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-storage), [Yog](../../../README.zh-CN.md), [design/storage.md](../../../docs/design/storage.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
