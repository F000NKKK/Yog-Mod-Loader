# yog-data

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-data.svg)](https://crates.io/crates/yog-data) [![docs.rs](https://docs.rs/yog-data/badge.svg)](https://docs.rs/yog-data)

建立在 Substrate Data 上的 Yog 领域模型：内容类型、标签、.yres、本地化键、文本、图片和颜色；导出 Value、Schema 及编码 API。

要求 Rust 1.100.0。

## 依赖

```sh
cargo add yog-data@0.15.2
```

普通模组通常只需 [yog-api](https://crates.io/crates/yog-api) facade。

## Minecraft NBT

`yog_api::nbt` 提供 Java Edition 未压缩二进制 NBT 的类型化读写：
12 种有效载荷类型、同构列表、有名称的文件根和匿名网络根。读取时限制嵌套深度，
并允许配置字节数和值数量预算。字符串使用规范的 Java modified UTF-8，
拒绝不成对的 UTF-16 代理项。`yog_api::snbt::SnbtCompound` 按结构编辑 SNBT 文本，
保留其余字节。`snbt::read_value` 与 `write_value` 使用与二进制 NBT 相同的
`NbtValue` 模型。经典 SNBT 保留数值类型、数组、有限浮点数和字符串；不支持的异构列表、
非有限浮点数及有类型的空列表在相应转换时显式拒绝，避免静默丢失。
这些编解码器用于基础设施；模组作者使用类型化 SDK 与 Yog Data，Minecraft 序列化由宿主适配器负责。
`read_modern_value` 和 `write_modern_value` 支持 Minecraft 1.21.5 的数字、
数组、混合列表和数字 Unicode 转义。写入时恢复混合列表的逻辑元素，
不暴露二进制包装；无法无损重建的值会被拒绝。
命名 Unicode 转义、SNBT 运算、压缩及 Rust/Yog Script 剩余原始数据调用的迁移尚未完成。

在传输边界，`nbt::NbtCompoundEncoding` 使用同一个类型化复合标签模型读写匿名网络
NBT、经典 SNBT 或现代 SNBT。宿主适配器明确选择格式，不自动回退到其他方言。
写入借用复合标签树而不复制它。有名称的文件根和压缩仍属于独立接口；
现有游戏服务的原始数据调用尚未迁移。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-data
```

直接工作区依赖：[`yog-codegen`](../yog-codegen/README.zh-CN.md), [`yog-codegen-typescript`](../yog-codegen-typescript/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-logging`](../yog-logging/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-data), [Yog](../../../README.zh-CN.md), [design/yog-data.md](../../../docs/design/yog-data.md)。

## 许可证

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
