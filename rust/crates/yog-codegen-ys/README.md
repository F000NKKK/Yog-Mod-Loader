# yog-codegen-ys

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-codegen-ys.svg)](https://crates.io/crates/yog-codegen-ys) [![docs.rs](https://docs.rs/yog-codegen-ys/badge.svg)](https://docs.rs/yog-codegen-ys)

Yog Script, as `yog-codegen` writes it: the bindings a mod's code reaches its generated Rust by (content ids, `.yui` code-behind). Spelled as its reader reads it (`yog_script_analyze::spelling`).

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-codegen-ys
```

Direct workspace dependencies: [`yog-codegen`](../yog-codegen/README.md), [`yog-script-analyze`](../yog-script-analyze/README.md), [`yog-script-ids`](../yog-script-ids/README.md).

Documentation: [docs.rs](https://docs.rs/yog-codegen-ys), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
