# yog-script-run

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script-run.svg)](https://crates.io/crates/yog-script-run) [![docs.rs](https://docs.rs/yog-script-run/badge.svg)](https://docs.rs/yog-script-run)

Интерпретатор проверенного дерева Yog Script для процедурных макросов, констант и yog test; определяет семантику, которую должны сохранять компиляторы.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Пример из документации API

```rust
let checked = yog_script_analyze::check("A.ys", "i32 Twice(i32 x) => x * 2;\n");
let program = yog_script_run::Program::of(&[&yog_script_analyze::system::DECLS, &checked.file.decls])
    .with_types([&checked.types]);
let mut run = yog_script_run::Interp::new(&program);
assert_eq!(run.call("Twice", vec![yog_script_run::Value::Int(21)]), Ok(yog_script_run::Value::Int(42)));
```

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-script-run
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-script-analyze`](../yog-script-analyze/README.ru.md), [`yog-script-ids`](../yog-script-ids/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-script-run), [Yog](../../../README.ru.md), [design/ys.md](../../../docs/design/ys.md).

## Лицензия

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
