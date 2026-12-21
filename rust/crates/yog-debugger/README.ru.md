# yog-debugger

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-debugger.svg)](https://crates.io/crates/yog-debugger) [![docs.rs](https://docs.rs/yog-debugger/badge.svg)](https://docs.rs/yog-debugger)

Нативный отладчик модов: точки останова, шаги, потоки и локальные значения на Linux, Windows и macOS, с ограниченным DAP-интерфейсом.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

На macOS отладчик использует пару операций приостановки с токеном Mach, если
в запущенной ОС доступны обе функции. В старых поддерживаемых версиях macOS
используется исходная пара операций над потоком. Каждый удерживаемый поток
возобновляется независимо; использованный токен повторно не применяется.


## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-debugger
```

Прямые зависимости рабочего пространства: [`yog-hot-reload`](../yog-hot-reload/README.ru.md), [`yog-symbols`](../yog-symbols/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-debugger), [Yog](../../../README.ru.md).

## Лицензия

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
