#!/usr/bin/env bash
# Build exactly one release matrix entry. Keep Gradle's downloaded artifacts
# on the same runner when Forge dependency resolution has a transient failure.
set -euo pipefail

loader="${1:?loader required}"
mc="${2:?Minecraft version required}"
[[ "$loader" =~ ^(fabric|forge|neoforge)$ ]]
[[ "$mc" =~ ^[0-9]+(\.[0-9]+)+$ ]]

out="artifacts/$loader/$mc"
log="$(mktemp)"
trap 'rm -f "$log"' EXIT

max_attempts=6
for ((attempt=1; attempt<=max_attempts; attempt++)); do
    # Never accept a jar left by an earlier failed attempt. Verify the
    # successful attempt's native payloads before allowing artifact upload.
    rm -rf -- "$out"
    export YOG_GRADLE_REFRESH_DEPENDENCIES=0
    if (( attempt > 1 )); then
        export YOG_GRADLE_REFRESH_DEPENDENCIES=1
    fi
    if ./build.sh publish "$loader" --mc "$mc" 2>&1 | tee "$log" &&
        compgen -G "$out/*.jar" >/dev/null; then
        ls "$out"/*.jar
        python3 scripts/merge-runtime-artifacts.py verify-jars "$loader/src/main/resources/natives" "$out"/*.jar
        exit 0
    fi

    # Don't blanket-retry compiler errors, malformed archives, or other
    # loaders. Every matrix entry must still independently pass verification.
    if [[ "$loader" != forge || "$attempt" == "$max_attempts" ]] ||
        ! grep -Eq 'HttpTimeoutException|[Rr]ead timed out|[Cc]onnect(ion)? timed out|Could not (GET|HEAD|download|resolve all (files|artifacts))|Could not find .*\.jar' "$log"; then
        exit 1
    fi

    echo "Forge dependency resolution failed (attempt $attempt/$max_attempts); retrying with refreshed metadata."
    sleep "$((attempt * 15))"
done
exit 1
