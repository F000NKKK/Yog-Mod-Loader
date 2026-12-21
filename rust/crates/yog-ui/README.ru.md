# yog-ui

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-ui.svg)](https://crates.io/crates/yog-ui) [![docs.rs](https://docs.rs/yog-ui/badge.svg)](https://docs.rs/yog-ui)

Retained-mode UI с flexbox и сеткой в стиле WPF, рендер через yog-gfx: виджеты экранов, HUD, подсказок и книг.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-ui@0.54.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Пример из документации API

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

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-ui
```

Прямые зависимости рабочего пространства: [`yog-abi`](../yog-abi/README.ru.md), [`yog-data`](../yog-data/README.ru.md), [`yog-gfx`](../yog-gfx/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-ui), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
