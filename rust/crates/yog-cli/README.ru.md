# yog-cli

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-cli.svg)](https://crates.io/crates/yog-cli) [![docs.rs](https://docs.rs/yog-cli/badge.svg)](https://docs.rs/yog-cli)

Команда yog создаёт проекты, проверяет и собирает Rust/YS-моды, генерирует ресурсы и упаковывает .yog. Библиотека внутри крейта предназначена для CLI, тестов и бенчей, не для стабильного стороннего API.

`yog lsp` предоставляет стандартные LSP inlay hints для выведенных типов и имён разрешённых параметров, без специальной логики редактора.

Стандартный запрос `textDocument/documentSymbol` возвращает дерево объявлений открытого документа, включая написанные макросы. Клиенты без поддержки иерархии получают плоский список с именами контейнеров.

Стандартные запросы LSP `textDocument/prepareRename` и `textDocument/rename` поддерживают локальные переменные Yog Script в проверенном исходнике. Анализатор перепроверяет граф привязок после предложенной правки и отклоняет захват имён, неоднозначные макроподстановки и недопустимые идентификаторы. CLI также переименовывает обычные статические методы, функции верхнего уровня и методы экземпляра запечатанных классов и явно приватные методы экземпляра обычных классов без явных базовых типов по полному проверенному снимку мода: перегрузки, несохранённые и закрытые файлы сохраняют точные привязки. Сгенерированные файлы не редактируются. Запрос подготовки отклоняет проектный рефакторинг при ошибках или ссылках в сгенерированных файлах ещё до предложения переименования. Переименование параметров поддерживаемых методов и функций затрагивает объявления, лексические употребления и разрешённые именованные аргументы. Именованные аргументы должны соответствовать порядку объявления параметров; произвольная перестановка и пропуск предыдущих параметров не поддерживаются. Обычные поля и невиртуальные свойства этих классов также поддерживают переименование, включая инициализаторы объектов, шаблоны свойств и обязательные init-свойства. Варианты необобщённых enum без атрибутов также переименовываются в проверенных конструкторах и шаблонах; неразрешённые одноимённые идентификаторы блокируют этот рефакторинг. Сохраняемые и синхронизируемые поля, другие члены типов и операнды патчей Nanite пока не переименовываются.

Требуется Rust 1.100.0.

`yog prepare` генерирует `obj/Cargo.toml`, настройки тулчейна и Rust-привязки для IDE без запуска Cargo, обновления lock-файла, изменения настроек VS Code или проверки Yog Script. При редактировании генерация ресурсов, контента и экранов продолжает работу при частичных ошибках; `yog check` и `yog build` по-прежнему их отклоняют. В stdout выводится абсолютный путь к манифесту, а с `--json` — объект с полем `manifestPath`. Используйте этот путь при настройке связанных проектов языкового сервера Rust. Разрешение зависимостей остаётся задачей сервера, поэтому источники необходимых пакетов должны быть ему доступны.

## Установка

```sh
cargo install --locked yog-cli --version 0.58.1
yog --help
```

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-cli
```

Прямые зависимости рабочего пространства: [`yog-abi`](../yog-abi/README.ru.md), [`yog-analysis`](../yog-analysis/README.ru.md), [`yog-body`](../yog-body/README.ru.md), [`yog-book`](../yog-book/README.ru.md), [`yog-codegen`](../yog-codegen/README.ru.md), [`yog-codegen-rust`](../yog-codegen-rust/README.ru.md), [`yog-codegen-ys`](../yog-codegen-ys/README.ru.md), [`yog-data`](../yog-data/README.ru.md), [`yog-event`](../yog-event/README.ru.md), [`yog-font`](../yog-font/README.ru.md), [`yog-formats`](../yog-formats/README.ru.md), [`yog-gfx`](../yog-gfx/README.ru.md), [`yog-graphics`](../yog-graphics/README.ru.md), [`yog-home`](../yog-home/README.ru.md), [`yog-hot-reload`](../yog-hot-reload/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-logging`](../yog-logging/README.ru.md), [`yog-mappings`](../yog-mappings/README.ru.md), [`yog-media`](../yog-media/README.ru.md), [`yog-registry`](../yog-registry/README.ru.md), [`yog-script-analyze`](../yog-script-analyze/README.ru.md), [`yog-script-build`](../yog-script-build/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md), [`yog-ui`](../yog-ui/README.ru.md), [`yog-worldgen`](../yog-worldgen/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-cli), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
