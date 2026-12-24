# yog-script-generator

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

Independent generator executable, standalone or supervised. Generates checked Rust source, workspace bindings, resources and UI.

Rust 1.100.0.

```sh
yog-script-generator --help
yog-script-generator --version
```

Experimental source-linked async generation:

```sh
yog-script-generator script --runtime PendingWork.ys > PendingWork.g.rs
```

The generated Rust must link the local `yog-script-runtime` crate.
It emits a compute-only scheduler plan and scalar Task-input state machines.
Normal mod builds and the default `script` command do not enable this
unpublished runtime dependency.

[`yog-script-toolchain`](../yog-script-toolchain/README.md).

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
