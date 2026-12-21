# yog-logging

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-logging.svg)](https://crates.io/crates/yog-logging) [![docs.rs](https://docs.rs/yog-logging/badge.svg)](https://docs.rs/yog-logging)

Yog logging — lightweight logging macros with a consistent `[yog]` format.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-logging@0.8.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Example from the API documentation

```rust
yog_logging::info!("loaded {} mods", 3);
yog_logging::warn!("slow tick: {}ms", 51);
yog_logging::error!("failed: {}", "boom");
```

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-logging
```

Direct workspace dependencies: [`yog-sync`](../yog-sync/README.md).

Documentation: [docs.rs](https://docs.rs/yog-logging), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
