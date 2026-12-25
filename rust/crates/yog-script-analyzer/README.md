# yog-script-analyzer

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

Standalone Yog Script language server, powered by the same compiler analysis as the build tool. It implements standard LSP over stdio or a private local listener, independently of the CLI.

Requires Rust 1.100.0.

## Installation

```sh
cargo install --locked yog-script-analyzer --version 0.2.0
yog-script-analyzer --version
```

Configure an editor to launch `yog-script-analyzer --stdio` for standard stdio transport, or start a supervised local listener with `--listen <endpoint>`. See [protocol and editor integration](LSP.md) for supported operations and constraints.

## Source and verification

From the repository’s `rust/` directory:

```sh
cargo test --locked -p yog-script-analyzer
cargo clippy --locked -p yog-script-analyzer --all-targets -- -D warnings
```
