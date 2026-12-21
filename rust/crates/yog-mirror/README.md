# yog-mirror

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-mirror.svg)](https://crates.io/crates/yog-mirror) [![docs.rs](https://docs.rs/yog-mirror/badge.svg)](https://docs.rs/yog-mirror)

Mirrors (`docs/design/bus.md`, "Mirrors"): data read every tick kept in shared memory, written by its provider at the rate asked, read by anyone in place — no call, no copy.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-mirror
```

Direct workspace dependencies: [`yog-abi`](../yog-abi/README.md), [`yog-data`](../yog-data/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-sync`](../yog-sync/README.md).

Documentation: [docs.rs](https://docs.rs/yog-mirror), [Yog](../../../README.md), [design/bus.md](../../../docs/design/bus.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
