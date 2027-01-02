#!/usr/bin/env bash
# Compile the actual host dispatcher against a minimal server-thread fixture.
# This is a deterministic contract test, not a Minecraft integration test.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
fixtures="$root/tests/server-network"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
jdk="${JAVA_HOME:+$JAVA_HOME/bin/}"
"${jdk}javac" --release 17 -d "$work" \
    "$root/src/main/java/dev/yog/YogServerNetwork.java" \
    "$fixtures/"*.java
"${jdk}java" -cp "$work" dev.yog.Probe
