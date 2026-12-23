# 更新日志

## 0.61.0

- Yog Script 独立语言服务器需要单独安装：`yog-script-analyzer` 0.1.0。原 `yog lsp` 命令已删除；`yog prepare` 仍用于生成 IDE 所需的 Cargo 清单。
- `x:Language="YogScript"` 屏幕支持 Yog Script 视图模型：生成的 Rust UI 适配器使用类型化 JVM 快照和事件桥接来处理绑定、命令、文本编辑及带稳定键的列表行。
- CLI 与语言服务器使用同一编译器分析；导入清理及上下文补全可处理未保存的源码。

## 0.60.0

- 按 Installer 所选配置解析构建工具和工具链。
- 基于源码的 LSP 导航、层次结构、格式化、折叠、补全、重命名和经过检查的重构。
- 拟议工作区编辑的语义标记及 IDE 项目准备。
