#!/usr/bin/env bash
# Execute, not cross-compile, the real worker and process transport tests.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root/rust"
channel="$(sed -n 's/^channel = "\([^"]*\)"/\1/p' ../rust-toolchain.toml)"
test -n "$channel"
rustup toolchain install "$channel" --profile minimal
cargo +"$channel" test --locked -p yog-worker-channel --features process --test local
cargo +"$channel" build --locked -p yog-cli -p yog-script-generator -p yog-script-compiler -p yog-script-analyzer --bins
cargo +"$channel" test --locked -p yog-cli --test managed_cli -- --nocapture
cargo +"$channel" test --locked -p yog-cli --test native_workers --test worker_cli --test worker_channel -- --nocapture
