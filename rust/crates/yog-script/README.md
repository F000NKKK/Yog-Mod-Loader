# yog-script

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script.svg)](https://crates.io/crates/yog-script) [![docs.rs](https://docs.rs/yog-script/badge.svg)](https://docs.rs/yog-script)

The yog-script command checks .ys/.yns sources and builds the game class index using yog-script-build.

Requires Rust 1.100.0.

## Installation

```sh
cargo install --locked yog-script --version 0.10.12
yog-script --help
```

## Native Rust emission

From the repository’s `rust/` directory, select the authored native sources explicitly:

```sh
cargo run --locked -p yog-script -- emit-rust First.ys Second.ys > generated.rs
```

The compiler checks these files together before emitting one Rust source unit. It supports the bounded numeric subset and sealed classes with owned scalar fields, flat numeric arrays initialized by moves or fresh allocations, direct constructors, computed read-only properties/indexers and numeric methods. Unsupported constructs produce file-specific diagnostics and no Rust output. It does not silently compile them to Java. Generated source can be built with rustc; this is not yet a full mod build or a JNI binding.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-script
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-logging`](../yog-logging/README.md), [`yog-script-analyze`](../yog-script-analyze/README.md), [`yog-script-build`](../yog-script-build/README.md), [`yog-script-run`](../yog-script-run/README.md).

Documentation: [docs.rs](https://docs.rs/yog-script), [Yog](../../../README.md), [design/ys.md](../../../docs/design/ys.md).

## License

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
