#!/usr/bin/env bash
# Run the same gate on Linux, Windows (Git Bash) and macOS.
# A supplied target is a cross-check, not evidence that tests ran on that OS.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root/rust"
cargo fmt --all -- --check

if (( $# == 0 )); then
    cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
    cargo test --locked --workspace --all-features
else
    for target in "$@"; do
        cargo clippy --locked --workspace --all-targets --all-features --target "$target" -- -D warnings
    done
fi
