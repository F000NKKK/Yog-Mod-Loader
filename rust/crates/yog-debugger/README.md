# yog-debugger

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-debugger.svg)](https://crates.io/crates/yog-debugger) [![docs.rs](https://docs.rs/yog-debugger/badge.svg)](https://docs.rs/yog-debugger)

Native debugger for Yog mods — breakpoints, source steps, threads, locals — on Linux (`ptrace`), Windows (the debug API) and macOS (Mach exception ports), x86-64 and AArch64; speaking a minimal subset of the Debug Adapter Protocol (see `dap`) so Yog-IDLE (or any DAP client) can drive it. `target` is what each system's backend offers, `Debugger` the debugging built on it.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

On macOS, the debugger uses the token-based Mach thread suspension pair when
the running OS provides both functions. Older supported macOS releases use
the original paired thread operations. Each held thread is resumed or cleaned
up independently; a consumed suspension token is never reused.


## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-debugger
```

Direct workspace dependencies: [`yog-hot-reload`](../yog-hot-reload/README.md), [`yog-symbols`](../yog-symbols/README.md).

Documentation: [docs.rs](https://docs.rs/yog-debugger), [Yog](../../../README.md).

## License

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
