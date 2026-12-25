# yog-script-generator

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

独立生成器，可直接运行或受监管；生成经过检查的 Rust 源码、项目绑定、资源与界面。

Rust 1.100.0.

```sh
yog-script-generator --help
yog-script-generator --version
```

实验性异步代码生成（链接本地运行时）：

```sh
yog-script-generator script --runtime PendingWork.ys > PendingWork.g.rs
```

生成的 Rust 需要链接本地 `yog-script-runtime`。标量 Task 输入的状态机使用纯计算调度计划，不启动 I/O 或计时驱动。常规模组构建不会引入这一尚未发布的依赖。

此模式还支持从宿主传入的 `in Scope` 直接解析 `Shared<T>`。Rust 宿主需
链接 `yog-di` 和 `yog-script-runtime`，一并生成服务和限定类型。
参见[共享 Scope 契约](../yog-di/README.zh-CN.md)。

[`yog-script-toolchain`](../yog-script-toolchain/README.md).

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
