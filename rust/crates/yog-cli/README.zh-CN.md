# yog-cli

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-cli.svg)](https://crates.io/crates/yog-cli) [![docs.rs](https://docs.rs/yog-cli/badge.svg)](https://docs.rs/yog-cli)

yog 命令创建项目、检查及构建 Rust/YS 模组、生成资源并打包 .yog。crate 内的库用于 CLI、测试和基准，不提供稳定的外部 API。

要求 Rust 1.100.0。

使用 `yog --help` 查看命令，`yog check` 检查项目，`yog build` 编译并打包模组。IDE 通过 `yog prepare` 生成 Cargo 清单，通过 `yog-script-analyzer` 启动独立的 Yog Script 语言服务器。有关协议、支持的操作和安全限制，请参阅[编辑器集成参考](LSP.zh-CN.md)。

[更新日志](CHANGELOG.zh-CN.md).

## 安装

```sh
cargo install --locked yog-cli --version 0.60.0
yog --help
```

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-cli
```

直接工作区依赖：[`yog-abi`](../yog-abi/README.zh-CN.md), [`yog-analysis`](../yog-analysis/README.zh-CN.md), [`yog-body`](../yog-body/README.zh-CN.md), [`yog-book`](../yog-book/README.zh-CN.md), [`yog-codegen`](../yog-codegen/README.zh-CN.md), [`yog-codegen-rust`](../yog-codegen-rust/README.zh-CN.md), [`yog-codegen-ys`](../yog-codegen-ys/README.zh-CN.md), [`yog-data`](../yog-data/README.zh-CN.md), [`yog-event`](../yog-event/README.zh-CN.md), [`yog-font`](../yog-font/README.zh-CN.md), [`yog-formats`](../yog-formats/README.zh-CN.md), [`yog-gfx`](../yog-gfx/README.zh-CN.md), [`yog-graphics`](../yog-graphics/README.zh-CN.md), [`yog-home`](../yog-home/README.zh-CN.md), [`yog-hot-reload`](../yog-hot-reload/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-logging`](../yog-logging/README.zh-CN.md), [`yog-mappings`](../yog-mappings/README.zh-CN.md), [`yog-media`](../yog-media/README.zh-CN.md), [`yog-registry`](../yog-registry/README.zh-CN.md), [`yog-script-analyze`](../yog-script-analyze/README.zh-CN.md), [`yog-script-build`](../yog-script-build/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md), [`yog-ui`](../yog-ui/README.zh-CN.md), [`yog-worldgen`](../yog-worldgen/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-cli), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
