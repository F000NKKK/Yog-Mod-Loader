# yog-codegen-rust

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-codegen-rust.svg)](https://crates.io/crates/yog-codegen-rust) [![docs.rs](https://docs.rs/yog-codegen-rust/badge.svg)](https://docs.rs/yog-codegen-rust)

Rust, as `yog-codegen` writes it: mods' generated code.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-codegen-rust
```

Direct workspace dependencies: [`yog-codegen`](../yog-codegen/README.md).

Documentation: [docs.rs](https://docs.rs/yog-codegen-rust), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
