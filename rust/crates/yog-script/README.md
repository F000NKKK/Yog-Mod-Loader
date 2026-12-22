# yog-script

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script.svg)](https://crates.io/crates/yog-script) [![docs.rs](https://docs.rs/yog-script/badge.svg)](https://docs.rs/yog-script)

The yog-script command checks .ys/.yns sources and builds the game class index using yog-script-build.

Requires Rust 1.100.0.

## Installation

```sh
cargo install --locked yog-script --version 0.10.0
yog-script --help
```

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-script
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-logging`](../yog-logging/README.md), [`yog-script-analyze`](../yog-script-analyze/README.md), [`yog-script-build`](../yog-script-build/README.md), [`yog-script-run`](../yog-script-run/README.md).

Documentation: [docs.rs](https://docs.rs/yog-script), [Yog](../../../README.md), [design/ys.md](../../../docs/design/ys.md).

## License

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
