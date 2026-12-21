# yog-registry

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-registry.svg)](https://crates.io/crates/yog-registry) [![docs.rs](https://docs.rs/yog-registry/badge.svg)](https://docs.rs/yog-registry)

物品、方块、配方等内容的注册；定义在注册阶段收集，并在游戏注册表冻结前交给 Java 宿主。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-registry@0.46.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## API 文档示例

```rust
# use yog_registry::{ItemDef, BlockDef, FoodDef};
ItemDef::new("mymod:ruby").name("Ruby").tooltip("A shiny gem.").max_stack(16);
ItemDef::new("mymod:pie").food(FoodDef::new(4, 0.3));
BlockDef::new("mymod:lamp").light_level(15).sound("stone");
```

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-registry
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-graphics`](../yog-graphics/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-registry), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
