# yog-cli

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-cli.svg)](https://crates.io/crates/yog-cli) [![docs.rs](https://docs.rs/yog-cli/badge.svg)](https://docs.rs/yog-cli)

yog 命令创建项目、检查及构建 Rust/YS 模组、生成资源并打包 .yog。crate 内的库用于 CLI、测试和基准，不提供稳定的外部 API。

开发中（0.59.0 之后）：标准 `workspace/symbol` 使用分析器的源码大纲，在打开的缓冲区和未打开的 Yog 项目文件中进行不区分大小写的模糊声明搜索。

`yog lsp` 提供标准 LSP 内联提示，包括推断类型和已解析的参数名称，无需编辑器专用推断。

标准 `textDocument/documentSymbol` 请求返回当前打开文档的声明树，包括源代码中编写的宏，以及归入最近具名声明的局部函数（包括 lambda 表达式中的局部函数）。未支持层级符号的客户端会收到带容器名称的扁平列表。

无歧义的局部函数支持在声明、递归调用和方法组上使用 F2。编译器选择的引用图必须保持不变；有歧义的局部重载会被拒绝。 在局部函数声明、递归调用和方法组上悬停时，将显示其原始签名和 `///` 文档。 局部函数补全也会显示词法作用域中声明的原始签名及文档，包括 lambda 中位于光标之后的声明。

命名 goto 标签拥有独立的词法身份及语义标记类型。F12、引用、F2 与补全仅使用可达标签，不会混用同名变量或其他函数中的标签。

宏、属性、生命周期和类型参数的补全项在标准 LSP 补全类型之外，还通过条目数据提供显式语义标记类型。

标准 LSP `textDocument/prepareRename` 和 `textDocument/rename` 支持已检查的 Yog Script 源码中的局部绑定。分析器在建议修改后重新检查绑定图，拒绝名称捕获、不明确的宏展开和无效标识符。CLI 还支持在完整的已检查模组快照中重命名普通静态方法、顶层函数及无显式基类型的密封类实例方法及普通类中显式声明的私有实例方法，精确保留重载、未保存缓冲区及已关闭文件中的声明身份。生成的文件不会被编辑。若项目存在错误或生成文件中的引用，准备请求会在提供重命名之前拒绝重构。受支持的函数和方法的参数重命名涵盖声明、词法引用和已解析的命名实参标签。命名实参须与声明的参数位置一致，目前不支持任意重排或跳过前面的参数。这些类的普通字段及非虚属性也支持重命名，包括对象初始化器、属性模式和必需的 init 属性。非泛型且无特性的枚举成员也可在已检查的构造和模式中重命名；未解析的同名标识符会阻止此重构。无特性的类和结构体（包括精确区分泛型参数数量的泛型类型）以及非泛型无特性的枚举支持已检查的类型名重命名，包括显式构造函数名及已解析的模式限定符。源文件本身不会重命名。词法作用域中的类型参数支持精确重命名，包括 where 约束；LSP 声明 typeParameter 语义类型。显式生命周期参数也支持引用查找及 F2（输入带撇号的完整名称）；内置 'static 不可重命名。文件局部声明式宏支持在声明和宏规则中的调用上使用 F2；重命名必须保持完整展开后的词法记号流不变，且不得与内置宏或未解析名称冲突。保存或同步字段、其他类型成员及 Nanite 补丁操作数暂不支持重命名。

要求 Rust 1.100.0。

## 编辑器重构（开发版）

标准 `textDocument/codeAction` 端点提供经过检查的局部变量和函数提取、局部变量内联、接口实现、接口提取和成员上移。项目快照包含未保存缓冲区和已关闭的手写源码；若编译器或绑定图验证失败，则不提供该操作。Extract Interface 从受支持的、具有基本类型签名的公共实例方法构建默认的 `I<ClassName>` 契约。顶层接口可以提取到新的同目录 `.ys` 文件，顶层类、结构体、record 或接口也可以在源码绑定保持不变时移动到独立文件。仅对声明了 `workspaceEdit.documentChanges` 和 `resourceOperations: ["create"]` 的客户端提供文件创建操作，绝不覆盖已有文件。

Pull Members Up 在所有实现均精确匹配时，将方法契约和只读/可读写属性契约上移至同一文件中的直接接口。对于只含基本类型表达式或单一 return 的、与接收者无关的方法，以及计算型 getter，在基类恰好有一个派生类、派生类没有后代且全部源码绑定保持不变时，可以移动到同一文件中的直接基类。依赖实例的复杂方法体、partial 类型、生成的代码、不明确的重载和不受支持的命名空间/导入迁移均会被拒绝。这些是开发分支的功能，并不表示已发布的 CLI 版本已经具备这些功能。


可选扩展 `workspace/semanticTokensPreview` 通过 `experimental.semanticTokensPreview` 声明。它使用相同的语义标记图例，分析工作区内有限的拟议文档快照，而不修改编辑器实时版本、不创建文件、不发布诊断。

`yog prepare` 为 IDE 生成 `obj/Cargo.toml`、工具链配置和 Rust 绑定，不运行 Cargo，不更新依赖锁文件，不修改 VS Code 设置，也不验证 Yog Script。编辑过程中，资源、内容和界面生成会尽量继续；`yog check` 与 `yog build` 仍会拒绝错误。标准输出为清单的绝对路径；带 `--json` 时输出含 `manifestPath` 字段的对象。配置 Rust 语言服务器的关联项目时请使用此路径。依赖解析由语言服务器负责，因此它必须能够访问所需 crate 的源码。

## 安装

```sh
cargo install --locked yog-cli --version 0.60.0
yog --help
```

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-cli
```

直接工作区依赖：[`yog-abi`](../yog-abi/README.zh-CN.md), [`yog-analysis`](../yog-analysis/README.zh-CN.md), [`yog-body`](../yog-body/README.zh-CN.md), [`yog-book`](../yog-book/README.zh-CN.md), [`yog-codegen`](../yog-codegen/README.zh-CN.md), [`yog-codegen-rust`](../yog-codegen-rust/README.zh-CN.md), [`yog-codegen-ys`](../yog-codegen-ys/README.zh-CN.md), [`yog-data`](../yog-data/README.zh-CN.md), [`yog-event`](../yog-event/README.zh-CN.md), [`yog-font`](../yog-font/README.zh-CN.md), [`yog-formats`](../yog-formats/README.zh-CN.md), [`yog-gfx`](../yog-gfx/README.zh-CN.md), [`yog-graphics`](../yog-graphics/README.zh-CN.md), [`yog-home`](../yog-home/README.zh-CN.md), [`yog-hot-reload`](../yog-hot-reload/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-logging`](../yog-logging/README.zh-CN.md), [`yog-mappings`](../yog-mappings/README.zh-CN.md), [`yog-media`](../yog-media/README.zh-CN.md), [`yog-registry`](../yog-registry/README.zh-CN.md), [`yog-script-analyze`](../yog-script-analyze/README.zh-CN.md), [`yog-script-build`](../yog-script-build/README.zh-CN.md), [`yog-sync`](../yog-sync/README.zh-CN.md), [`yog-ui`](../yog-ui/README.zh-CN.md), [`yog-worldgen`](../yog-worldgen/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-cli), [Yog](../../../README.zh-CN.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
