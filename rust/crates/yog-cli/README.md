# yog-cli

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-cli.svg)](https://crates.io/crates/yog-cli) [![docs.rs](https://docs.rs/yog-cli/badge.svg)](https://docs.rs/yog-cli)

The command-line tool that scaffolds, checks, builds and packages mods. Its library is an implementation detail for the binary, tests and benchmarks, not a stable external API.

Requires Rust 1.100.0.

Use `yog --help` to discover commands, `yog check` to validate a project, and `yog build` to compile and package a mod. IDEs use `yog prepare` for the generated Cargo manifest and `yog-script-analyzer` for the independent Yog Script language server. See the [language server and editor integration reference](LSP.md) for supported operations, protocol details and safety constraints.

[Changelog](CHANGELOG.md).

## Installation

```sh
cargo install --locked yog-cli --version 0.61.0
yog --help
```

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-cli
```

Direct workspace dependencies: [`yog-abi`](../yog-abi/README.md), [`yog-analysis`](../yog-analysis/README.md), [`yog-body`](../yog-body/README.md), [`yog-book`](../yog-book/README.md), [`yog-codegen`](../yog-codegen/README.md), [`yog-codegen-rust`](../yog-codegen-rust/README.md), [`yog-codegen-ys`](../yog-codegen-ys/README.md), [`yog-data`](../yog-data/README.md), [`yog-event`](../yog-event/README.md), [`yog-font`](../yog-font/README.md), [`yog-formats`](../yog-formats/README.md), [`yog-gfx`](../yog-gfx/README.md), [`yog-graphics`](../yog-graphics/README.md), [`yog-home`](../yog-home/README.md), [`yog-hot-reload`](../yog-hot-reload/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-logging`](../yog-logging/README.md), [`yog-mappings`](../yog-mappings/README.md), [`yog-media`](../yog-media/README.md), [`yog-registry`](../yog-registry/README.md), [`yog-script-analyze`](../yog-script-analyze/README.md), [`yog-script-build`](../yog-script-build/README.md), [`yog-sync`](../yog-sync/README.md), [`yog-ui`](../yog-ui/README.md), [`yog-worldgen`](../yog-worldgen/README.md).

Documentation: [docs.rs](https://docs.rs/yog-cli), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
