# yog-codegen-typescript

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-codegen-typescript.svg)](https://crates.io/crates/yog-codegen-typescript) [![docs.rs](https://docs.rs/yog-codegen-typescript/badge.svg)](https://docs.rs/yog-codegen-typescript)

TypeScript, as `yog-codegen` writes it: the IDE's code.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-codegen-typescript
```

Direct workspace dependencies: [`yog-codegen`](../yog-codegen/README.md).

Documentation: [docs.rs](https://docs.rs/yog-codegen-typescript), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
