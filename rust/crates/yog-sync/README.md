# yog-sync

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-sync.svg)](https://crates.io/crates/yog-sync) [![docs.rs](https://docs.rs/yog-sync/badge.svg)](https://docs.rs/yog-sync)

Yog's sync primitives — the only ones Yog code uses. Its locks outlive a panic: a thread that panicked while holding one leaves the data as it last was, and the game (or a tool) goes on with it instead of failing every later call — across JNI a panic would take the game down. The rest is the standard library's, re-exported so every sync type comes from here.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-sync@0.9.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-sync
```

Documentation: [docs.rs](https://docs.rs/yog-sync), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
