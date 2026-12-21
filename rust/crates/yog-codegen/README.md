# yog-codegen

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-codegen.svg)](https://crates.io/crates/yog-codegen) [![docs.rs](https://docs.rs/yog-codegen/badge.svg)](https://docs.rs/yog-codegen)

The toolkit Yog's code generators are written with — what holds in any language: the traits a language implements to be generated (`Comments`, `Literals`, `Identifiers`, `Blocks`), names in each case, quoting by a language's escapes, the header every generated file opens with, an indenting writer, and writes that leave unchanged files be. The languages themselves are their own crates (`yog-codegen-java`, …).

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-codegen
```

Documentation: [docs.rs](https://docs.rs/yog-codegen), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
