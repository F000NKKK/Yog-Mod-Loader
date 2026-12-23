# yog-script-analyzer

[English](README.md) | [Русский](README.ru.md) | **简体中文**

独立的 Yog Script 语言服务器，与构建工具共享编译器分析，通过 stdin/stdout 提供标准 LSP，不依赖 CLI。

需要 Rust 1.100.0。

## 安装

```sh
cargo install --locked yog-script-analyzer --version 0.1.0
yog-script-analyzer --version
```

配置编辑器通过 stdio 无参数启动 `yog-script-analyzer`。请参阅[协议及编辑器集成参考](LSP.zh-CN.md)了解支持的操作和限制。

## 源码验证

在仓库 `rust/` 目录运行：

```sh
cargo test --locked -p yog-script-analyzer
cargo clippy --locked -p yog-script-analyzer --all-targets -- -D warnings
```
