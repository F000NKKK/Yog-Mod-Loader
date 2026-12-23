# yog-script-analyzer

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

Самостоятельный языковой сервер Yog Script, использующий тот же анализ компилятора, что и инструмент сборки. Реализует стандартный LSP через stdin/stdout независимо от CLI.

Требуется Rust 1.100.0.

## Установка

```sh
cargo install --locked yog-script-analyzer --version 0.1.0
yog-script-analyzer --version
```

Настройте редактор на запуск `yog-script-analyzer` без аргументов, через stdio. [Справочник по протоколу и интеграции](LSP.ru.md) описывает поддерживаемые операции и ограничения.

## Проверка исходного кода

Из каталога `rust/` репозитория:

```sh
cargo test --locked -p yog-script-analyzer
cargo clippy --locked -p yog-script-analyzer --all-targets -- -D warnings
```
