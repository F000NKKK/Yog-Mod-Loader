# yog-kit

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-kit.svg)](https://crates.io/crates/yog-kit) [![docs.rs](https://docs.rs/yog-kit/badge.svg)](https://docs.rs/yog-kit)

MVVM-экраны из .yui и Rust ViewModel: дерево виджетов, скомпилированный x:Bind, команды, обновление интерфейса при изменениях, фокус и списки.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-kit@0.21.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Пример из документации API

```ignore
// src/counter.rs, next to src/counter.yui
yog_api::ui_include!("counter");
use yog_kit::prelude::*;

#[derive(Default)]
pub struct CounterVm { count: u32 }
impl ViewModel for CounterVm {}
impl CounterVm {
    pub fn increment(&mut self) { self.count += 1 }
}

// src/lib.rs: counter::register(registry); ... counter::open();
```

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-kit
```

Прямые зависимости рабочего пространства: [`yog-api`](../yog-api/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-kit), [Yog](../../../README.ru.md), [design/yog-kit.md](../../../docs/design/yog-kit.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
