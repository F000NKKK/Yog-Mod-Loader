# yog-home

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-home.svg)](https://crates.io/crates/yog-home) [![docs.rs](https://docs.rs/yog-home/badge.svg)](https://docs.rs/yog-home)

yog-home — Yog's home on a machine (`~/.yog`, or `$YOG_HOME`).

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-home
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-logging`](../yog-logging/README.md).

Documentation: [docs.rs](https://docs.rs/yog-home), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
