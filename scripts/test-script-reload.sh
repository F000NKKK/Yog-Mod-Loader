#!/usr/bin/env bash
# Requires the built Java API and a path to the host's SLF4J API JAR.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
api="$root/java-api/build/libs/yog-java-api.jar"
slf4j="${1:?Usage: test-script-reload.sh /path/to/slf4j-api.jar}"
test -f "$api" && test -f "$slf4j"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
sources="$root/java-common/tests/script-reload"
host="$root/java-common/src/main/java/dev/yog/script"
mkdir -p "$work/provider/META-INF/services"
printf '%s\n' probe.Provider > "$work/provider/META-INF/services/dev.yog.script.YsMod"
javac --release 17 -cp "$api" -d "$work/provider" "$sources/Provider.java"
jar cf "$work/provider.jar" -C "$work/provider" .
javac --release 17 -cp "$api" -d "$work/driver" "$host/ModLoader.java" "$host/YsMods.java" "$sources/Probe.java"
java -cp "$work/driver:$api:$slf4j" Probe "$work" "$work/provider.jar"
