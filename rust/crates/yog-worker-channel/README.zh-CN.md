# Yog Worker Channel

[English](README.md) | [Русский](README.ru.md) | 简体中文

Yog 服务的私有异步本地传输层。Linux 和 macOS 在仅所有者可访问的目录中使用 Unix 套接字，并检查双方 UID。Windows 使用仅当前用户可访问、禁止远程连接的命名管道。帧协议、取消和生命周期由调用组件管理。

可选的 `process` 功能使用 Unix 进程组或 Windows Job Object 管理并停止工作进程树。传输层不替换正在使用的端点，也不打开 TCP 端口。
