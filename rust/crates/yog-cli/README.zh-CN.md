# yog-cli

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-cli.svg)](https://crates.io/crates/yog-cli) [![docs.rs](https://docs.rs/yog-cli/badge.svg)](https://docs.rs/yog-cli)

yog 命令创建项目、检查及构建 Rust/YS 模组、生成资源并打包 .yog。crate 内的库用于 CLI、测试和基准，不提供稳定的外部 API。

要求 Rust 1.100.0。

根帮助按组组织命令；使用 `yog generate --help`、`yog compile --help` 或 `yog help compile build` 查看详细参数。`yog check` 检查项目，`yog build` 编译并打包模组。IDE 通过 `yog prepare` 生成 Cargo 清单，通过 `yog-script-analyzer` 启动独立的 Yog Script 语言服务器。有关协议、支持的操作和安全限制，请参阅[编辑器集成参考](LSP.zh-CN.md)。

[更新日志](CHANGELOG.zh-CN.md).

## 安装

```sh
cargo install --locked yog-cli --version 0.62.0
yog --help
```


## 工具服务

当前源代码中的服务模式（不属于已发布的 0.61.0 软件包）。

每个可执行文件均支持 `--version`；工作进程的 `--help` 显示自身的命令用法。

工具链提供独立的 `yog`、`yog-generator`、`yog-compiler` 和 `yog-script-analyzer` 可执行文件。后三者独立监管。生成与编译命令自动连接各自受监管的服务，仅等待所需的工作进程；显式启动要求三个服务全部就绪：

```sh
yog services start
yog services status --json --require-ready
yog generate workspace --json
yog compile build release
yog services stop
```

监管器按所选产品和 CLI 版本运行，通过私有本地通道执行健康检查，意外退出后退避重启，不自动重放失败任务。Installer 在停止和替换工具前持有产品维护锁，Stable 与 Nightly 相互隔离。任务输出和取消使用帧协议，Analyzer 在独立端点保留标准 LSP。迁移期间保留直接工作进程命令和现有编辑器调用。SVG 和 ICO 图标位于 `icons/`。

### 独立原生构建阶段

```sh
yog-generator script CellState.ys > CellState.g.rs
yog-compiler native CellState.g.rs --out libcell.rlib --crate-name cell
```

也可以通过 `yog generate script` 和 `yog compile native` 调用上述阶段。生成器将完整检查后的 Rust 编译单元输出到 stdout；编译器仅使用该单元和固定版本的 Rust，成功后才替换目标文件。Rust 模组可以通过 `--extern cell=libcell.rlib` 链接库，生成的公共类和方法名称保持不变。原生生成仅支持 [yog-script-build](../yog-script-build/README.zh-CN.md) 文档中的语言子集，并不支持任意 Yog Script 或 JVM 代码。

支持标准 LSP stdio 的编辑器可以启动 `yog services lsp`。该命令通过新的私有连接转发原始 LSP 帧，不在自身进程中执行分析；会话断开后退出，使编辑器可以重新初始化并打开文档。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-cli
```

直接工作区依赖：[`yog-abi`](../yog-abi/README.zh-CN.md), [`yog-analysis`](../yog-analysis/README.zh-CN.md), [`yog-body`](../yog-body/README.zh-CN.md), [`yog-book`](../yog-book/README.zh-CN.md), [`yog-codegen`](../yog-codegen/README.zh-CN.md), [`yog-codegen-rust`](../yog-codegen-rust/README.zh-CN.md), [`yog-codegen-ys`](../yog-codegen-ys/README.zh-CN.md), [`yog-data`](../yog-data/README.zh-CN.md), [`yog-event`](../yog-event/README.zh-CN.md), [`yog-font`](../yog-font/README.zh-CN.md), [`yog-formats`](../yog-formats/README.zh-CN.md), [`yog-gfx`](../yog-gfx/README.zh-CN.md), [`yog-graphics`](../yog-graphics/README.zh-CN.md), [`yog-home`](../yog-home/README.zh-CN.md), [`yog-hot-reload`](../yog-hot-reload/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-logging`](../yog-logging/README.zh-CN.md), [`yog-mappings`](../yog-mappings/README.zh-CN.md), [`yog-media`](../yog-media/README.zh-CN.md), [`yog-registry`](../yog-registry/README.zh-CN.md), [`yog-script-analyze`](../yog-script-analyze/README.zh-CN.md), [`yog-script-build`](../yog-script-build/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md), [`yog-ui`](../yog-ui/README.zh-CN.md), [`yog-worldgen`](../yog-worldgen/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-cli), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
