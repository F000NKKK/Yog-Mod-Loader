# yog-mirror

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-mirror.svg)](https://crates.io/crates/yog-mirror) [![docs.rs](https://docs.rs/yog-mirror/badge.svg)](https://docs.rs/yog-mirror)

Зеркала горячих данных игры в общей памяти: провайдер записывает с запрошенной частотой, потребитель читает на месте, без копирования и вызова для каждого чтения.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-mirror
```

Прямые зависимости рабочего пространства: [`yog-abi`](../yog-abi/README.ru.md), [`yog-data`](../yog-data/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-mirror), [Yog](../../../README.ru.md), [design/bus.md](../../../docs/design/bus.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
