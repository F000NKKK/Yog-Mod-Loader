# yog-cli

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-cli.svg)](https://crates.io/crates/yog-cli) [![docs.rs](https://docs.rs/yog-cli/badge.svg)](https://docs.rs/yog-cli)

Команда yog создаёт проекты, проверяет и собирает Rust/YS-моды, генерирует ресурсы и упаковывает .yog. Библиотека внутри крейта предназначена для CLI, тестов и бенчей, не для стабильного стороннего API.

Требуется Rust 1.100.0.

Корневая справка показывает группы; команды `yog generate --help`, `yog compile --help` и `yog help compile build` уточняют параметры.  `yog check` проверяет проект, `yog build` собирает и упаковывает мод. IDE используют `yog prepare` для получения манифеста Cargo и `yog-script-analyzer` для запуска самостоятельного языкового сервера Yog Script. Поддерживаемые операции, протокол и ограничения описаны в [справочнике по интеграции с редакторами](LSP.ru.md).

[История изменений](CHANGELOG.ru.md).

## Установка

```sh
cargo install --locked yog-cli --version 0.62.0
yog --help
```


## Сервисы разработки

Режим сервисов в текущих исходниках (не входит в ранее опубликованный пакет 0.61.0).

Каждый исполняемый файл поддерживает `--version`; `--help` рабочего процесса показывает собственный синтаксис.

Поставляются отдельные исполняемые файлы `yog`, `yog-generator`, `yog-compiler` и `yog-script-analyzer`. Три последних управляются независимо. Команды генерации и компиляции автоматически подключаются к своим сервисам. Каждая ждёт только свой рабочий процесс; явный запуск всех служб требует готовности всех трёх:

```sh
yog services start
yog services status --json --require-ready
yog generate workspace --json
yog compile build release
yog services stop
```

Supervisor использует выбранный продукт и версию CLI, проверяет сервисы по закрытому локальному каналу, восстанавливает после неожиданных завершений с задержкой и не повторяет упавшие задачи автоматически. Installer удерживает блок обслуживания продукта перед остановкой и заменой компонентов; Stable и Nightly изолированы. Вывод и отмена задач передаются кадровым протоколом; Analyzer обслуживает стандартный LSP на своём канале. Прямые команды рабочих процессов и существующие вызовы редактора остаются на время миграции. SVG и ICO находятся в `icons/`.

### Независимые этапы нативной сборки

```sh
yog-generator script CellState.ys > CellState.g.rs
yog-compiler native CellState.g.rs --out libcell.rlib --crate-name cell
```

Эти же этапы доступны через `yog generate script` и `yog compile native`. Генератор выводит полностью проверенный Rust-модуль в stdout. Компилятор принимает только этот модуль, использует закреплённую версию Rust и заменяет результат только при успехе. Rust-мод может подключить rlib через `--extern cell=libcell.rlib`; имена сгенерированных публичных классов и методов сохраняются. Нативная генерация поддерживает только подмножество из документации [yog-script-build](../yog-script-build/README.ru.md), а не произвольный Yog Script или JVM-код.

Редакторы со стандартным LSP stdio могут запускать `yog services lsp`. Команда передаёт LSP-кадры через отдельное приватное подключение к выбранному Analyzer, сама не анализирует код и завершается при разрыве сессии, чтобы редактор мог заново инициализировать её и открыть документы.

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-cli
```

Прямые зависимости рабочего пространства: [`yog-abi`](../yog-abi/README.ru.md), [`yog-analysis`](../yog-analysis/README.ru.md), [`yog-body`](../yog-body/README.ru.md), [`yog-book`](../yog-book/README.ru.md), [`yog-codegen`](../yog-codegen/README.ru.md), [`yog-codegen-rust`](../yog-codegen-rust/README.ru.md), [`yog-codegen-ys`](../yog-codegen-ys/README.ru.md), [`yog-data`](../yog-data/README.ru.md), [`yog-event`](../yog-event/README.ru.md), [`yog-font`](../yog-font/README.ru.md), [`yog-formats`](../yog-formats/README.ru.md), [`yog-gfx`](../yog-gfx/README.ru.md), [`yog-graphics`](../yog-graphics/README.ru.md), [`yog-home`](../yog-home/README.ru.md), [`yog-hot-reload`](../yog-hot-reload/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-logging`](../yog-logging/README.ru.md), [`yog-mappings`](../yog-mappings/README.ru.md), [`yog-media`](../yog-media/README.ru.md), [`yog-registry`](../yog-registry/README.ru.md), [`yog-script-analyze`](../yog-script-analyze/README.ru.md), [`yog-script-build`](../yog-script-build/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md), [`yog-ui`](../yog-ui/README.ru.md), [`yog-worldgen`](../yog-worldgen/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-cli), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
