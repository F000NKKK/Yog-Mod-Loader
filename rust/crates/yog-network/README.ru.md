# yog-network

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-network.svg)](https://crates.io/crates/yog-network) [![docs.rs](https://docs.rs/yog-network/badge.svg)](https://docs.rs/yog-network)

Пакеты модов по именованным каналам, байты и типизированные Schema/Yog Data; NBT создаётся только при передаче в игровой API.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-network@0.10.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Пример из документации API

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

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-network
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-network), [Yog](../../../README.ru.md), [design/bus.md](../../../docs/design/bus.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
