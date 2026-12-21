# yog-worldgen

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-worldgen.svg)](https://crates.io/crates/yog-worldgen) [![docs.rs](https://docs.rs/yog-worldgen/badge.svg)](https://docs.rs/yog-worldgen)

Декларативная генерация terrain из .ydef: шум, слои, пещеры, руды; одна модель используется runtime по чанкам и предпросмотром IDE.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-worldgen@0.12.0
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Пример из документации API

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

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-worldgen
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-worldgen), [Yog](../../../README.ru.md), [design/yog-data.md](../../../docs/design/yog-data.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
