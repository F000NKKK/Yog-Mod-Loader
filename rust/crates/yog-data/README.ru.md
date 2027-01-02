# yog-data

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-data.svg)](https://crates.io/crates/yog-data) [![docs.rs](https://docs.rs/yog-data/badge.svg)](https://docs.rs/yog-data)

Предметная модель Yog поверх Substrate Data: виды контента, теги, .yres, ключи локализации, тексты, изображения и цвета; экспортирует Value, Schema и кодирование формата.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-data@0.15.2
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Minecraft NBT

`yog_api::nbt` предоставляет типизированное чтение и запись несжатого
двоичного NBT Java Edition: 12 типов значений, однородные списки,
именованный корень файла и безымянный сетевой корень. Чтение ограничивает
глубину и использует настраиваемые бюджеты байтов и значений; строки
кодируются каноническим Java modified UTF-8. Непарные суррогаты отклоняются.
`yog_api::snbt::SnbtCompound` позволяет редактировать структурный текст SNBT,
сохраняя остальные байты. `snbt::read_value` и `write_value` используют
ту же модель `NbtValue`, что и двоичный кодек. Классический SNBT сохраняет
типы чисел, массивы, конечные значения float и строки; неоднородные списки,
запись бесконечности/NaN и типизированных пустых списков явно отклоняются.
Оба кодека предназначены для инфраструктуры: авторы модов работают с
типизированным SDK и Yog Data, а сериализация Minecraft принадлежит адаптерам.
`read_modern_value` и `write_modern_value` поддерживают синтаксис Minecraft
1.21.5 для чисел, массивов, смешанных списков и числовых Unicode-экранирований.
При записи смешанный список восстанавливается из двоичного представления
без служебных обёрток; неоднозначные значения явно отклоняются.
Именованные Unicode-экранирования, операции SNBT, сжатие и миграция
оставшихся сырых вызовов для Rust и Yog Script ещё не завершены.

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-data
```

Прямые зависимости рабочего пространства: [`yog-codegen`](../yog-codegen/README.ru.md), [`yog-codegen-typescript`](../yog-codegen-typescript/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-logging`](../yog-logging/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-data), [Yog](../../../README.ru.md), [design/yog-data.md](../../../docs/design/yog-data.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
