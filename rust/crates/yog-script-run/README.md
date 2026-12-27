# yog-script-run

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script-run.svg)](https://crates.io/crates/yog-script-run) [![docs.rs](https://docs.rs/yog-script-run/badge.svg)](https://docs.rs/yog-script-run)

Yog Script's interpreter: checked code run over its tree. It runs what the build needs to run (procedural macros, constants), `yog test`'s tests, and is the meaning compiled code must keep.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

## Example from the API documentation

```rust
let checked = yog_script_analyze::check("A.ys", "i32 Twice(i32 x) => x * 2;\n");
let program = yog_script_run::Program::of(&[&yog_script_analyze::system::DECLS, &checked.file.decls])
    .with_types([&checked.types]);
let mut run = yog_script_run::Interp::new(&program);
assert_eq!(run.call("Twice", vec![yog_script_run::Value::Int(21)]), Ok(yog_script_run::Value::Int(42)));
```

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-script-run
```

Direct workspace dependencies: [`yog-data`](../yog-data/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-script-analyze`](../yog-script-analyze/README.md), [`yog-script-ids`](../yog-script-ids/README.md).

Documentation: [docs.rs](https://docs.rs/yog-script-run), [Yog](../../../README.md), [design/ys.md](../../../docs/design/ys.md).

## License

**AGPL-3.0-only**. [LICENSING.md](../../../LICENSING.md).
