# yog-inventory

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-inventory.svg)](https://crates.io/crates/yog-inventory) [![docs.rs](https://docs.rs/yog-inventory/badge.svg)](https://docs.rs/yog-inventory)

Minecraft 真实 Container/Menu 界面，含服务器槽位、玩家库存、拖放及网络交互，而非单纯 HUD 覆盖层。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-inventory@0.29.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-inventory
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-inventory), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
