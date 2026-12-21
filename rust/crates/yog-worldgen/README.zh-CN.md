# yog-worldgen

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-worldgen.svg)](https://crates.io/crates/yog-worldgen) [![docs.rs](https://docs.rs/yog-worldgen/badge.svg)](https://docs.rs/yog-worldgen)

从 .ydef 声明式生成 terrain：噪声、地层、洞穴和矿石；运行时逐区块生成与 IDE 预览共用同一模型。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-worldgen@0.12.0
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## API 文档示例

```json5
terrain: {
  seed: 1234,
  base_height: 64,
  noise: [ { scale: 160, amplitude: 28, octaves: 4 }, { scale: 24, amplitude: 3 } ],
  fill: "@block:minecraft:stone",
  layers: [ { block: "@block:minecraft:grass_block", depth: 1 }, { block: "@block:minecraft:dirt", depth: 3 } ],
  bedrock: "@block:minecraft:bedrock",
  fluid: { block: "@block:minecraft:water", level: 62 },
  caves: { scale: 24, threshold: 0.55 },
  ores: [ { block: "@block:minecraft:iron_ore", size: 8, per_chunk: 12, min: 0, max: 64 } ],
}
```

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-worldgen
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-worldgen), [Yog](../../../README.zh-CN.md), [design/yog-data.md](../../../docs/design/yog-data.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
