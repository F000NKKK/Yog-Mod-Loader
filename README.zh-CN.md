<div align="center">

<a id="top"></a>

# 🗝️ Yog

### 使用 Rust 或 Yog Script 编写 Minecraft 模组：一个 .yog 文件，支持 Fabric、NeoForge 和 Forge

[![yog-api](https://img.shields.io/crates/v/yog-api.svg?label=yog-api&cacheSeconds=86400)](https://crates.io/crates/yog-api)
[![docs.rs](https://img.shields.io/docsrs/yog-api?cacheSeconds=86400)](https://docs.rs/yog-api)
[![yog-cli](https://img.shields.io/crates/v/yog-cli.svg?label=yog-cli&cacheSeconds=86400)](https://crates.io/crates/yog-cli)
[![Downloads](https://img.shields.io/crates/d/yog-api.svg?cacheSeconds=86400)](https://crates.io/crates/yog-api)
[![Loader: AGPL-3.0](https://img.shields.io/badge/loader-AGPL--3.0-blue.svg)](LICENSE)
[![API: MIT OR Apache-2.0](https://img.shields.io/badge/API-MIT%20OR%20Apache--2.0-blue.svg)](LICENSING.md)
[![Rust 1.100](https://img.shields.io/badge/Rust-1.100-orange.svg)](rust-toolchain.toml)

![Fabric](https://img.shields.io/badge/Fabric-1.19.2%20%7C%201.20.1%20%7C%201.21.1%20%7C%2026.2-dbd0b4)
![NeoForge](https://img.shields.io/badge/NeoForge-1.20.1%20%7C%201.21.1%20%7C%2026.2-e68c37)
![Forge](https://img.shields.io/badge/Forge-1.19.2%20%7C%201.20.1%20%7C%201.21.1%20%7C%2026.2-1e2d47)
![Linux](https://img.shields.io/badge/Linux-x86__64%20%7C%20aarch64-success)
![Windows](https://img.shields.io/badge/Windows-x86__64-success)
![macOS](https://img.shields.io/badge/macOS-x86__64%20%7C%20aarch64-success)

🇺🇸 [English](README.md) | 🇷🇺 [Русский](README.ru.md) | 🇨🇳 **简体中文**

[概览](#-概览) • [功能](#-核心功能) • [快速开始](#-快速开始) • [示例](#-示例) • [CLI](#-yog-cli) • [架构](#-架构) • [构建](#-构建加载器) • [文档](#-文档)

</div>

---

## 📖 概览

**Yog** 是使用 Rust 或 Yog Script 编写 Minecraft 模组的加载器。Rust 模组依赖 [yog-api](https://crates.io/crates/yog-api)，Yog Script 的 .ys 源码编译为 JVM 字节码。`yog build` 为目标平台构建原生库及相应游戏版本的脚本，并将资源打包成一个 .yog 文件。把文件放入 yog-mods/，即可在支持的 Fabric、NeoForge、Forge 和游戏版本中运行。支持 Linux、Windows、macOS。

Java 侧为每个加载器提供薄宿主，通过 JNI 将游戏事件转发给 yog-runtime；宿主本身加载 Yog Script jar。

<p align="center"><img src="docs/images/pipeline.svg" alt="构建过程：源码通过 yog build 打包成适用于各 Yog 宿主的 .yog" width="900"></p>

### 🎯 为什么选择 Yog？

- **Rust**：Cargo 依赖、类型检查和测试，模组代码不用直接编写 Mixin 或维护游戏 mappings。
- **Yog Script**：C# 风格语法、Rust 风格枚举、match、Result 和借用检查；JVM 脚本模组开发无需 Rust 原生编译。
- **一个 .yog 文件**：三个加载器，四个游戏版本，五个原生平台。
- **声明式内容**：.yui 及编译绑定、.yres 文本和图像、.yblock/.yitem 内容定义。
- **开发工具链**：Yog CLI、[Yog-IDLE](https://github.com/F000NKKK/Yog-IDLE) 的界面和媒体设计器、调试及热重载；[Yog Installer](https://github.com/F000NKKK/Yog-Installer) 管理 SDK、JDK 和 Rust。
- **开放的模组 API**：模组 API 使用 MIT OR Apache-2.0，加载器核心使用 AGPL。

## 🌟 核心功能

### 游戏 API

- 一个类型化消息总线承载事件及操作；Pre 可以取消，Post 用于观察。模组可提供自己的服务。
- 世界、玩家、实体、物品栏、NBT、天气、药水效果、属性、维度传送、粒子和声音。
- 普通及类型化命令；内容注册、物品、方块、食物、燃料、连接方块、配方、创造模式选项卡。
- 红石、方块状态、区域、物品冷却及骑乘；自定义维度、区块生成、生物群系、结构及生成特性。
- 命名网络频道及 Schema 类型化 Yog Data 包；服务器发送权限在 yog.toml 声明。客户端模组可加入未安装 Yog 的服务器。
- Nanites：通过 Mojang 名称及 #[nanite] 类型化访问游戏或 Java 模组；共享内存 mirror 零复制式读取热点数据。
- yog-body 骨骼和动画、变形、镜头和移动；yog-worldgen 声明式地形。
- 作用域持久化 Storage、Config、tick 任务及 #[yog_export] 模组间调用。

### 客户端、图形与 UI

- yog-gfx：缓冲区、着色器、纹理、绘制状态、HUD/世界渲染、draw2d 文本、图像和实体。
- yog-ui：retained-mode 控件、flexbox、WPF Grid、滚动、文本输入及焦点。
- yog-kit：.yui MVVM、编译绑定 x:Bind、命令、模板列表、样式及 TestHost 测试。
- .yui Component 可复用类型化属性和事件；item、block、sprite、mod 图像别名由宿主解析。
- yog-book：Patchouli 风格指南书、流式分页、配方、图像、实体和多方块；游戏与 IDLE 同一渲染器。
- yog-inventory：真实 Minecraft Container/Menu。
- yog-media 与 yog-font：图像、AV1 视频、自定义字体、shaping 与连字。

### 资源和内容

- .yres 资源：文本及语言变体、图像、声音、颜色、数值；resources! 生成类型化访问器及 Minecraft lang。
- @res:Set.key 可用于 .yui、内容、书籍和 yog.toml。
- Yog 文本支持嵌套格式标记和花括号转义。
- .yblock/.yitem、.yrecipe、.ybook 可声明式生成资源、状态、掉落物及配方。
- 支持导入 resourcepack 和 Blockbench 文件。

### Yog Script

- .ys 语言采用 C# 风格语法，支持泛型、枚举、match、Result、借用检查；.yns 用于游戏 nanite 访问。
- yog-script-run 解释执行已检查的代码，用于编译期宏、常量及测试；yog-script-java 生成 Java，由 javac 构建每个目标版本的字节码。
- 支持过程宏、派生宏、属性宏，以及 Service、Event、Provide 的 Rust 总线互操作。
- 项目及单文件目标可配置；当前支持 JVM，Rust 目标被明确拒绝，尚未实现完整原生 Script 编译。这是稳定 0.7 的后续工作。

### 开发体验

- 控制通道支持热重载和资源重载。
- Windows、Linux 和 macOS 的原生 DAP 调试及 DWARF 符号。
- Yog Data 是统一的数据模型、文本和二进制格式，支持转换与可读 Git diff。
- cargo-zigbuild 跨平台；YOG_TARGETS 可限制输出目标，缩短本地构建时间。

## 💻 支持的平台

| 加载器 | Minecraft | 工具链 | Java |
|---|---|---|:---:|
| **Fabric** | 1.19.2 | loader ≥ 0.15.11, fabric-api 0.77.0 | 17 |
| | 1.20.1 | loader ≥ 0.15.11, fabric-api 0.92.2 | 17 |
| | 1.21.1 | loader ≥ 0.16.9, fabric-api 0.115.6 | 21 |
| | 26.2 | Loom 1.19.1, loader ≥ 0.19.5, fabric-api 0.161.0 | 25 |
| **NeoForge** | 1.20.1 | NeoForge 47.1.106 | 17 |
| | 1.21.1 | NeoForge 21.1.77 | 21 |
| | 26.2 | NeoForge 26.2.0.93 (ModDevGradle) | 25 |
| **Forge** | 1.19.2 | Forge 43.5.2 | 17 |
| | 1.20.1 | Forge 47.3.0 | 17 |
| | 1.21.1 | Forge 52.0.40 | 21 |
| | 26.2 | Forge 65.1.5 (ForgeGradle 7) | 25 |

宿主共享 java-common/src 和 java-common/mc/ 中的版本代码。每个加载器和版本仅提供薄适配器及版本配置，26.x 位于 modern Gradle 项目。NeoForge 不支持 1.19.2。

java-api 模块包含总线记录、共享名称和 Yog Script 运行时，是脚本的编译 classpath，并包含在每个加载器 jar 中。原生目标：linux-x86_64、linux-aarch64、windows-x86_64、macos-x86_64、macos-aarch64。

## 🚀 快速开始

推荐使用 [Yog Installer](https://github.com/F000NKKK/Yog-Installer) 安装 CLI、SDK、IDLE、JDK、Rust。手动安装：

```bash
cargo install --locked yog-cli      # installs the `yog` command
yog setup                  # Rust targets, Zig and cargo-zigbuild for cross builds
yog new my-mod && cd my-mod
yog build                  # -> bin/my-mod.yog
```

`yog new` 创建 yog.toml 和 src/lib.rs。

```toml
[mod]
id          = "my-mod"
name        = "My Mod"
version     = "0.1.0"
description = "A Yog mod."
authors     = ["Your Name"]
license     = "MIT OR Apache-2.0"
```

Rust 模组入口：

```rust
use yog_api::{Mod, Registry, chat, event::server::life::Started};

pub struct MyMod;

impl Mod for MyMod {
    fn register(registry: &mut Registry) {
        registry.after::<Started, _>(|_, _| {
            chat::broadcast("my-mod loaded!");
        });
    }
}

yog_api::export_mod!(MyMod);
```

将 bin/my-mod.yog 复制到已安装 Yog 加载器的游戏实例的 yog-mods/。加载日志：

```
[yog] runtime initialised — the gate is open.
[yog] loaded 1 mod(s) from .../yog-mods
```


> [!NOTE]
> 加载器仅加载 ABI major 相同且 minor 不高于自身的模组。没有显式版本时，yog build 查询 crates.io 的 yog-api；离线使用 CLI 内置版本。API crate 可能早于兼容加载器发布。对兼容的运行时，可在 [dependencies] 中固定 yog_api = "0.110.15"；构建前确认实际安装加载器的 ABI。

### 使用 Yog Script

不含 src/lib.rs 的纯 JVM 脚本模组不需原生 Rust 编译。src/Glassy.ys：

```csharp
mod Glassy {
    Version = "1.0.0";
    Targets = mc 1.20.1..26.2;

    const string Prefix = "g";

    // The mod's constructor runs when it loads: its subscriptions.
    Glassy() {
        Block.Break += e => {
            if (e.PlayerName.StartsWith(Prefix)) {
                new World(e.Dimension).SetBlock(e.Pos, "minecraft:glass");
            }
        };
    }
}
```

yog check 返回与编辑器一致的诊断；yog build 为每个游戏版本生成 scripts/<mc>/<id>.jar 并打包进 .yog。支持默认 [script] target = "jvm" 及 [script.files] 的精确源文件覆盖："rust" 编译支持的原生源，"shared" 将单个普通 record 或 sealed 模型类独立编译到两部分；实例不共享内存，也不是远程对象。mod 和服务提供者不得使用 shared。不支持的构造和跨目标引用会明确报错，不会静默回退。

## 📚 示例

### 事件与命令

before 在游戏操作前运行，Flow::Cancel 取消操作。

```rust
use yog_api::{chat, info, Flow, Mod, Registry, event::block::Break};

impl Mod for MyMod {
    fn register(r: &mut Registry) {
        r.before::<Break, _>(|e, _| {
            if e.block_id == "minecraft:bedrock" {
                info!("Nice try, {}.", e.player_name);
                return Flow::Cancel;
            }
            Flow::Continue
        });

        r.on_command("hello", |ctx| Some(format!("Hi, {}!", ctx.source)));

        r.schedule_repeating(1200, || {
            chat::broadcast("Another minute passed.");
        });
    }
}
```

### 使用视图模型的屏幕

来自 Yog-Modlist 的简化示例：.yui 定义布局及绑定，Rust 提供视图模型。

```xml
<Screen id="yog-modlist:mod_list" width="400" height="224" anchor="center"
        bg="#E0101010" x:ViewModel="ModListVm">
    <Grid w="100%" h="100%" rows="20,*,Auto">
        <Row padding="0 8" gap="4" align="center" bg="#FF222222">
            <Label text="@res:Strings.screen.title" color="#FFD700" />
            <Spacer flex="1" />
            <Label text="{x:Bind count_text()}" color="#AAAAAA" />
        </Row>
        <Grid Grid.Row="1" rows="14,*" columns="*,*" row_spacing="4" column_spacing="6">
            <TextBox text="{x:Bind search, Mode=TwoWay}" placeholder="@res:Strings.search.placeholder" />
            <ListView Grid.Row="1" items="{x:Bind visible()}" key="{x:Bind id}"
                      selected="{x:Bind selected_id(), BindBack=select}" item_height="24">
                <ListView.ItemTemplate>
                    <DataTemplate x:DataType="ModEntry">
                        <Label text="{x:Bind name}" selected:color="#FFD700" />
                    </DataTemplate>
                </ListView.ItemTemplate>
            </ListView>
        </Grid>
        <Button Grid.Row="2" halign="right" text="@res:Strings.screen.done" command="{x:Bind cx.close()}" />
    </Grid>
</Screen>
```

```rust
yog_api::ui_include!("mod_list");          // the generated .g.rs
use crate::res::Strings;
use yog_kit::prelude::*;

#[derive(Default)]
pub struct ModListVm { mods: Vec<ModEntry>, search: String, selected: Option<String> }

impl ViewModel for ModListVm {
    fn on_open(&mut self, _cx: &mut Cx<'_, Self>) {
        if self.mods.is_empty() { self.mods = load_mods(); }
    }
}

impl ModListVm {
    pub fn visible(&self) -> impl Iterator<Item = &ModEntry> + '_ { /* filter by search */ }
    pub fn count_text(&self) -> String { Strings::screen_count(self.mods.len()) }
    pub fn select(&mut self, id: String) { self.selected = Some(id); }
}
```

```rust
// lib.rs
mod_list::register(registry);
registry.register_menu_entry(Strings::MENU_BUTTON_KEY, mod_list::ID);
```

### 资源及翻译

.yres 管理文本与语言变体，生成类型化访问器。

```json
{
  "mod_name": { "value": "Yog Mod List", "comment": "Shown in mod lists" },
  "screen.count": { "value": "{count} mods", "comment": "{count} = number of mods" },
  "menu.button": "Yog Mods"
}
```

```rust
yog_api::resources!();               // once, in lib.rs: generates `crate::res`
use res::Strings;

Strings::screen_count(42)            // "42 mods" or "Модов: 42", in the player's language
Strings::MENU_BUTTON_KEY             // the translation key, for APIs that take one
```

### 方块及物品文件

声明式定义由构建器转换并注册。

```json
{
  "name": "@res:Items.amethyst_dust",
  "tooltip": "@res:Items.amethyst_dust.desc",
  "model": { "parent": "generated", "textures": { "layer0": "item/amethyst_dust.png" } }
}
```

```rust
yog_api::content!();   // in lib.rs: registers every block and item in content/
```

### 调用其他模组

通过导出 crate 和总线服务调用。

```bash
yog add --mod yog-pipes        # adds it under [dependencies.exports]
```

```rust
use yog_pipes::{broadcast, PipePayload, PipePos};

let reached = broadcast(
    "mymod:bus".into(),
    PipePos { dim: "minecraft:overworld".into(), x: 0, y: 64, z: 0 },
    PipePayload { data: vec![15], metadata: vec![] },
); // Option<Result<u32, String>>: None when Yog Pipes isn't loaded
```

## 🧰 Yog CLI

| 命令 | 用途 |
|---|---|
| yog new | 创建模组项目。 |
| yog build | 构建 .yog。 |
| yog check | 生成 obj/，检查脚本并运行本机 Cargo 检查。 |
| yog prepare [--json] | 为 IDE 生成工作区和绑定，不运行 Cargo，输出生成的清单路径。 |
| yog run &lt;loader&gt; &lt;mc&gt; | 构建、复制并启动开发实例；yog run --list 查看目标。 |
| yog ui gen / res check / content check | 生成界面、资源访问器及内容代码。 |
| yog import resourcepack / bbmodel | 导入资源包和 Blockbench 文件。 |
| yog add / remove | 编辑依赖；--mod 编辑 exports 依赖。 |
| yog publish exports | 发布公开的模组导出 API。 |
| yog setup / doctor | 安装或检查构建依赖。 |
| yog data text / bin / git | 数据转换和 Git 文本比较。 |
| yog schema | 导出格式 schema。 |
| yog bench | 运行模组 Criterion 基准测试。 |
| yog control | 控制运行中游戏及热重载。 |
| yog serve / designer-lib | IDLE 的 CLI 服务及本机设计器库。 |
| yog mappings | 生成宿主映射表。 |

YOG_TARGETS 限定原生目标；本地开发可显式使用 YOG_API_PATH 或 [dev] yog_api_path，正常发布依赖来自 crates.io。

## 📐 架构

```mermaid
flowchart TB
    mod["Rust mod (cdylib, yog-api)<br/>packaged as .yog"]
    ys["Yog Script mod<br/>scripts/&lt;mc&gt;/&lt;id&gt;.jar in the .yog"]
    rt["yog-runtime (native library)<br/>mod loader · bus · JNI bridge"]
    host["Java host: Fabric / NeoForge / Forge<br/>(java-api + java-common + per-version Mixins)"]
    mc["Minecraft 1.19.2 / 1.20.1 / 1.21.1 / 26.2"]
    mod -- "C ABI (yog-abi): the bus" --> rt
    rt -- "JNI" --> host
    ys -- "java-api: YogServices / YogEvents" --> host
    host --> mc
```

Rust mod 通过 C ABI 访问 runtime；runtime 通过 JNI 访问 Java 宿主。JVM Yog Script 使用 java-api 总线，不需要为每次本地脚本操作调用 Rust。.yog zip 包含 natives/、scripts/、assets/、data/ 和 manifest。版本化 ABI 为 ABI_MAJOR * 10000 + ABI_MINOR，事件具有 Pre/Post 阶段。yog-ids 统一提供 Java、TypeScript、Rust 的名称。

### Crates

所有 Rust crates 位于 [rust/crates/](rust/crates)，每个均有 English/Русский/简体中文 README。模组主要依赖 [yog-api](rust/crates/yog-api/README.zh-CN.md)，MVVM 屏幕可使用 [yog-kit](rust/crates/yog-kit/README.zh-CN.md)。[所有 crate 及许可证](LICENSING.md) 见对应 manifest。

## 🔧 构建加载器

使用 rust-toolchain.toml 固定的 Rust、cargo-zigbuild 与 Zig，以及 JDK 17/21/25。build.sh 根据加载器与游戏版本选择 JDK。

```bash
./build.sh build                          # runtime for every platform + all loader jars
./build.sh build fabric --mc 1.21.1       # one loader, one Minecraft version
./build.sh build api                      # java-api (the Yog Script classpath)
./build.sh run fabric --client            # build and start the Fabric dev client
./build.sh run neoforge --client --mc 1.21.1
./build.sh test                           # cargo test
./build.sh publish fabric                 # release jar -> artifacts/fabric/
YOG_TARGETS=linux-x86_64 ./build.sh build # host platform only, much faster
```

测试实例从对应加载器的 run/yog-mods/ 读取模组。首次启动服务器前请先阅读 Minecraft EULA；接受后设置 eula=true。

Yog Installer 安装的 `yog-loader-sdk.zip` 包含对应版本的 Loader 源码、已编译的
Java 17 API JAR 和固定版本的 Substrate Data Java 实现。编译 Yog Script 模组无需手动
执行 `build api`。对于旧的仅含源码的 SDK，需要使用匹配的 Substrate Data 源码构建 API，或更新 SDK。

### 热重载

运行时在设置 YOG_CONTROL_SOCKET 和 YOG_CONTROL_TOKEN 后，监听回环 TCP。客户端通过 token 验证，然后使用二进制 Yog Data 帧列举模组、检查注册差异、重新加载模组及资源。新构建必须与 runtime ABI 兼容；Yog-IDLE 的工具栏使用同一控制通道。

## 📖 文档

| 主题 | 文档 |
|---|---|
| Rust API | [yog-api](https://docs.rs/yog-api)、[yog-kit](https://docs.rs/yog-kit)、[yog-ui](https://docs.rs/yog-ui) |
| 界面和 MVVM | [Yog-IDLE .yui](https://github.com/F000NKKK/Yog-IDLE/blob/master/docs/yui.md)、[MVVM](https://github.com/F000NKKK/Yog-IDLE/blob/master/docs/mvvm.md) |
| 资源及内容 | [.yres](https://github.com/F000NKKK/Yog-IDLE/blob/master/docs/yres.md)、[方块和物品](https://github.com/F000NKKK/Yog-IDLE/blob/master/docs/blocks-items.md) |
| 设计说明 | [docs/design](docs/design/) |
| 发布 crates | [发布指南](rust/PUBLISHING.zh-CN.md) |
| 许可证 | [LICENSING.md](LICENSING.md) |

## 🌐 Yog 生态

- [Yog-IDLE](https://github.com/F000NKKK/Yog-IDLE)：模组 IDE。
- [Substrate Platform](https://github.com/F000NKKK/Substrate-Platform)：共享 IDE 核心。
- [Yog Installer](https://github.com/F000NKKK/Yog-Installer)：工具安装及更新。
- [Yog-Modlist](https://github.com/F000NKKK/Yog-Modlist)：模组浏览器。
- [Yog-Pipes](https://github.com/F000NKKK/Yog-Pipes)：管道网络。
- [Yog-VLSI](https://github.com/F000NKKK/Yog-VLSI)：红石芯片模拟。
- [HexMod-Yog](https://github.com/F000NKKK/HexMod-Yog)：Hex Casting 移植。

## 🚧 状态

项目仍在积极开发；ABI major 变更需要重新构建模组。支持矩阵包含十一种加载器与游戏版本组合，但绿色构建并不等于游戏功能等价。稳定 0.7 还需迁移第一方模组并保持完整功能：[验收标准](docs/design/stable-0.7-validation.md)。

## 📄 许可证

Java 宿主、runtime 及指定编译与调试组件使用 AGPL-3.0-only；模组 API 与其他采用宽松许可证的 crates 使用 MIT OR Apache-2.0，具体见 [LICENSING.md](LICENSING.md) 及 Cargo manifest。

---

<div align="center">

**[⬆ 返回顶部](#top)**

</div>
