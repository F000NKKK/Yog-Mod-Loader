# yog-script-analyze

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script-analyze.svg)](https://crates.io/crates/yog-script-analyze) [![docs.rs](https://docs.rs/yog-script-analyze/badge.svg)](https://docs.rs/yog-script-analyze)

Лексер, парсер, синтаксическое дерево, разрешение имён, проверка типов, заимствований, диагностик, семантических токенов, автодополнения и сигнатур. Поддержка IDE опирается на этот анализатор.

Анализатор также выдаёт выведенные типы локальных переменных для LSP inlay hints на основе проверки типов, без догадок в редакторе. В том же проходе анализа проекта возвращаются имена параметров выбранных перегрузок и конструкторов.

`document_outline` возвращает дерево написанных объявлений, включая макросы до раскрытия, с вложенными символами и точными диапазонами исходного текста. Успешная проверка типов не требуется.

Стандартные запросы LSP `textDocument/prepareRename` и `textDocument/rename` поддерживают локальные переменные Yog Script в проверенном исходнике. Анализатор перепроверяет граф привязок после предложенной правки и отклоняет захват имён, неоднозначные макроподстановки и недопустимые идентификаторы. CLI также переименовывает обычные статические методы и функции верхнего уровня по полному проверенному снимку мода: перегрузки, несохранённые и закрытые файлы сохраняют точные привязки. Сгенерированные файлы не редактируются. Именованные параметры, остальные члены типов и операнды патчей Nanite пока не переименовываются.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-script-analyze
```

Прямые зависимости рабочего пространства: [`yog-analysis`](../yog-analysis/README.ru.md), [`yog-codegen`](../yog-codegen/README.ru.md), [`yog-data`](../yog-data/README.ru.md), [`yog-event`](../yog-event/README.ru.md), [`yog-home`](../yog-home/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-script-ids`](../yog-script-ids/README.ru.md), [`yog-sync`](../yog-sync/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-script-analyze), [Yog](../../../README.ru.md), [design/ys.md](../../../docs/design/ys.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
