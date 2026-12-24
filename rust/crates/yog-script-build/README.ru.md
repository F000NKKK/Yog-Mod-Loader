# yog-script-build

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script-build.svg)](https://crates.io/crates/yog-script-build) [![docs.rs](https://docs.rs/yog-script-build/badge.svg)](https://docs.rs/yog-script-build)

Компиляторное ядро: проверка .ys/.yns и индекса игровых классов нужной версии; принимает источники проекта от CLI, а не управляет проектом.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

`native::lower_project` совместно проверяет явно выбранные нативные файлы `.ys` и возвращает единый исходник Rust; `native::lower` обрабатывает один файл. Нативная генерация пока охватывает ограниченное числовое подмножество: функции и классы с собственными числовыми полями, неизменяемые позиционные record-модели (включая вложенные скалярные модели), прямые конструкторы, вычисляемые свойства, разрешённые вызовы методов того же класса, публичные числовые константы классов одного проверенного модуля и циклы while. Одномерные массивы `in` передаются как неизменяемые срезы Rust; замена собственного массива требует перемещения локального значения. Запись через заимствование, выход заимствования и неподдержанные параметры `ref`/`out` отклоняются. Одномерные массивы с владением могут содержать поддерживаемые неизменяемые record-модели; неинициализированные ссылочные элементы отклоняются, а не заменяются нулевыми записями. Публичные типы и сигнатуры генерации доступны отдельному Rust-крейту. Неподдержанный синтаксис отклоняется с диагностикой по файлам, без частичного исходника или перехода к JVM. Использование CLI описано в [yog-script](../yog-script/README.ru.md).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-script-build
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-home`](../yog-home/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-mappings`](../yog-mappings/README.ru.md), [`yog-script-analyze`](../yog-script-analyze/README.ru.md), [`yog-script-ids`](../yog-script-ids/README.ru.md), [`yog-script-java`](../yog-script-java/README.ru.md), [`yog-script-run`](../yog-script-run/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-script-build), [Yog](../../../README.ru.md), [design/ys.md](../../../docs/design/ys.md).

## Лицензия

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
