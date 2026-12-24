# yog-api

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-api.svg)](https://crates.io/crates/yog-api) [![docs.rs](https://docs.rs/yog-api/badge.svg)](https://docs.rs/yog-api)

Yog API — the single crate mod authors depend on.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-api@0.110.0
```

## First mod

```sh
cargo install --locked yog-cli --version 0.62.0
yog new my-mod
cd my-mod
yog build
```

Check the installed loader ABI before running the mod.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-api
```

Direct workspace dependencies: [`yog-abi`](../yog-abi/README.md), [`yog-body`](../yog-body/README.md), [`yog-book`](../yog-book/README.md), [`yog-command`](../yog-command/README.md), [`yog-config`](../yog-config/README.md), [`yog-core`](../yog-core/README.md), [`yog-data`](../yog-data/README.md), [`yog-dimensions`](../yog-dimensions/README.md), [`yog-event`](../yog-event/README.md), [`yog-formats`](../yog-formats/README.md), [`yog-gfx`](../yog-gfx/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-interop`](../yog-interop/README.md), [`yog-inventory`](../yog-inventory/README.md), [`yog-logging`](../yog-logging/README.md), [`yog-mirror`](../yog-mirror/README.md), [`yog-network`](../yog-network/README.md), [`yog-registry`](../yog-registry/README.md), [`yog-storage`](../yog-storage/README.md), [`yog-sync`](../yog-sync/README.md), [`yog-ui`](../yog-ui/README.md).

Documentation: [docs.rs](https://docs.rs/yog-api), [Yog](../../../README.md), [design/bus.md](../../../docs/design/bus.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
