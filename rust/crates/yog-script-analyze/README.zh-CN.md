# yog-script-analyze

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-script-analyze.svg)](https://crates.io/crates/yog-script-analyze) [![docs.rs](https://docs.rs/yog-script-analyze/badge.svg)](https://docs.rs/yog-script-analyze)

词法、语法、AST、名称解析、类型与借用检查、诊断、语义标记、补全和签名。IDE 语言支持以此分析器为基础。

分析器还为 LSP 内联提示提供编译器推断的局部绑定类型，不在编辑器中猜测类型。同一次项目分析还提供已解析的重载和构造函数的参数名称。

`document_outline` 返回源代码中的声明树（包括展开前的宏声明），保留嵌套符号及精确源范围，无需类型检查成功。

标准 LSP `textDocument/prepareRename` 和 `textDocument/rename` 支持已检查的 Yog Script 源码中的局部绑定。分析器在建议修改后重新检查绑定图，拒绝名称捕获、不明确的宏展开和无效标识符。CLI 还支持在完整的已检查模组快照中重命名普通静态方法和顶层函数，精确保留重载、未保存缓冲区及已关闭文件中的声明身份。生成的文件不会被编辑。命名参数、其他类型成员及 Nanite 补丁操作数暂不支持重命名。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

已解析的方法组在编辑不兼容的委托签名时仍保留方法语义高亮。只有选中兼容的重载后才提供定义跳转；属性和委托类型的局部值保留自身语义角色。

已知成员方法在输入调用括号之前也会高亮显示，包括托管集合和 Yog API 的方法。这不会推断可调用值的类型，也不会在调用完成前选择重载。

泛型约束确认的方法，以及提供游戏类索引时已确认的公开游戏方法，也遵循这一规则。私有、未知成员和通过 getter 读取的值不会被误标为方法。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-script-analyze
```

直接工作区依赖：[`yog-analysis`](../yog-analysis/README.zh-CN.md), [`yog-codegen`](../yog-codegen/README.zh-CN.md), [`yog-data`](../yog-data/README.zh-CN.md), [`yog-event`](../yog-event/README.zh-CN.md), [`yog-home`](../yog-home/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-script-ids`](../yog-script-ids/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-script-analyze), [Yog](../../../README.zh-CN.md), [design/ys.md](../../../docs/design/ys.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
