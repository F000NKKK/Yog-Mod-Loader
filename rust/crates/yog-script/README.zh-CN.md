# yog-script

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-script.svg)](https://crates.io/crates/yog-script) [![docs.rs](https://docs.rs/yog-script/badge.svg)](https://docs.rs/yog-script)

yog-script 工具，使用 yog-script-build 编译器核心检查 .ys/.yns 并构建游戏类索引。

要求 Rust 1.100.0。

## 安装

```sh
cargo install --locked yog-script --version 0.10.15
yog-script --help
```

## 生成原生 Rust

从仓库的 `rust/` 目录明确选择要进行原生编译的源文件：

```sh
cargo run --locked -p yog-script -- emit-rust First.ys Second.ys > generated.rs
```

编译器在输出一个 Rust 源代码单元之前共同检查这些文件。支持有限的数值子集和封闭类，包括拥有的标量字段、通过移动或新分配初始化的一维数值数组、直接构造函数、计算型只读属性和索引器，以及数值方法。不支持的结构会生成带文件名的诊断，不输出 Rust，也不会自动回退到 Java。生成的源代码可通过 rustc 编译；这尚不等同于完整模组构建或 JNI 绑定。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-script
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-logging`](../yog-logging/README.zh-CN.md), [`yog-script-analyze`](../yog-script-analyze/README.zh-CN.md), [`yog-script-build`](../yog-script-build/README.zh-CN.md), [`yog-script-run`](../yog-script-run/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-script), [Yog](../../../README.zh-CN.md), [design/ys.md](../../../docs/design/ys.md)。

## 许可证

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
