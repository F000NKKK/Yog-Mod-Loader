# yog-config

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-config.svg)](https://crates.io/crates/yog-config) [![docs.rs](https://docs.rs/yog-config/badge.svg)](https://docs.rs/yog-config)

Mod configuration — typed key/value config files under `<game_dir>/yog-config/`.

Requires Rust 1.100.0.

## Dependency

```sh
cargo add yog-config@0.7.0
```

Ordinary mods usually only need the [yog-api](https://crates.io/crates/yog-api) facade.

## Example from the API documentation

```text
# mymod configuration
max_players = 20
welcome_message = Hello World!
pvp_enabled = true
damage_multiplier = 1.5
```

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-config
```

Documentation: [docs.rs](https://docs.rs/yog-config), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
