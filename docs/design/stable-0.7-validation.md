# Stable 0.7 validation

A green release build is necessary but does not prove a mod migration. Keep the
reference Rust mod and the Yog Script candidate on separate disposable game
instances, using identical loader versions, worlds and inputs. Do not remove the
Rust implementation until the port passes its parity checks.

## Local checks

Use the repository-pinned Rust 1.100.0. On Windows, run from Git Bash with the
GNU toolchain used by the loader. On Linux, macOS and Windows, run:

```sh
bash scripts/check-rust.sh
```

With target triples as arguments this runs formatting and target-specific
Clippy checks, **not** tests on those platforms. Record the native OS and
architecture, exact repository SHAs, Java version and actual game logs separately
from cross-checks. Use Java 17 for Forge 1.20.1. A JAR build, JVM fixture or
cross-check does not replace a client or dedicated-server playthrough.

For a real JVM pass, build the Java API with `./build.sh build api`, set
`YOG_TEST_JDK` to the JDK directory (or use `JAVA_HOME`), then from `rust/` run:

```sh
YOG_REQUIRE_JVM_TESTS=1 cargo test --locked -p yog-script-build --test jvm_extend
```

With this flag the run fails instead of silently skipping when the compiler,
launcher or API JAR is missing.

To verify that the Java host rejects a wrong-version or corrupt replacement
without retiring a running script, use the built API and the game's SLF4J API:

```sh
bash scripts/test-script-reload.sh /absolute/path/to/slf4j-api.jar
```

This tests the real host classes in a JVM, without Minecraft tick or network I/O.
It does not promise rollback after a script constructor has run.

## Migration acceptance

| Mod | Behavior to preserve | New functionality to demonstrate in context |
| --- | --- | --- |
| Yog VLSI | Workbench, fabrication and blueprints, board wiring/ports, solver and tick budget, old world data and YOG-8 | Fabrication audio and effects, including their multiplayer behavior |
| Yog Pipes | All transport mechanics, endpoint/export behavior, conservation, topology rebuild and persisted network state | Use the copper pipe example for visible transfer effects and sounds, keeping the framework presentation-free |
| Yog Mod List | Installed-mod list and details, resource and view-model behavior | Use the current tooling and appropriate UI feedback without changing the catalog |
| HexMod-Yog | Casting, pattern matching, casting costs and errors, guide book, saved data | Spell and failure feedback using current sound and particle facilities |

This is the initial inventory, not the complete list of first-party mods. Add
each mod with its own acceptance cases. Match conserved counts and data, compare
performance on the same fixtures, and keep IDs and existing saves working.
Exercise clean install, reconnect, server restart, failed and successful reload,
and one host/client version match per supported combination before claiming it.

Use the real mod source as an example: include the content definitions, where the
events are dispatched, and how to reproduce them. Effects must not fire twice
after reload or change simulation outcomes. Make missing Script APIs an explicit
Loader task instead of silently dropping behavior or retaining an undocumented
Rust workaround.
