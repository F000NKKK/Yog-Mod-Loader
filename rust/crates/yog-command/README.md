# yog-command

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-command.svg)](https://crates.io/crates/yog-command) [![docs.rs](https://docs.rs/yog-command/badge.svg)](https://docs.rs/yog-command)

Command domain — the context passed to a command handler.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-command@0.9.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-command
```

Direct workspace dependencies: [`yog-ids`](../yog-ids/README.md).

Documentation: [docs.rs](https://docs.rs/yog-command), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
