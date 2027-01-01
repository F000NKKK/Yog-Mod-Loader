#!/usr/bin/env bash
# Exercise the workflow's retry gate and stale-output refusal without Gradle,
# the network, or any of the developer's artifacts.
set -euo pipefail

script="$(realpath "$(dirname "$0")/build-release-jar.sh")"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
mkdir -p scripts bin
printf '#!/bin/sh\nexit 0\n' > bin/sleep
chmod +x bin/sleep
export PATH="$tmp/bin:$PATH"

cat > build.sh <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
echo "$YOG_GRADLE_REFRESH_DEPENDENCIES" >> attempts
out="artifacts/$2/$4"
case "$SCENARIO" in
    transient)
        if [[ "$YOG_GRADLE_REFRESH_DEPENDENCIES" == 0 ]]; then
            echo "Could not find unsafe-0.2.0.jar"
            exit 0 # build.sh's actual skip semantics
        fi
        ;;
    progressive)
        if [[ "$(wc -l < attempts)" -lt 5 ]]; then
            echo "java.net.http.HttpTimeoutException"; exit 1
        fi
        ;;
    persistent) echo "java.net.http.HttpTimeoutException"; exit 1 ;;
    compiler) echo "Compilation failed: cannot find symbol"; exit 1 ;;
    stale) exit 0 ;;
esac
mkdir -p "$out"
touch "$out/yog.jar"
MOCK
chmod +x build.sh
cat > scripts/merge-runtime-artifacts.py <<'MOCK'
import os
import pathlib
import sys
assert sys.argv[1] == "verify-jars"
assert pathlib.Path(sys.argv[3]).is_file()
if os.environ["SCENARIO"] == "badjar":
    sys.exit(1)
pathlib.Path("verified").touch()
MOCK

check() {
    local scenario="$1" loader="$2" expected="$3" count="$4"
    rm -rf artifacts
    rm -f attempts verified
    if [[ "$scenario" == stale ]]; then
        mkdir -p "artifacts/$loader/1.21.1"
        touch "artifacts/$loader/1.21.1/old.jar"
    fi
    result=0
    SCENARIO="$scenario" bash "$script" "$loader" 1.21.1 > output 2>&1 || result=$?
    [[ "$result" == "$expected" && "$(wc -l < attempts)" == "$count" ]]
    if [[ "$expected" == 0 ]]; then
        [[ -f verified ]]
    else
        [[ ! -f verified ]]
    fi
}
check transient forge 0 2
[[ "$(cat attempts)" == $'0\n1' ]]
check progressive forge 0 5
check persistent forge 1 6
check compiler forge 1 1
check persistent fabric 1 1
check badjar forge 1 1
check stale forge 1 1
echo "7 release jar retry-policy fixtures passed"
