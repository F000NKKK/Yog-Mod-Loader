# yog-analysis

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-analysis.svg)](https://crates.io/crates/yog-analysis) [![docs.rs](https://docs.rs/yog-analysis/badge.svg)](https://docs.rs/yog-analysis)

Общие инструменты анализаторов: исходники каталога, отпечаток, препроцессор директив #if, диагностические отчёты с позициями в исходниках.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-analysis
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-analysis), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
