# yog-script-generator

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

独立生成器，可直接运行或受监管；生成经过检查的 Rust 源码、项目绑定、资源与界面。

Rust 1.100.0.

```sh
yog-script-generator --help
yog-script-generator --version
```

自动原生异步代码生成：

```sh
yog-script-generator script PendingWork.ys > PendingWork.g.rs
```

编译器自动选择受支持的运行时 Task ABI；已完成任务保持无分配表示。模组构建仅在需要时引入已发布的 `yog-script-runtime`。独立 Rust 宿主链接运行时并显式进入生成的调度计划；尚非完整异步降级。

此模式还支持从宿主传入的 `in Scope` 直接解析 `Shared<T>`。Rust 宿主需
链接 `yog-di` 和 `yog-script-runtime`，一并生成服务和限定类型。
参见[共享 Scope 契约](../yog-di/README.zh-CN.md)。

[`yog-script-toolchain`](../yog-script-toolchain/README.md).

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
