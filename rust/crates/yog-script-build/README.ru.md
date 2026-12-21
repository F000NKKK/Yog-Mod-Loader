# yog-script-build

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script-build.svg)](https://crates.io/crates/yog-script-build) [![docs.rs](https://docs.rs/yog-script-build/badge.svg)](https://docs.rs/yog-script-build)

Компиляторное ядро: проверка .ys/.yns и индекса игровых классов нужной версии; принимает источники проекта от CLI, а не управляет проектом.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-script-build
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-home`](../yog-home/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-mappings`](../yog-mappings/README.ru.md), [`yog-script-analyze`](../yog-script-analyze/README.ru.md), [`yog-script-ids`](../yog-script-ids/README.ru.md), [`yog-script-java`](../yog-script-java/README.ru.md), [`yog-script-run`](../yog-script-run/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-script-build), [Yog](../../../README.ru.md), [design/ys.md](../../../docs/design/ys.md).

## Лицензия

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
