# Yog Worker Channel

English | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

Private local asynchronous transport for Yog toolchain services. It uses Unix domain sockets under an owner-only directory on Linux and macOS, with peer credential verification. Windows uses a named pipe with a protected ACL for the current user's SID and remote clients disabled. Protocol framing, request cancellation, and service lifecycle belong to callers.

The transport never replaces a live endpoint or opens a TCP port.

The optional `process` feature owns Unix process groups or Windows Job Objects for cancellable worker process trees.
