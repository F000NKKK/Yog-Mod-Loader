# yog-ui

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-ui.svg)](https://crates.io/crates/yog-ui) [![docs.rs](https://docs.rs/yog-ui/badge.svg)](https://docs.rs/yog-ui)

通过 yog-gfx 渲染的 retained-mode UI，支持 flexbox 及 WPF 风格网格，用于屏幕、HUD、提示和书籍控件。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-ui@0.54.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## API 文档示例

```ignore
use yog_ui::{UiRoot, widget, Align, FlexDir, Units};

let ui = UiRoot::new("mymod:main_menu")
    .style(|s| s.bg(0x88332211).padding(8.0, 8.0, 8.0, 8.0))
    .child(
        widget::panel(FlexDir::Column).gap(4.0)
            .child(widget::label("Hello, World!").color(0xFF_DDAA00))
            .child(widget::button("Click me").on_click("mymod:btn_click"))
    );
```

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-ui
```

直接工作区依赖：[`yog-abi`](../yog-abi/README.zh-CN.md), [`yog-data`](../yog-data/README.zh-CN.md), [`yog-gfx`](../yog-gfx/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-ui), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
