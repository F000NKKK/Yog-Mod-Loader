# yog-script-analyze

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-script-analyze.svg)](https://crates.io/crates/yog-script-analyze) [![docs.rs](https://docs.rs/yog-script-analyze/badge.svg)](https://docs.rs/yog-script-analyze)

Yog Script (`.ys`) and Yog Nanite Script (`.yns`): the language a Yog mod is written in (`docs/design/ys.md`, `docs/design/ys-grammar.md`). This crate reads a source into its syntax tree, resolves its names and says what's wrong with it, as Diagnostics placed in the source.

The analyzer also exposes inferred local types for LSP inlay hints, using its checked bindings rather than editor-side inference. It also exposes parameter names from resolved overloads and constructors in the same project-aware analysis pass.

`document_outline` exposes authored declarations, including macro declarations before expansion, with nested symbols and exact source ranges. It works without successful type checking.

Standard LSP `textDocument/prepareRename` and `textDocument/rename` support authored local bindings in checked Yog Script. The analyzer rechecks the entire binding graph after the proposed edit, refusing captures, ambiguous expansions and invalid identifiers. The CLI also supports ordinary static methods and top-level functions across a complete checked mod snapshot; overloads, unsaved buffers and closed files retain exact declaration identities. Generated files are never edited. Named callable parameters, other members and Nanite patch operands are not yet refactorable.

Requires Rust 1.100.0.

Internal loader/tooling component. For an ordinary Rust mod, use [yog-api](https://crates.io/crates/yog-api).

A resolved method group keeps its semantic method role while an incompatible delegate signature is being edited. Navigation remains absent until a compatible overload is selected; properties and delegate-valued locals retain their own roles.

A known member method is also highlighted before its call parentheses are written, including hosted collection and Yog API methods. This does not infer a callable value or select an overload before a complete call.

The same rule applies to methods proved by generic constraints and, when a game class index is supplied, indexed public game methods. Private or unknown game members and getter-style values are not mistaken for methods.

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-script-analyze
```

Direct workspace dependencies: [`yog-analysis`](../yog-analysis/README.md), [`yog-codegen`](../yog-codegen/README.md), [`yog-data`](../yog-data/README.md), [`yog-event`](../yog-event/README.md), [`yog-home`](../yog-home/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-script-ids`](../yog-script-ids/README.md), [`yog-sync`](../yog-sync/README.md).

Documentation: [docs.rs](https://docs.rs/yog-script-analyze), [Yog](../../../README.md), [design/ys.md](../../../docs/design/ys.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
