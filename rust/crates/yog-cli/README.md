# yog-cli

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-cli.svg)](https://crates.io/crates/yog-cli) [![docs.rs](https://docs.rs/yog-cli/badge.svg)](https://docs.rs/yog-cli)

The command-line tool that scaffolds, checks, builds and packages mods. The shared project implementation lives in `yog-script-toolchain`; the CLI coordinates independently installed workers.

Requires Rust 1.100.0.

The root help lists command groups; use `yog generate --help`, `yog compile --help` or `yog help compile build` for focused help.  `yog check` to validate a project, and `yog build` to compile and package a mod. IDEs use `yog prepare` for the generated Cargo manifest and `yog-script-analyzer` for the independent Yog Script language server. See the [language server and editor integration reference](LSP.md) for supported operations, protocol details and safety constraints.

[Changelog](CHANGELOG.md).

## Installation

Commands for the upcoming release (these versions are not yet published):

```sh
cargo install --locked yog-cli --version 0.64.10
cargo install --locked yog-script-generator --version 0.2.10
cargo install --locked yog-script-compiler --version 0.2.10
cargo install --locked yog-script-analyzer --version 0.2.10
yog --help
```


## Worker services

Source preview for the next release: the workers are installed as separate crates, not bundled in `yog-cli`.

Each executable supports `--version`; direct worker `--help` shows its own invocation.

The toolchain ships separate executables `yog`, `yog-script-generator`, `yog-script-compiler` and `yog-script-analyzer`. The latter three can be supervised independently. Grouped generation and compilation commands automatically connect to their supervised service. Each waits for its own worker, while explicit lifecycle startup requires all three:

```sh
yog services start
yog services status --json --require-ready
yog generate workspace --json
yog compile build release
yog services stop
```

The supervisor uses the selected product and CLI version. It checks each worker via a private local channel, restarts unexpected exits with backoff, and never replays failed jobs automatically. Installer maintenance takes a per-product lock before stopping or replacing tools; Stable and Nightly remain independent. Job output and cancellation use the framed worker protocol; Analyzer retains standard LSP on its own endpoint. The direct worker commands and current editor command paths remain available during migration. Each executable’s SVG and ICO identity lives in its own crate’s `icons/`.

### Independent native stages

```sh
yog-script-generator script CellState.ys > CellState.g.rs
yog-script-compiler native CellState.g.rs --out libcell.rlib --crate-name cell
```

The same stages are available as `yog generate script` and `yog compile native`. The generator emits the entire checked Rust unit to stdout. The compiler consumes only that unit, uses the pinned Rust compiler and replaces the destination only on success. A Rust mod can link the rlib using `--extern cell=libcell.rlib`; authored public classes and methods retain their generated names. Native lowering supports only the subset documented by [yog-script-build](../yog-script-build/README.md), not arbitrary Yog Script or JVM code.

Editors using a stdio LSP host can launch `yog services lsp`. It relays raw LSP frames through a fresh private connection to the selected analyzer, does not run analysis itself, and exits on a broken session so the editor can initialize and reopen documents again.

For projects containing YUI, the bridge asks the selected generator to prepare editor bindings before relaying the first LSP frame. It keeps valid screens available even if a different screen is malformed, writes diagnostics to stderr, and does not prepare or build the native workspace. To run that step explicitly, use `yog generate ui --editor`.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo build --locked -p yog-cli -p yog-script-generator -p yog-script-compiler --bins
cargo test --locked -p yog-cli -p yog-script-toolchain
```

Direct workspace dependency: [`yog-script-toolchain`](../yog-script-toolchain/README.md).

Documentation: [docs.rs](https://docs.rs/yog-cli), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
