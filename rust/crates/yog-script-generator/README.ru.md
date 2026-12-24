# yog-script-generator

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

Отдельный генератор, запускаемый напрямую или супервизором. Генерирует проверенный Rust, привязки проекта, ресурсы и UI.

Rust 1.100.0.

```sh
yog-script-generator --help
yog-script-generator --version
```

Экспериментальная генерация асинхронного кода с локальным рантаймом:

```sh
yog-script-generator script --runtime PendingWork.ys > PendingWork.g.rs
```

Сгенерированный Rust требует локальный `yog-script-runtime`. Планировщик получает план без I/O и таймеров для продолжений скалярных Task. Обычная сборка модов не добавляет эту неопубликованную зависимость.

[`yog-script-toolchain`](../yog-script-toolchain/README.md).

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
