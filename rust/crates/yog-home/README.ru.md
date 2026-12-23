# yog-home

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-home.svg)](https://crates.io/crates/yog-home) [![docs.rs](https://docs.rs/yog-home/badge.svg)](https://docs.rs/yog-home)

Домашний каталог Yog (~/.yog или YOG_HOME), компоненты Installer в components.ydata, ручные локальные переопределения local.toml и цели запуска.

Требуется Rust 1.100.0.

Внутренний компонент загрузчика и инструментов. Для обычного Rust-мода используйте [yog-api](https://crates.io/crates/yog-api).

Продукт выбирает свои компоненты через `Home::components_for_product` или `Resolver::for_product`. Файл Installer `component-ownership.toml` задаёт точные версии; из нескольких выбранных установленных версий берётся новейшая. Отсутствующая версия не заменяется невыбранной. CLI наследует `YOG_PRODUCT_ID`, а пользовательские настройки `local.toml` сохраняют приоритет.

Внешние инструменты сохраняются отдельно от управляемых установок. Выбранный JDK проверяется по версии и наличию Java-инструментов; при отсутствии или изменении JDK подмена через PATH запрещена. CLI сохраняет компилятор, требуемый ABI мода, и отклоняет профиль, который его не включает.

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-home
```

Прямые зависимости рабочего пространства: [`yog-data`](../yog-data/README.ru.md), [`yog-ids`](../yog-ids/README.ru.md), [`yog-logging`](../yog-logging/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-home), [Yog](../../../README.ru.md).

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
