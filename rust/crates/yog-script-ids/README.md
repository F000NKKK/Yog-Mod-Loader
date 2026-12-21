# yog-script-ids

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script-ids.svg)](https://crates.io/crates/yog-script-ids) [![docs.rs](https://docs.rs/yog-script-ids/badge.svg)](https://docs.rs/yog-script-ids)

Yog Script's names, each written once: what the analyzer, the compilers and the tools refer to by name — the System library's types, attributes and namespaces (`system`), the CLR's names of members (`clr`), the library's members tools run by hand (`members`), the game's units (`units`), the Java language's words (`java`), and where the runtime is on the JVM (`jvm`) — a name under another composed of it by literal macros (`concat!`). A language's own syntax stays with its reader or writer.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-script-ids
```

Documentation: [docs.rs](https://docs.rs/yog-script-ids), [Yog](../../../README.md), [design/ys-system-library.md](../../../docs/design/ys-system-library.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
