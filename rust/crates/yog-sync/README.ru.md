# yog-sync

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-sync.svg)](https://crates.io/crates/yog-sync) [![docs.rs](https://docs.rs/yog-sync/badge.svg)](https://docs.rs/yog-sync)

Примитивы синхронизации, переживающие panic: guard Mutex/RwLock доступен и после отравления; другие синхронизационные типы переэкспортируются из std.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-sync@0.9.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-sync
```

Документация: [docs.rs](https://docs.rs/yog-sync), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
