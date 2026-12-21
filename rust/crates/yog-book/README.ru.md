# yog-book

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-book.svg)](https://crates.io/crates/yog-book) [![docs.rs](https://docs.rs/yog-book/badge.svg)](https://docs.rs/yog-book)

Рендерер справочных книг .ybook, используемый в игре и Yog-IDLE: BookRenderer рисует через draw2d, схему книг задаёт yog-formats.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-book@0.78.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-book
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-formats`](../yog-formats/README.ru.md), [`yog-gfx`](../yog-gfx/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-registry`](../yog-registry/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md), [`yog-ui`](../yog-ui/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-book), [Yog](../../../README.ru.md), [design/ybook.md](../../../docs/design/ybook.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
