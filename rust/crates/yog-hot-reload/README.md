# yog-hot-reload

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-hot-reload.svg)](https://crates.io/crates/yog-hot-reload) [![docs.rs](https://docs.rs/yog-hot-reload/badge.svg)](https://docs.rs/yog-hot-reload)

Safe `dlopen`/`dlclose` swap primitives for reloading a mod's native library without leaving a dangling reference into retired code anywhere.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

A retiring generation refuses new dispatch and symbol lookups. Its
optional host-installed teardown runs once, after the last in-flight call
and registry purge, while its own library is still mapped. Teardown runs
outside the library lock and can report failure; a failed teardown pins
the inaccessible generation rather than unmapping potentially live code.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-hot-reload --features testing
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md).

Documentation: [docs.rs](https://docs.rs/yog-hot-reload), [Yog](../../../README.md).

## License

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
