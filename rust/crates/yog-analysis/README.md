# yog-analysis

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-analysis.svg)](https://crates.io/crates/yog-analysis) [![docs.rs](https://docs.rs/yog-analysis/badge.svg)](https://docs.rs/yog-analysis)

The toolkit Yog's analyzers are written with: the sources under a folder (and a fingerprint that changes when any of them does), a preprocessor for line directives (`#if`), and a report that places each problem found in a source as a `yog_data::Diagnostic`.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-analysis
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md).

Documentation: [docs.rs](https://docs.rs/yog-analysis), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
