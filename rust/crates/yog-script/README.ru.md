# yog-script

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script.svg)](https://crates.io/crates/yog-script) [![docs.rs](https://docs.rs/yog-script/badge.svg)](https://docs.rs/yog-script)

Инструмент yog-script для проверки .ys/.yns и построения индекса игровых классов на компиляторном ядре yog-script-build.

Требуется Rust 1.100.0.

## Установка

```sh
cargo install --locked yog-script --version 0.10.24
yog-script --help
```

## Генерация нативного Rust

Из каталога `rust/` репозитория явно укажите исходные файлы для нативной компиляции:

```sh
cargo run --locked -p yog-script -- emit-rust First.ys Second.ys > generated.rs
```

Компилятор проверяет эти файлы совместно и генерирует единый исходник Rust. Поддержано ограниченное числовое подмножество и закрытые классы с собственными скалярными полями, плоскими числовыми массивами (передача владения или новое выделение), прямыми конструкторами, вычисляемыми свойствами и индексаторами только для чтения, числовыми методами. Неподдержанные конструкции дают диагностику с именем файла, без вывода Rust и без скрытого перехода к Java. Сгенерированный исходник можно компилировать rustc; это пока не сборка всего мода и не JNI-привязка.

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-script
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-logging`](../yog-logging/README.ru.md), [`yog-script-analyze`](../yog-script-analyze/README.ru.md), [`yog-script-build`](../yog-script-build/README.ru.md), [`yog-script-run`](../yog-script-run/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-script), [Yog](../../../README.ru.md), [design/ys.md](../../../docs/design/ys.md).

## Лицензия

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
