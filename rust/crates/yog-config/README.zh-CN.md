# yog-config

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-config.svg)](https://crates.io/crates/yog-config) [![docs.rs](https://docs.rs/yog-config/badge.svg)](https://docs.rs/yog-config)

模组 yog-config 目录中的类型化键值设置；key = value、# 注释及首尾空白处理。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-config@0.7.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## API 文档示例

```text
# mymod configuration
max_players = 20
welcome_message = Hello World!
pvp_enabled = true
damage_multiplier = 1.5
```

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-config
```

文档：[docs.rs](https://docs.rs/yog-config), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
