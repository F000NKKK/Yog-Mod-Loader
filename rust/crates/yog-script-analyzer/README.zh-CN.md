# yog-script-analyzer

[English](README.md) | [Русский](README.ru.md) | **简体中文**

独立的 Yog Script 语言服务器，与构建工具共享编译器分析，通过 stdio 或私有本地监听器提供标准 LSP，不依赖 CLI。

需要 Rust 1.100.0。

## 安装

```sh
cargo install --locked yog-script-analyzer --version 0.2.13
yog-script-analyzer --version
```

配置编辑器通过 `yog-script-analyzer --stdio` 启动，或使用 `--listen <endpoint>` 启动受监督的私有本地监听器。请参阅[协议及编辑器集成参考](LSP.zh-CN.md)了解支持的操作和限制。

## 源码验证

在仓库 `rust/` 目录运行：

```sh
cargo test --locked -p yog-script-analyzer
cargo clippy --locked -p yog-script-analyzer --all-targets -- -D warnings
```

对于项目中仅指定一个受支持 Minecraft 版本的 Nanites 文件（`.yns`），
语义标记、诊断和内联提示使用该版本已有的类索引。编辑器请求不会下载游戏 JAR。
替换或删除索引会使相关分析失效；损坏或版本不一致的索引视为不可用。
多版本目标仍保留保守的无索引模式。构建时的多版本检查保持不变。

Nanites 显式实例成员补全使用同一个精确的缓存索引：建议公开、非静态、非合成方法，以及可读字段与 getter 属性，包括继承成员。同名可读属性优先，每个名称仅提供一次。不虚构签名、声明或参数片段；补全不会下载游戏索引。
