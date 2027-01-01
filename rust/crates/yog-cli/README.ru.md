# yog-cli

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-cli.svg)](https://crates.io/crates/yog-cli) [![docs.rs](https://docs.rs/yog-cli/badge.svg)](https://docs.rs/yog-cli)

Команда yog создаёт проекты, проверяет и собирает Rust/YS-моды, генерирует ресурсы и упаковывает .yog. Общий движок проекта расположен в `yog-script-toolchain`; CLI управляет отдельно установленными сервисами.

Требуется Rust 1.100.0.

Корневая справка показывает группы; команды `yog generate --help`, `yog compile --help` и `yog help compile build` уточняют параметры.  `yog check` проверяет проект, `yog build` собирает и упаковывает мод. IDE используют `yog prepare` для получения манифеста Cargo и `yog-script-analyzer` для запуска самостоятельного языкового сервера Yog Script. Поддерживаемые операции, протокол и ограничения описаны в [справочнике по интеграции с редакторами](LSP.ru.md).

[История изменений](CHANGELOG.ru.md).

## Установка

Команды для следующего выпуска (версии ещё не опубликованы):

```sh
cargo install --locked yog-cli --version 0.64.10
cargo install --locked yog-script-generator --version 0.2.10
cargo install --locked yog-script-compiler --version 0.2.10
cargo install --locked yog-script-analyzer --version 0.2.10
yog --help
```


## Сервисы разработки

В текущих исходниках генератор и компилятор поставляются отдельными пакетами, а не внутри `yog-cli`.

Каждый исполняемый файл поддерживает `--version`; `--help` рабочего процесса показывает собственный синтаксис.

Поставляются отдельные исполняемые файлы `yog`, `yog-script-generator`, `yog-script-compiler` и `yog-script-analyzer`. Три последних управляются независимо. Команды генерации и компиляции автоматически подключаются к своим сервисам. Каждая ждёт только свой рабочий процесс; явный запуск всех служб требует готовности всех трёх:

```sh
yog services start
yog services status --json --require-ready
yog generate workspace --json
yog compile build release
yog services stop
```

Supervisor использует выбранный продукт и версию CLI, проверяет сервисы по закрытому локальному каналу, восстанавливает после неожиданных завершений с задержкой и не повторяет упавшие задачи автоматически. Installer удерживает блок обслуживания продукта перед остановкой и заменой компонентов; Stable и Nightly изолированы. Вывод и отмена задач передаются кадровым протоколом; Analyzer обслуживает стандартный LSP на своём канале. Прямые команды рабочих процессов и существующие вызовы редактора остаются на время миграции. SVG и ICO находятся в `icons/` каждого соответствующего крейта.

### Независимые этапы нативной сборки

```sh
yog-script-generator script CellState.ys > CellState.g.rs
yog-script-compiler native CellState.g.rs --out libcell.rlib --crate-name cell
```

Эти же этапы доступны через `yog generate script` и `yog compile native`. Генератор выводит полностью проверенный Rust-модуль в stdout. Компилятор принимает только этот модуль, использует закреплённую версию Rust и заменяет результат только при успехе. Rust-мод может подключить rlib через `--extern cell=libcell.rlib`; имена сгенерированных публичных классов и методов сохраняются. Нативная генерация поддерживает только подмножество из документации [yog-script-build](../yog-script-build/README.ru.md), а не произвольный Yog Script или JVM-код.

Редакторы со стандартным LSP stdio могут запускать `yog services lsp`. Команда передаёт LSP-кадры через отдельное приватное подключение к выбранному Analyzer, сама не анализирует код и завершается при разрыве сессии, чтобы редактор мог заново инициализировать её и открыть документы.

Для проекта с YUI перед передачей первого LSP-кадра мост просит выбранный Generator подготовить привязки редактора. Корректные экраны остаются доступны даже при ошибке в другом экране; диагностика идёт в stderr, без подготовки или сборки нативного workspace. Для отдельного запуска используйте `yog generate ui --editor`.

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo build --locked -p yog-cli -p yog-script-generator -p yog-script-compiler --bins
cargo test --locked -p yog-cli -p yog-script-toolchain
```

Прямая зависимость рабочего пространства: [`yog-script-toolchain`](../yog-script-toolchain/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-cli), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
