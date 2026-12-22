# yog-cli

**English** | [Русский](README.ru.md) | [简体中文](README.zh-CN.md)

[![crates.io](https://img.shields.io/crates/v/yog-cli.svg)](https://crates.io/crates/yog-cli) [![docs.rs](https://docs.rs/yog-cli/badge.svg)](https://docs.rs/yog-cli)

The command-line tool that scaffolds, checks, builds and packages mods. Its library is an implementation detail for the binary, tests and benchmarks, not a stable external API.

Development (after 0.59.0): standard `workspace/symbol` searches declarations in open buffers and closed Yog project files, using the analyzer's authored outline and case-insensitive fuzzy matching.

`yog lsp` provides standard LSP inlay hints for inferred types and resolved parameter names, without editor-specific inference.

The standard `textDocument/documentSymbol` request returns the current open document’s declaration tree, including authored macros and local functions nested under their nearest named declarations, including inside lambdas. Clients without hierarchical symbol support receive flat symbols with container names.

Unambiguous local functions also support F2 on declarations, recursive calls and method groups. The compiler-selected reference graph must remain unchanged; ambiguous local overload declarations are refused. Local function hover shows the authored signature and `///` documentation at declarations, recursive calls and method groups. Local function completion also shows the authored signature and documentation from its lexical declaration, including forward declarations inside lambdas.

Named goto labels have their own lexical identity and semantic token type. F12, references, F2 and completion use only reachable labels, never same-spelled values or labels inside another function.

Completion items for macros, attributes, lifetimes and type parameters carry the explicit semantic token type in item data, alongside their standard LSP completion kind.

Standard LSP `textDocument/prepareRename` and `textDocument/rename` support authored local bindings in checked Yog Script. The analyzer rechecks the entire binding graph after the proposed edit, refusing captures, ambiguous expansions and invalid identifiers. The CLI also supports ordinary static methods, functions and instance methods in sealed classes and explicitly private instance methods in ordinary classes without explicit bases across a complete checked mod snapshot; overloads, unsaved buffers and closed files retain exact declaration identities. Generated files are never edited. Preparation refuses a project refactor with errors or references in generated files before offering the rename. Supported callable parameter renames include their declaration, lexical uses and resolved named argument labels. Named arguments of resolved methods must match declared parameter positions; arbitrary reordering and omitted earlier parameters are not supported. Ordinary fields and non-virtual properties in these classes also support rename, including object initializers, property patterns and required init properties. Non-generic, unattributed enum cases can also be renamed in checked constructors and patterns; unresolved same-spelled identifiers block this refactor. Unattributed classes and structs (including generics with exact arity), and non-generic unattributed enums support checked type-name rename, including explicit constructor names and resolved pattern qualifiers. The source file itself is not renamed. Lexically scoped type parameters support exact rename including where constraints; LSP announces the typeParameter semantic kind. Scoped explicit lifetimes also support references and F2 using the complete apostrophe-prefixed name; the built-in 'static cannot be renamed. File-local declarative macros support F2 on authored declarations and calls in rule bodies; renames must leave the entire expanded token stream unchanged and cannot collide with built-ins or unresolved spellings. Saved/synced fields, other members and Nanite patch operands are not yet refactorable.

Requires Rust 1.100.0.

## Editor refactorings (development)

The standard `textDocument/codeAction` endpoint provides checked extraction of local variables and functions, inline local variables, interface implementation, interface extraction, and member pull-up. A valid project snapshot includes unsaved buffers and closed authored files; actions are refused when compiler or binding-graph verification fails. Extract Interface currently builds the default `I<ClassName>` contract from supported public instance methods with primitive signatures. A top-level interface can also be extracted into a new sibling `.ys` file, and a top-level class, structure, record or interface can be moved to its own sibling file when source bindings survive relocation. File creation is offered only to clients announcing `workspaceEdit.documentChanges` and `resourceOperations: ["create"]`; an existing file is never overwritten.

Pull Members Up supports exact method and read/read-write property contracts in a direct same-file interface when all implementers match. Independent primitive expression methods and computed getters can be moved into a direct same-file base class when the base has exactly one derived class, the derived class has no descendants, and every source binding remains unchanged. Complex bodies depending on the receiver, partial types, generated code, ambiguous overloads and unsupported namespace/import relocations are intentionally refused. These are development capabilities, not a claim about an already published CLI version.


The optional `workspace/semanticTokensPreview` extension advertises `experimental.semanticTokensPreview`. It uses the same semantic legend to analyze a bounded, workspace-local overlay of proposed documents without changing live editor versions, creating files, or broadcasting diagnostics.

`yog prepare` generates `obj/Cargo.toml`, the toolchain and Rust bindings for an IDE, without running Cargo, updating the dependency lock, editing VS Code settings or validating Yog Script. Resource/content/screen generation is best-effort while editing; `yog check` and `yog build` still reject errors. Its stdout is the absolute manifest path; with `--json` it is an object containing `manifestPath`. Use that path when configuring the Rust language server's linked projects. Dependency resolution remains the language server's responsibility, so required crate sources must be available to it.

## Installation

```sh
cargo install --locked yog-cli --version 0.59.0
yog --help
```

## Source and verification

From the repository’s rust/ directory:

```sh
cargo test --locked -p yog-cli
```

Direct workspace dependencies: [`yog-abi`](../yog-abi/README.md), [`yog-analysis`](../yog-analysis/README.md), [`yog-body`](../yog-body/README.md), [`yog-book`](../yog-book/README.md), [`yog-codegen`](../yog-codegen/README.md), [`yog-codegen-rust`](../yog-codegen-rust/README.md), [`yog-codegen-ys`](../yog-codegen-ys/README.md), [`yog-data`](../yog-data/README.md), [`yog-event`](../yog-event/README.md), [`yog-font`](../yog-font/README.md), [`yog-formats`](../yog-formats/README.md), [`yog-gfx`](../yog-gfx/README.md), [`yog-graphics`](../yog-graphics/README.md), [`yog-home`](../yog-home/README.md), [`yog-hot-reload`](../yog-hot-reload/README.md), [`yog-ids`](../yog-ids/README.md), [`yog-logging`](../yog-logging/README.md), [`yog-mappings`](../yog-mappings/README.md), [`yog-media`](../yog-media/README.md), [`yog-registry`](../yog-registry/README.md), [`yog-script-analyze`](../yog-script-analyze/README.md), [`yog-script-build`](../yog-script-build/README.md), [`yog-sync`](../yog-sync/README.md), [`yog-ui`](../yog-ui/README.md), [`yog-worldgen`](../yog-worldgen/README.md).

Documentation: [docs.rs](https://docs.rs/yog-cli), [Yog](../../../README.md).

## License

**MIT OR Apache-2.0**. [LICENSING.md](../../../LICENSING.md).
