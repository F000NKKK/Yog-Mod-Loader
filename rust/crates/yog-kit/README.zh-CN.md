# yog-kit

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-kit.svg)](https://crates.io/crates/yog-kit) [![docs.rs](https://docs.rs/yog-kit/badge.svg)](https://docs.rs/yog-kit)

由 .yui 和 Rust ViewModel 构建的 MVVM 屏幕：控件树、编译后的 x:Bind、命令、状态变化刷新、焦点和列表。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-kit@0.21.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## API 文档示例

```ignore
// src/counter.rs, next to src/counter.yui
yog_api::ui_include!("counter");
use yog_kit::prelude::*;

#[derive(Default)]
pub struct CounterVm { count: u32 }
impl ViewModel for CounterVm {}
impl CounterVm {
    pub fn increment(&mut self) { self.count += 1 }
}

// src/lib.rs: counter::register(registry); ... counter::open();
```

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-kit
```

直接工作区依赖：[`yog-api`](../yog-api/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-kit), [Yog](../../../README.zh-CN.md), [design/yog-kit.md](../../../docs/design/yog-kit.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
