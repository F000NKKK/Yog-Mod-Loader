#!/usr/bin/env bash
# A minimal Darwin sysroot from Zig's *real* bundled SDK metadata, library
# stubs and headers. This is not a full Apple/Xcode SDK. Zig supplies the
# remaining compiler runtime and system-library resolution.
set -euo pipefail

[ "$#" -eq 2 ] || { echo "usage: $0 <zig-lib-dir> <new-sdk-root>" >&2; exit 2; }
zig_lib="$(cd "$1" && pwd -P)"
sdk="$2"
test -s "$zig_lib/libc/darwin/SDKSettings.json"
test -s "$zig_lib/libc/darwin/libSystem.tbd"
test -d "$zig_lib/libc/include/any-darwin-any"
mkdir -p "$sdk/usr/lib"
ln -s "$zig_lib/libc/darwin/SDKSettings.json" "$sdk/SDKSettings.json"
ln -s "$zig_lib/libc/darwin/libSystem.tbd" "$sdk/usr/lib/libSystem.tbd"
ln -s "$zig_lib/libc/include/any-darwin-any" "$sdk/usr/include"
