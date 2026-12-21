# yog-network

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-network.svg)](https://crates.io/crates/yog-network) [![docs.rs](https://docs.rs/yog-network/badge.svg)](https://docs.rs/yog-network)

Networking — mods' packets over named channels, as Yog Data.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-network@0.10.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Example from the API documentation

```rust
use yog_data::Schema;
use yog_network::Packet;

#[derive(Schema, Debug, PartialEq)]
pub struct Teleport {
    x: f64,
    y: f64,
    z: f64,
    player: String,
}

let pkt = Teleport { x: 0.0, y: 64.0, z: 0.0, player: "Steve".into() };
assert_eq!(Teleport::from_payload(&pkt.to_payload()), Some(pkt));
```

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-network
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md).

Documentation: [docs.rs](https://docs.rs/yog-network), [Yog](../../../README.md), [design/bus.md](../../../docs/design/bus.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
