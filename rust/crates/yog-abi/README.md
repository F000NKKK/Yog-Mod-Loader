# yog-abi

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-abi.svg)](https://crates.io/crates/yog-abi) [![docs.rs](https://docs.rs/yog-abi/badge.svg)](https://docs.rs/yog-abi)

Yog stable C ABI — the ONLY types that cross the mod/runtime boundary.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-abi
```

Direct workspace dependencies: [`yog-sync`](../yog-sync/README.md).

Documentation: [docs.rs](https://docs.rs/yog-abi), [Yog](../../../README.md), [design/bus.md](../../../docs/design/bus.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
