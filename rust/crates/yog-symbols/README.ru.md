# yog-symbols

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-symbols.svg)](https://crates.io/crates/yog-symbols) [![docs.rs](https://docs.rs/yog-symbols/badge.svg)](https://docs.rs/yog-symbols)

Разрешение адресов и исходных позиций DWARF из нативной библиотеки модов с отладочными символами, для отладчика и диагностики.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-symbols
```

Прямые зависимости рабочего пространства: [`yog-ids`](../yog-ids/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-symbols), [Yog](../../../README.ru.md).

## Лицензия

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
