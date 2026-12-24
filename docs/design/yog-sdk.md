# Versioned Yog SDK selection

The project chooses one SDK release, not four unrelated `PATH` programs:

```toml
[sdk]
version = "<sdk release version>"
```

This is the target project contract; the package separation alone does not
implement SDK selection. Each published SDK release must provide one immutable
manifest mapping CLI, script generator, script compiler and script analyzer to
exact package versions, a compatible worker protocol, and the required Rust
and language/compiler versions. An installer resolves that manifest against
its generic versioned component catalog, without hard-coding tool versions.

A project build must resolve its SDK before starting a service or modifying
`obj/`. Missing or incompatible components produce an actionable error, never a
silent fallback to another available release. The selected SDK identity belongs
in the per-product supervisor runtime path, generated build metadata and editor
session identity. SDK releases may be installed side by side; two projects
using different SDK releases must not share workers or generated state. An
existing selected worker receipt must match the SDK manifest, rather than a
coincidentally matching executable name. The same selection applies to checks,
code generation, native compilation and the analyzer used by the IDE.
