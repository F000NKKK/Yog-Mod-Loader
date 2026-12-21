# yog-ui

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-ui.svg)](https://crates.io/crates/yog-ui) [![docs.rs](https://docs.rs/yog-ui/badge.svg)](https://docs.rs/yog-ui)

yog-ui — retained-mode UI framework for Yog mods.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-ui@0.54.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Example from the API documentation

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

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-ui
```

Direct workspace dependencies: [`yog-abi`](../yog-abi/README.md), [`yog-data`](../yog-data/README.md), [`yog-gfx`](../yog-gfx/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-sync`](../yog-sync/README.md).

Documentation: [docs.rs](https://docs.rs/yog-ui), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
