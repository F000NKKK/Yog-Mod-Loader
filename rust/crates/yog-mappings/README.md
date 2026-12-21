# yog-mappings

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-mappings.svg)](https://crates.io/crates/yog-mappings) [![docs.rs](https://docs.rs/yog-mappings/badge.svg)](https://docs.rs/yog-mappings)

Minecraft's names (`docs/design/nanites.md`, "Names"): a host's mapping table — Mojang's names → the host's run-time names — from Mojang's mappings and the loader's (Fabric's intermediary, Forge's SRG), and the game's own downloads (its jars, each side's mappings), fetched once into Yog's cache.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-mappings
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-event`](../yog-event/README.md), [`yog-home`](../yog-home/README.md), [`yog-ids`](../yog-ids/README.md).

Documentation: [docs.rs](https://docs.rs/yog-mappings), [Yog](../../../README.md), [design/nanites.md](../../../docs/design/nanites.md).

## License

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
