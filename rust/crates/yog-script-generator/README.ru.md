# yog-script-generator

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

Отдельный генератор, запускаемый напрямую или супервизором. Генерирует проверенный Rust, привязки проекта, ресурсы и UI.

Rust 1.100.0.

```sh
yog-script-generator --help
yog-script-generator --version
```

Автоматическая нативная генерация асинхронного кода:

```sh
yog-script-generator script PendingWork.ys > PendingWork.g.rs
```

Компилятор автоматически выбирает поддерживаемый runtime-backed Task ABI. Готовые задачи сохраняют представление без аллокаций. Сборка мода добавляет опубликованный `yog-script-runtime` только при необходимости. Отдельный Rust-хост подключает его и явно входит в сгенерированный планировщик; это пока не полный async lowering.

Этот режим также поддерживает прямое разрешение `Shared<T>` через переданный
хостом `in Scope` из System.DependencyInjection. В Rust-хосте нужно подключить
`yog-di` и `yog-script-runtime`, а также сгенерировать исходники всех типов
сервиса и ключа. См. [контракт общего Scope](../yog-di/README.ru.md).

[`yog-script-toolchain`](../yog-script-toolchain/README.md).

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
