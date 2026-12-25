# yog-script-toolchain

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

Shared project engine and supervised local IPC for Yog tools. It has no executable of its own.

Rust 1.100.0.

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).

### Debug builds and generated Yog Script

The debug build selects the generated native unit's `debug-source-map`
feature. Its object carries the same versioned maps published beside the
authoritative `.g.rs` files, framed as versioned JSON in a dedicated object
section. The source remains in the workspace; ordinary native builds do
not export the section. After a later check regenerates the workspace,
the old linked library retains its original map. Debugger clients should
read it through `yog-symbols` from the actual loaded module; IDE source
mapping and JVM stepping are separate integration steps.
