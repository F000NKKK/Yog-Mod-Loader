# yog-interop

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-interop.svg)](https://crates.io/crates/yog-interop) [![docs.rs](https://docs.rs/yog-interop/badge.svg)](https://docs.rs/yog-interop)

Procedural macros for typed inter-mod services and schemas: #[yog_export] and import!, plus the nanite and mirror macros.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-interop@0.30.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-interop
```

Direct workspace dependencies: [`yog-codegen`](../yog-codegen/README.md), [`yog-ids`](../yog-ids/README.md).

Documentation: [docs.rs](https://docs.rs/yog-interop), [Yog](../../../README.md), [design/bus.md](../../../docs/design/bus.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
