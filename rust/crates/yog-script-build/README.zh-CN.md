# yog-script-build

[English](README.md) | [Русский](README.ru.md) | **简体中文**

[![crates.io](https://img.shields.io/crates/v/yog-script-build.svg)](https://crates.io/crates/yog-script-build) [![docs.rs](https://docs.rs/yog-script-build/badge.svg)](https://docs.rs/yog-script-build)

编译器核心：检查 .ys/.yns 及对应游戏版本的类索引；接受 CLI 提供的项目源码，而不管理项目本身。

要求 Rust 1.100.0。

加载器与工具的内部组件。普通 Rust 模组使用 [yog-api](https://crates.io/crates/yog-api)。

`native::lower_project` 共同检查明确选择进行原生编译的 `.ys` 源文件，并返回独立的 Rust 源代码单元；`native::lower` 处理单个文件。原生生成暂只支持有限数值子集：数值函数与拥有数值字段的类、不可变位置记录（含嵌套标量记录）、直接构造函数、计算访问器、已解析的同类实例和静态调用、同一检查单元中类的公开数值常量以及 while 循环。只读 `in` 一维数组编译为 Rust 借用切片；替换实例拥有的数组必须移动局部值。拒绝借用修改、借用逃逸及不支持的 `ref`/`out` 参数。拥有所有权的一维数组可包含受支持的不可变记录；未初始化的引用数组元素会被拒绝，而不会替换为零值记录。生成的公开类型与签名可由独立 Rust crate 使用。不支持的语法会返回逐文件诊断，不生成部分源代码或回退到 JVM。命令行用法见 [yog-script](../yog-script/README.zh-CN.md)。

普通位置记录还支持仅含表达式 getter 且返回精确支持值类型的计算属性。生成共享接收器访问器，不增加字段，位置布局、相等和哈希保持不变。不支持存储属性、set/init、静态和显式接口属性。

封闭原生类也支持只读属性和单个 i32 索引器的经检查块体、局部值和提前返回。保留共享接收器及公开 Rust 访问器名称；拒绝修改接收器或调用可变实例方法。可通过 `this[i]` 或选定封闭类的拥有或借用实例调用精确检查的标量 getter，无需新存储或动态分派。其他类需要公开 getter；不支持 setter、重载、多参数索引器及通用引用语义。

显式可空的封闭类数组（例如 `Cell?[]`）可作为私有固定长度字段，拥有惰性对象槽。每个槽初始为 null，可存入 null、精确类的新对象或移动的局部值，并支持经检查的 null 判断、直接的公开标量 getter 和精确不逃逸参数的同步 void 调用。小数组内联存储槽，仅在赋值时构造对象；大数组在堆上使用相同的受检索引语义。不支持别名、任意引用数组、对象逃逸或只读字段的变更。

显式非检查的 `u32`/`u64` 到 `i32`/`i64` 转换与 JVM 保持相同整数语义：u32 扩展为 i64 保留无符号值，缩窄保留低 32 位，u64 转为 i64 保留完整的 64 位字。生成的 Rust 使用原生转换，无内存分配或 ABI 更改。此支持不扩展检查转换、其余有符号到无符号转换或无符号算术。

## 检查和源代码

在仓库 rust/ 目录：

```sh
cargo test --locked -p yog-script-build
```

直接工作区依赖：[`yog-data`](../yog-data/README.zh-CN.md), [`yog-home`](../yog-home/README.zh-CN.md), [`yog-ids`](../yog-ids/README.zh-CN.md), [`yog-mappings`](../yog-mappings/README.zh-CN.md), [`yog-script-analyze`](../yog-script-analyze/README.zh-CN.md), [`yog-script-ids`](../yog-script-ids/README.zh-CN.md), [`yog-script-java`](../yog-script-java/README.zh-CN.md), [`yog-script-run`](../yog-script-run/README.zh-CN.md).

文档：[docs.rs](https://docs.rs/yog-script-build), [Yog](../../../README.zh-CN.md), [design/ys.md](../../../docs/design/ys.md)。

## 许可证

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).

### 经检查的可空索引
`ElementAtOrDefault` 对已证明安全的基本类型数组和连续窗口在 JVM 与本机后端
直接索引；安全的筛选和映射在所需元素处停止。缺失或负索引返回 null，而非零。
本机后端目前仅支持在 `??` 或与 `null` 的比较中直接消费可空结果，不扩展
本机可空存储或提供程序 ABI。仅在元素缺失时计算备用表达式。可能抛出异常
或具有副作用的 JVM 表达式仍使用通用 LINQ 路径。

`FirstOrDefault`、`LastOrDefault` 和 `SingleOrDefault` 使用相同的经检查
可空查询计划。连续窗口直接选择端点或检查元素数量；安全的筛选和映射链
不创建中间集合。本机连续 `List<T>` 和经检查的只读基本类型视图也使用同一路径。
JVM 基本类型流仅对选中的标量装箱。空序列返回 null；`SingleOrDefault`
在出现第二个匹配项时仍然报错，不计算备用表达式。可能失败或有副作用的
回调保留通用 JVM LINQ 路径。本机可空存储和 ABI 未扩展。

具体的自有 `List<u8>` 局部变量和字段使用原生 `Vec<u8>` 存储。索引读写、插入、删除、搜索、无符号排序、反转和清空均保留完整的 0–255 范围。`AddRange(in u8[])` 和 `ToArray()` 复制到独立存储。精确的平面 `in List<u8>` 参数借用 `&[u8]`：Count、索引、foreach、搜索及显式转发无需分配；ToArray 特意生成独立副本。禁止修改或让借用逃逸。此改动不扩展借用的字节列表接口、嵌套字节列表、通用 LINQ 数值特化或提供者通信 ABI。
