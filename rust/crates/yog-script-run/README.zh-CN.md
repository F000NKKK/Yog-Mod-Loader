# yog-script-run

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-script-run.svg)](https://crates.io/crates/yog-script-run) [![docs.rs](https://docs.rs/yog-script-run/badge.svg)](https://docs.rs/yog-script-run)

已检查 Yog Script 语法树的解释器，用于过程宏、常量及 yog test；定义编译器必须保持的语义。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## API 文档示例

```rust
let checked = yog_script_analyze::check("A.ys", "i32 Twice(i32 x) => x * 2;\n");
let program = yog_script_run::Program::of(&[&yog_script_analyze::system::DECLS, &checked.file.decls])
    .with_types([&checked.types]);
let mut run = yog_script_run::Interp::new(&program);
assert_eq!(run.call("Twice", vec![yog_script_run::Value::Int(21)]), Ok(yog_script_run::Value::Int(42)));
```

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-script-run
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-script-analyze`](../yog-script-analyze/README.zh-CN.md), [`yog-script-ids`](../yog-script-ids/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-script-run), [Yog](../../../README.zh-CN.md), [design/ys.md](../../../docs/design/ys.md)。

## 许可证

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
