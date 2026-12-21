# yog-abi

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-abi.svg)](https://crates.io/crates/yog-abi) [![docs.rs](https://docs.rs/yog-abi/badge.svg)](https://docs.rs/yog-abi)

Стабильный C ABI между модами и runtime: только repr(C), без trait objects, generic-типов и std-типов в публичных структурах. ABI проверяется при загрузке; совместимость требует тот же major и не более новый minor.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-abi
```

Прямые зависимости рабочего пространства: [`yog-sync`](../yog-sync/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-abi), [Yog](../../../README.ru.md), [design/bus.md](../../../docs/design/bus.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
