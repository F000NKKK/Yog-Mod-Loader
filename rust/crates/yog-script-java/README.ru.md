# yog-script-java

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script-java.svg)](https://crates.io/crates/yog-script-java) [![docs.rs](https://docs.rs/yog-script-java/badge.svg)](https://docs.rs/yog-script-java)

Генератор Java из проверенного источника Yog Script: статические методы, вложенные типы, dev.yog.script и шина dev.yog.api; неподдержанные конструкции дают YS0032.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-script-java
```

Прямые зависимости рабочего пространства: [`yog-analysis`](../yog-analysis/README.ru.md), [`yog-codegen`](../yog-codegen/README.ru.md), [`yog-codegen-java`](../yog-codegen-java/README.ru.md), [`yog-data`](../yog-data/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-script-analyze`](../yog-script-analyze/README.ru.md), [`yog-script-ids`](../yog-script-ids/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-script-java), [Yog](../../../README.ru.md), [design/ys.md](../../../docs/design/ys.md).

## Лицензия

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
