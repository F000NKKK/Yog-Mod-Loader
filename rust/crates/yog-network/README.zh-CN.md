# yog-network

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-network.svg)](https://crates.io/crates/yog-network) [![docs.rs](https://docs.rs/yog-network/badge.svg)](https://docs.rs/yog-network)

模组通过命名频道发送字节及类型化 Schema/Yog Data；仅在向游戏 API 传递时构建 NBT。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-network@0.10.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## API 文档示例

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

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-network
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-network), [Yog](../../../README.zh-CN.md), [design/bus.md](../../../docs/design/bus.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
