# yog-home

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-home.svg)](https://crates.io/crates/yog-home) [![docs.rs](https://docs.rs/yog-home/badge.svg)](https://docs.rs/yog-home)

Yog 主目录（~/.yog 或 YOG_HOME），Installer 在 components.ydata 中记录组件，local.toml 提供手动本机覆盖及运行目标。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

宿主可通过 `Home::components_for_product` 或 `Resolver::for_product` 限定组件版本。Installer 的 `component-ownership.toml` 固定版本；多个已选版本中使用最新已安装版本。缺失的固定版本不会替换为未选版本。CLI 继承 `YOG_PRODUCT_ID`，而 `local.toml` 中的用户覆盖仍优先。

外部工具与托管安装分开记录。固定的 JDK 必须匹配所需版本且包含 Java 工具，缺失或变更时不会回退到 PATH。CLI 保持 mod ABI 所需的编译器，并拒绝未包含该版本的产品配置。

终端项目显式选择 SDK 时，缺失的精确版本组件可以使用某个产品固定相同版本的有效外部绑定。已安装的同版本托管组件优先；有冲突的有效外部路径会被拒绝。指定产品的解析、显式本地覆盖和 Installer 的两个记录文件均保持不变。SDK 启动器与工作进程启动仍会验证可执行文件的身份。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-home
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-logging`](../yog-logging/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-home), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
