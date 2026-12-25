# yog-script-generator

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

Independent generator executable, standalone or supervised. Generates checked Rust source, workspace bindings, resources and UI.

Rust 1.100.0.

```sh
yog-script-generator --help
yog-script-generator --version
```

Automatic native async generation:

```sh
yog-script-generator script PendingWork.ys > PendingWork.g.rs
```

The compiler selects the supported runtime-backed Task ABI automatically.
A purely ready unit keeps its allocation-free task representation. Native mod
generation adds the published `yog-script-runtime` dependency only when needed.
Standalone hosts link it and enter the generated scheduler plan explicitly;
the supported scalar state machines are not general async lowering.

The same experimental source-linked mode supports a borrowed host DI scope
for a direct `Shared<T>` resolution from the bundled System.DependencyInjection
API. Include every generated service/qualifier source and link `yog-di`
as well as `yog-script-runtime` in the Rust host; see the [shared scope
contract](../yog-di/README.md#a-shared-native-host-scope).

[`yog-script-toolchain`](../yog-script-toolchain/README.md).

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
