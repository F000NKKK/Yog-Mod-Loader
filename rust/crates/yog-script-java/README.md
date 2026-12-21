# yog-script-java

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script-java.svg)](https://crates.io/crates/yog-script-java) [![docs.rs](https://docs.rs/yog-script-java/badge.svg)](https://docs.rs/yog-script-java)

Yog Script compiled to Java: a checked source written as one Java class — its methods static, its types nested — on `java-common`'s runtime (`dev.yog.script`) and bus (`dev.yog.api`), for `javac` to make the bytecode the hosts load.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-script-java
```

Direct workspace dependencies: [`yog-analysis`](../yog-analysis/README.md), [`yog-codegen`](../yog-codegen/README.md), [`yog-codegen-java`](../yog-codegen-java/README.md), [`yog-data`](../yog-data/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-script-analyze`](../yog-script-analyze/README.md), [`yog-script-ids`](../yog-script-ids/README.md).

Documentation: [docs.rs](https://docs.rs/yog-script-java), [Yog](../../../README.md), [design/ys.md](../../../docs/design/ys.md).

## License

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
