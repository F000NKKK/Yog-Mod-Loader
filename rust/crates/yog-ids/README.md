# yog-ids

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-ids.svg)](https://crates.io/crates/yog-ids) [![docs.rs](https://docs.rs/yog-ids/badge.svg)](https://docs.rs/yog-ids)

yog-ids — the names every part of Yog shares, defined once: namespaces, kinds of content, typed-value words, image-source schemes, separators and Yog's own ids. The lowest crate: everything above takes these from here (composing its own constants with `concatcp!` / `id!`); the IDE (TypeScript) and the hosts (Java) get them generated (`export`).

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-ids
```

Direct workspace dependencies: [`yog-codegen`](../yog-codegen/README.md), [`yog-codegen-java`](../yog-codegen-java/README.md), [`yog-codegen-typescript`](../yog-codegen-typescript/README.md).

Documentation: [docs.rs](https://docs.rs/yog-ids), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
