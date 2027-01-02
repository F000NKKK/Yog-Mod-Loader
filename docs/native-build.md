# Native build and cross-build diagnostics

English | [Русский](native-build.ru.md) | [简体中文](native-build.zh-CN.md)

Routine CI compiles macOS targets on Linux with Zig while hosted Mac runners are constrained. A cross check cannot verify native IPC, WebKit/GUI behavior or execution on macOS. Run the following in a fresh checkout of the exact failing commit on the actual architecture. Keep the system's Apple Command Line Tools/SDK and the repository-pinned Rust; do not lower the lint or test requirements. On Apple Silicon use an arm64 terminal/toolchain rather than Rosetta unless intentionally testing x86_64.

## Native Rust verification on macOS

```bash
xcode-select --install # only if the Command Line Tools are missing
channel="$(sed -n 's/^channel = "\([^"]*\)"/\1/p' rust-toolchain.toml)"
rustup toolchain install "$channel" --profile minimal --component rustfmt --component clippy --component llvm-tools
host="$(rustc +"$channel" -vV | sed -n 's/^host: //p')"
case "$host" in
  aarch64-apple-darwin) tag=macos-aarch64 ;;
  x86_64-apple-darwin) tag=macos-x86_64 ;;
  *) echo "Use a native Intel or Apple Silicon Rust toolchain"; exit 1 ;;
esac
rustup target add "$host" --toolchain "$channel"
(cd rust && cargo +"$channel" fmt --all -- --check)
(cd rust && cargo +"$channel" clippy --locked --workspace --all-targets --all-features --target "$host" -- -D warnings)
bash scripts/check-native-workers.sh
```

If you have no Mac, the optional **Native worker release checks** workflow can run a manual diagnostic for the selected branch or tag when a runner becomes available. It does not publish anything.

## Native runtime and ordinary Loader JAR

```bash
(cd rust && cargo +"$channel" build --locked --release --target "$host" -p yog-runtime)
file "rust/target/$host/release/libyog_runtime.dylib"
```

Use the same game/Loader version and source commit as the original JAR. Use JDK 17/21/25 as required by that game version. A standard unsigned JAR is a ZIP archive: in a separate local copy, replace only the exact existing platform library entry. Do not mix incompatible ABI versions, change other platform entries or distribute this diagnostic copy as an official release.

```bash
set -euo pipefail
original="/absolute/path/to/loader.jar"
patched="/absolute/path/to/loader-local.jar"
entry="natives/$tag/libyog_runtime.dylib"
[[ "$original" != "$patched" && ! -e "$patched" ]]
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
jar --list --file "$original" > "$work/entries.txt"
grep -Fx "$entry" "$work/entries.txt"
if grep -Eiq '^META-INF/([^/]+\.(SF|RSA|DSA|EC)|SIG-[^/]+)$' "$work/entries.txt"; then
  echo "Signed JAR: rebuild and sign through its original release procedure."
  exit 1
fi
mkdir -p "$work/natives/$tag"
cp "rust/target/$host/release/libyog_runtime.dylib" "$work/$entry"
cp "$original" "$patched"
jar --update --file "$patched" -C "$work" "$entry"
jar --list --file "$patched" | grep -Fx "$entry"
```

For an unchanged source build, the normal `./build.sh publish fabric --mc 1.21.1` (or corresponding loader/game) creates a JAR; it needs the correct JDK and native libraries. For cross-build diagnostics, use the direct native Cargo command above so a failing Zig installation is not involved. A manually patched JAR must be tested separately in a test instance before use; signed JARs must be rebuilt and signed using the original procedure.

## Manually build and install CLI and workers

From the same source commit, install all four executables in a separate Cargo root:

```bash
cd rust
root="$HOME/.local/yog"
for crate in yog-cli yog-script-analyzer yog-script-generator yog-script-compiler; do
  cargo +"$channel" install --locked --path "crates/$crate" --root "$root"
done
export PATH="$root/bin:$PATH"
yog --version
yog-script-analyzer --version
yog-script-generator --version
yog-script-compiler --version
```

Use this root on PATH only for your local test session; add it to your shell configuration if desired. Keep Installer-managed SDK profiles separate and use a consistent set of versions. Do not overwrite an installed SDK receipt by hand. A successful compiler build is not proof of native daemon execution; run the native tests above.

If reporting a cross-only error, include the commit, `rustc -vV`, target triple, `zig version`, first failing diagnostic, and the result of the same native command.
