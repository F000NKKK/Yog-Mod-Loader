# yog-kit

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-kit.svg)](https://crates.io/crates/yog-kit) [![docs.rs](https://docs.rs/yog-kit/badge.svg)](https://docs.rs/yog-kit)

yog-kit — MVVM screens for Yog mods.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-kit@0.21.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Example from the API documentation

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

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-kit
```

Direct workspace dependencies: [`yog-api`](../yog-api/README.md), [`yog-sync`](../yog-sync/README.md).

Documentation: [docs.rs](https://docs.rs/yog-kit), [Yog](../../../README.md), [design/yog-kit.md](../../../docs/design/yog-kit.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
