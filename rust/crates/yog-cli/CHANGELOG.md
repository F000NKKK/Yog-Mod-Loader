# Changelog

## 0.61.0

- Standalone Yog Script language server: install `yog-script-analyzer` 0.1.0 separately. The former `yog lsp` command is no longer present; `yog prepare` remains the IDE Cargo-manifest entry point.
- Yog Script view models for `x:Language="YogScript"` screens: generated Rust UI adapters use a typed JVM snapshot and event bridge for bindings, commands, text editing and keyed rows.
- Project analysis uses the same compiler for CLI and the language server; checked import cleanup and contextual code completion work on unsaved source buffers.

## 0.60.0

- Profile-aware build and toolchain resolution for Installer-selected components.
- Source-backed LSP navigation, hierarchy, formatting, folding, completion, renaming and checked refactorings.
- Semantic tokens for proposed workspace edits and IDE preparation.
