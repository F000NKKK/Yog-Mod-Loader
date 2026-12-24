# yog-cli

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-cli.svg)](https://crates.io/crates/yog-cli) [![docs.rs](https://docs.rs/yog-cli/badge.svg)](https://docs.rs/yog-cli)

The command-line tool that scaffolds, checks, builds and packages mods. Its library is an implementation detail for the binary, tests and benchmarks, not a stable external API.

Requires Rust 1.100.0.

The root help lists command groups; use `yog generate --help`, `yog compile --help` or `yog help compile build` for focused help.  `yog check` to validate a project, and `yog build` to compile and package a mod. IDEs use `yog prepare` for the generated Cargo manifest and `yog-script-analyzer` for the independent Yog Script language server. See the [language server and editor integration reference](LSP.md) for supported operations, protocol details and safety constraints.

[Changelog](CHANGELOG.md).

## Installation

```sh
cargo install --locked yog-cli --version 0.62.0
yog --help
```


## Worker services

Source-preview worker mode (not part of the previously published 0.61.0 package).

Each executable supports `--version`; direct worker `--help` shows its own invocation.

The toolchain ships separate executables `yog`, `yog-generator`, `yog-compiler` and `yog-script-analyzer`. The latter three can be supervised independently. Grouped generation and compilation commands automatically connect to their supervised service. Each waits for its own worker, while explicit lifecycle startup requires all three:

```sh
yog services start
yog services status --json --require-ready
yog generate workspace --json
yog compile build release
yog services stop
```

The supervisor uses the selected product and CLI version. It checks each worker via a private local channel, restarts unexpected exits with backoff, and never replays failed jobs automatically. Installer maintenance takes a per-product lock before stopping or replacing tools; Stable and Nightly remain independent. Job output and cancellation use the framed worker protocol; Analyzer retains standard LSP on its own endpoint. The direct worker commands and current editor command paths remain available during migration. The SVG and ICO tool identities live in `icons/`.

### Independent native stages

```sh
yog-generator script CellState.ys > CellState.g.rs
yog-compiler native CellState.g.rs --out libcell.rlib --crate-name cell
```

The same stages are available as `yog generate script` and `yog compile native`. The generator emits the entire checked Rust unit to stdout. The compiler consumes only that unit, uses the pinned Rust compiler and replaces the destination only on success. A Rust mod can link the rlib using `--extern cell=libcell.rlib`; authored public classes and methods retain their generated names. Native lowering supports only the subset documented by [yog-script-build](../yog-script-build/README.md), not arbitrary Yog Script or JVM code.

Editors using a stdio LSP host can launch `yog services lsp`. It relays raw LSP frames through a fresh private connection to the selected analyzer, does not run analysis itself, and exits on a broken session so the editor can initialize and reopen documents again.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-cli
```

Direct workspace dependencies: [`yog-abi`](../yog-abi/README.md), [`yog-analysis`](../yog-analysis/README.md), [`yog-body`](../yog-body/README.md), [`yog-book`](../yog-book/README.md), [`yog-codegen`](../yog-codegen/README.md), [`yog-codegen-rust`](../yog-codegen-rust/README.md), [`yog-codegen-ys`](../yog-codegen-ys/README.md), [`yog-data`](../yog-data/README.md), [`yog-event`](../yog-event/README.md), [`yog-font`](../yog-font/README.md), [`yog-formats`](../yog-formats/README.md), [`yog-gfx`](../yog-gfx/README.md), [`yog-graphics`](../yog-graphics/README.md), [`yog-home`](../yog-home/README.md), [`yog-hot-reload`](../yog-hot-reload/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-logging`](../yog-logging/README.md), [`yog-mappings`](../yog-mappings/README.md), [`yog-media`](../yog-media/README.md), [`yog-registry`](../yog-registry/README.md), [`yog-script-analyze`](../yog-script-analyze/README.md), [`yog-script-build`](../yog-script-build/README.md), [`yog-sync`](../yog-sync/README.md), [`yog-ui`](../yog-ui/README.md), [`yog-worldgen`](../yog-worldgen/README.md).

Documentation: [docs.rs](https://docs.rs/yog-cli), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
