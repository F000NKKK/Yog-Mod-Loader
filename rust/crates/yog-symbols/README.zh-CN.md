# yog-symbols

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-symbols.svg)](https://crates.io/crates/yog-symbols) [![docs.rs](https://docs.rs/yog-symbols/badge.svg)](https://docs.rs/yog-symbols)

从带调试符号的模组原生库解析 DWARF 地址和源码位置，用于调试器及诊断。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-symbols
```

直接工作区依赖：[`yog-ids`](../yog-ids/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-symbols), [Yog](../../../README.zh-CN.md)。

## 许可证

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).

### 原生 Yog Script 源映射

`yog compile build debug` 将版本 1 的 JSON 源映射写入原生模块自身的节。
`SymbolTable::script_source_map()` 从与符号表相同的对象字节读取映射，
`native_script_source_map(path)` 无需加载 DWARF 即可读取该节。
普通或旧版构建返回 `None`。元数据不包含源文本。
调试器应使用实际加载的唯一模块文件，按模块代次保留映射，
并在跳转到当前工作区之前验证源文件和生成文件的指纹。
`yog check` 不会修改已加载原生库中的映射。
