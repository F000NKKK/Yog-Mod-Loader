# yog-runtime

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-runtime.svg)](https://crates.io/crates/yog-runtime) [![docs.rs](https://docs.rs/yog-runtime/badge.svg)](https://docs.rs/yog-runtime)

Yog runtime: the native JNI library loaded by the Fabric, Forge and NeoForge Java hosts, with the C ABI YogApi and the YogBus routing mod calls, events and services.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Native module lifecycle

The 6.1 ABI recognizes the optional `yog_mod_teardown() -> bool` export.
A retiring native generation first refuses new routed calls, waits for admitted
calls, and purges the host's generation-tagged references. Teardown runs with
its library still mapped. Returning false keeps that retired library mapped
and inaccessible rather than unloading code that might still be executing.
The 6.0 registration export remains supported without a teardown symbol.
ABI 6.2 adds `yog_mod_register_v2(api, mod_id) -> bool`: the host prefers
it when present and requires a teardown export. A false result removes
the failed generation from active dispatch and purges its tagged callbacks
before teardown. Minecraft content definitions are not rolled back; a failed
hot reload does not restore the superseded generation.
The ABI hook is a runtime boundary; the SDK remains responsible for draining
its own background work and destroying its owned resources before returning
true.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-runtime
```

Direct workspace dependencies: [`yog-abi`](../yog-abi/README.md), [`yog-body`](../yog-body/README.md), [`yog-book`](../yog-book/README.md), [`yog-core`](../yog-core/README.md), [`yog-data`](../yog-data/README.md), [`yog-dimensions`](../yog-dimensions/README.md), [`yog-event`](../yog-event/README.md), [`yog-font`](../yog-font/README.md), [`yog-formats`](../yog-formats/README.md), [`yog-gfx`](../yog-gfx/README.md), [`yog-graphics`](../yog-graphics/README.md), [`yog-hot-reload`](../yog-hot-reload/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-inventory`](../yog-inventory/README.md), [`yog-logging`](../yog-logging/README.md), [`yog-media`](../yog-media/README.md), [`yog-mirror`](../yog-mirror/README.md), [`yog-registry`](../yog-registry/README.md), [`yog-ui`](../yog-ui/README.md), [`yog-worldgen`](../yog-worldgen/README.md).

Documentation: [docs.rs](https://docs.rs/yog-runtime), [Yog](../../../README.md), [design/bus.md](../../../docs/design/bus.md).

## License

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
