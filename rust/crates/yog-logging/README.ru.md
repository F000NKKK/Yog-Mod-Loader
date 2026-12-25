# yog-logging

[English](README.md) | **Русский** | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-logging.svg)](https://crates.io/crates/yog-logging) [![docs.rs](https://docs.rs/yog-logging/badge.svg)](https://docs.rs/yog-logging)

Лёгкие макросы журналирования с единым [yog] форматом поверх log; форматирование выполняется только для активного вызова.

Требуется Rust 1.100.0.

## Подключение

```sh
cargo add yog-logging@0.9.1
```

Модам обычно достаточно фасада [yog-api](https://crates.io/crates/yog-api).

## Пример из документации API

```rust
yog_logging::info!("loaded {} mods", 3);
yog_logging::warn!("slow tick: {}ms", 51);
yog_logging::error!("failed: {}", "boom");
```

## Проверки и исходники

Из каталога rust/ репозитория:

```sh
cargo test --locked -p yog-logging
```

Прямые зависимости рабочего пространства: [`yog-sync`](../yog-sync/README.ru.md).

Документация: [docs.rs](https://docs.rs/yog-logging), [Yog](../../../README.ru.md).


## Асинхронный маршрут и очередь targets

Макросы всегда асинхронны. Приложение один раз вызывает `install_current`
в существующем многопоточном Tokio runtime и ожидает `ProcessLog::shutdown`
при завершении. Игровые моды через Yog API передают запись в очередь хоста:
без отдельного worker на мод и синхронного резервного вывода. До инициализации
действует ограниченный неблокирующий буфер старта.

Типизированный `queued::QueuedLogger` переиспользует тот же механизм
на существующем `yog_script_runtime::Scheduler` (опубликованный 0.1.0).

`LogTarget` реализует асинхронный `write_batch(&mut self, &[LogEvent])`.
Событие хранит существующий native Level, категорию, EventId/имя, сообщение
и опциональную ошибку. Для EventId равенство определяется номером.
Лимит учитывает зарезервированные, ожидающие и записываемые события.
`try_log_with(|| event)` резервирует место до форматирования, возвращая
Accepted, Full (отброшено новое) или Closed; поток не ждёт места или I/O.
Обработчик не ждёт заполнения пакета и останавливается на flush-маркере,
переиспользует массив пакета и освобождает его ёмкость одной атомарной
операцией. `flush()` сразу ставит маркер в очередь; `shutdown()` закрывает
приём и дописывает принятые сообщения. Ошибка и отмена доходят до всех
наблюдателей. Дополнительного планировщика нет.

Правила `LoggerFilterOptions`/`LoggerFilterRule` выбираются при создании
`CategoryLogger` через `options.bind(&queue, provider, alias, category)`. Имена
провайдера/псевдонима сравниваются точно; категории — без учёта регистра,
по префиксу или одному `*`. Приоритет как в System.Logging: конкретный
провайдер, самый длинный шаблон (UTF-16), последнее правило при равенстве.
Недопустимый шаблон отвергается при создании. `with_filter` задаёт
потокобезопасный предикат, вызываемый после проверки уровня.

`logger.try_log_with(level, || LogPayload { ... })` не форматирует и не
резервирует место для подавленных сообщений: `FilteredWrite::Filtered` не
считается потерей из-за заполнения. Остальные получают
`FilteredWrite::Queue(QueueWrite)` той же очереди. Сохраняйте связанный
логгер для повторного использования, не выбирайте правила на каждую запись.
Семь порогов `LogLevel` не меняют существующий ABI `Level` Info/Warn/Error.
`QueuedLogger<StructuredLogEvent>` и `LogTarget<StructuredLogEvent>`
используют тот же механизм пакетов, резервирования и завершения,
но принимают все шесть записываемых уровней `LogLevel`, исходный шаблон и
типизированные именованные поля `LogField`. Старые `LogEvent` и `Level`
остаются без изменений. `LogLayout::compile` заранее разбирает NLog-подобный
шаблон с `${level}`, `${logger}`, `${message}` и
`${event-properties:item=Name}` и другими полями; `write_to` пишет
в переиспользуемый буфер без повторного разбора. Неизвестный renderer
явно отвергается. Автоматический lowering System.Logging из YS и полная
конфигурация NLog ещё не реализованы.

```sh
cargo test --locked -p yog-logging
cargo test --locked -p yog-logging --release
```

## Лицензия

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
