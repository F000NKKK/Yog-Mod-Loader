# yog-home

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-home.svg)](https://crates.io/crates/yog-home) [![docs.rs](https://docs.rs/yog-home/badge.svg)](https://docs.rs/yog-home)

yog-home — Yog's home on a machine (`~/.yog`, or `$YOG_HOME`).

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

Hosts can scope component resolution with `Home::components_for_product` or `Resolver::for_product`. The Installer-owned `component-ownership.toml` pins exact versions; when multiple are selected, the newest selected installed version wins. Missing pinned versions do not select an unpinned receipt. CLI processes inherit `YOG_PRODUCT_ID`; user overrides in `local.toml` still take priority.

Selected external tools are recorded separately from managed installations. A pinned JDK must still match its declared version and contain both Java executables; a missing or changed JDK is reported instead of falling back to PATH. The CLI keeps the compiler required by the mod ABI, and refuses a product profile which excludes it.

When a terminal project explicitly selects an SDK, a missing exact component may reuse a live external binding recorded by a product that pins that same version. An existing exact managed component takes precedence; conflicting live external paths are rejected. Named product resolution, explicit local overrides, and both Installer receipt files remain unchanged. The SDK launcher and worker startup still verify executable identity.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-home
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-logging`](../yog-logging/README.md).

Documentation: [docs.rs](https://docs.rs/yog-home), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
