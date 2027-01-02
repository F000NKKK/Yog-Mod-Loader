# yog-script-analyzer

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

Standalone Yog Script language server, powered by the same compiler analysis as the build tool. It implements standard LSP over stdio or a private local listener, independently of the CLI.

Requires Rust 1.100.0.

## Installation

```sh
cargo install --locked yog-script-analyzer --version 0.2.18
yog-script-analyzer --version
```

Configure an editor to launch `yog-script-analyzer --stdio` for standard stdio transport, or start a supervised local listener with `--listen <endpoint>`. See [protocol and editor integration](LSP.md) for supported operations and constraints.

## Source and verification

From the repository’s `rust/` directory:

```sh
cargo test --locked -p yog-script-analyzer
cargo clippy --locked -p yog-script-analyzer --all-targets -- -D warnings
```

For a project Nanites file (`.yns`) targeting exactly one supported Minecraft
version, semantic tokens, diagnostics and inlay analysis use that version's
already cached class index when available. They never fetch game jars in an
editor request. Replaced or removed indexes invalidate the relevant analysis;
a damaged or wrongly versioned entry is treated as unavailable. Multi-version
targets retain the conservative unindexed view. Build-time multi-version checks are unchanged.

Explicit instance member completion uses the same exact cached index for Nanites: public non-static, non-synthetic methods, inherited readable fields and getter-style properties. A spelling is offered only once; a readable property takes precedence over the same method spelling. No guessed signatures, declarations, or argument snippets; no class-index download for completion.
