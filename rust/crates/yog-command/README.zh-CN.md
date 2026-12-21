# yog-command

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-command.svg)](https://crates.io/crates/yog-command) [![docs.rs](https://docs.rs/yog-command/badge.svg)](https://docs.rs/yog-command)

聊天命令处理上下文 CommandContext；命令通过 Registry 注册，返回值可成为发送给来源的回复。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-command@0.9.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-command
```

直接工作区依赖：[`yog-ids`](../yog-ids/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-command), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
