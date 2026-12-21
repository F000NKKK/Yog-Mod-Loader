# yog-event

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-event.svg)](https://crates.io/crates/yog-event) [![docs.rs](https://docs.rs/yog-event/badge.svg)](https://docs.rs/yog-event)

The bus's vocabulary: the events Minecraft fires (through the Java host), by plane — `player::session::Join`, `block::Break`, `server::game::Tick` … — and the services someone provides (`block::Insert`), each a message with its address and its payload's schema.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-event@0.16.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-event
```

Direct workspace dependencies: [`yog-body`](../yog-body/README.md), [`yog-codegen`](../yog-codegen/README.md), [`yog-codegen-java`](../yog-codegen-java/README.md), [`yog-core`](../yog-core/README.md), [`yog-data`](../yog-data/README.md), [`yog-dimensions`](../yog-dimensions/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-mirror`](../yog-mirror/README.md), [`yog-registry`](../yog-registry/README.md), [`yog-sync`](../yog-sync/README.md).

Documentation: [docs.rs](https://docs.rs/yog-event), [Yog](../../../README.md), [design/bus.md](../../../docs/design/bus.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
