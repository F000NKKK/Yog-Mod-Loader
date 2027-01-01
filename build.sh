#!/usr/bin/env bash
# Yog build — a dotnet-style task runner.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

LOADERS=(fabric neoforge forge)

# The active MC platform for each loader is set by minecraft_version inside
# <loader>/gradle.properties; build.sh does not need to know it separately.
# Version-specific Mixin sources live under <loader>/platforms/<mc_version>/.

CONFIG="Release"   # Debug | Release
DEV=1              # build: hot reload in (dev builds); publish: out
RUN_CLIENT=0
NO_BUILD=0
MC_VERSION=""      # --mc <version>: override the loader's active MC platform

usage() {
    cat <<'EOF'
Yog build — a dotnet-style task runner.

Usage: ./build.sh <command> [target] [options]

Commands:
  restore             Fetch dependencies (cargo + every implemented loader)
  build [target]      Compile (default target: all)
  run <loader>        Build, then run that loader's dev server (--client for client)
  test                Run tests (cargo test)
  clean               Remove build outputs and artifacts
  runtime             The release runtime for every platform into every loader's
                      natives, its debug info zipped apart (CI's first step)
  publish <target>    Release build + assemble artifacts/<loader>/ (+ native/)
  release <notes.md>  publish all, then the GitHub release of version.properties'
                      version: every jar and the runtime's debug info
                      (yog-runtime-symbols.zip, Yog Installer's symbols component)
                      — CI does the same on a version's tag (.github/workflows/release.yml)

Targets:
  rust                Rust runtime (native lib)
  api                 java-api's jar (what compiled Yog Script is checked against)
  <loader>            One of the implemented loaders (fabric, neoforge, forge)
  all                 rust + every implemented loader

Loader-bound commands (run, publish) require an explicit loader — there is no
default loader, since Yog targets many (fabric, neoforge, forge, ...).

Options:
  -c, --configuration <Debug|Release>   default: Release
      --client                          run: launch dev client instead of server
      --no-build                        run: skip build, just launch client/server
      --mc <version>                    Minecraft platform override (e.g. 1.21.1);
                                        default comes from <loader>/gradle.properties.
                                        Must match <loader>/versions/<version>.properties
                                        (its sources: <loader>/platforms/<version>/,
                                        or the platform_dir it names).
  -h, --help

Environment:
  YOG_TARGETS=linux-x86_64              only build these runtime platforms
                                        (comma-separated tags or triples)
  YOG_ZIG_DARWIN_SDK=/path/to/sdk       Zig's bundled Darwin sysroot for macOS cross-builds
  YOG_REQUIRE_ALL_TARGETS=1             fail if a selected runtime target is missing or fails
  YOG_PREBUILT_NATIVES=1                publish: take the natives already in
                                        <loader>/src/main/resources/natives/

Examples:
  ./build.sh build
  ./build.sh run fabric --client
  ./build.sh run fabric --client --no-build
  ./build.sh build fabric --mc 1.21.1
  ./build.sh publish fabric
  ./build.sh publish all
  ./build.sh test -c Debug
  ./build.sh clean
EOF
}

die() { echo "error: $*" >&2; exit 1; }

# ── toolchain helpers ────────────────────────────────────────────────────────

native_lib_name() {
    case "$(uname -s)" in
        Linux*)  echo "libyog_runtime.so" ;;
        Darwin*) echo "libyog_runtime.dylib" ;;
        *)       echo "yog_runtime.dll" ;;
    esac
}

# Platform tag matching the Rust runtime / Java host, e.g. linux-x86_64.
platform_tag() {
    local os arch
    case "$(uname -s)" in Linux*) os=linux ;; Darwin*) os=macos ;; *) os=windows ;; esac
    case "$(uname -m)" in
        x86_64|amd64)   arch=x86_64 ;;
        aarch64|arm64)  arch=aarch64 ;;
        *)              arch="$(uname -m)" ;;
    esac
    echo "${os}-${arch}"
}

cargo_profile_dir() { [ "$CONFIG" = "Release" ] && echo release || echo debug; }

is_loader() {
    local l
    for l in "${LOADERS[@]}"; do [ "$l" = "$1" ] && return 0; done
    return 1
}

# Resolve a loader target, failing helpfully for unimplemented / unknown ones.
require_loader() {
    [ -n "${1:-}" ] || die "this command needs a loader (one of: ${LOADERS[*]})"
    if ! is_loader "$1"; then
        case "$1" in
            *)     die "unknown loader: '$1' (have: ${LOADERS[*]})" ;;
        esac
    fi
}

# Find a JDK of the requested major version for the Gradle daemon.
# (Loom/FG require the daemon itself to run on the MC-matching Java.)
find_java() {
    local ver="$1"
    local envvar="YOG_JAVA${ver}_HOME"
    local from_env="${!envvar:-}"
    if [ -n "$from_env" ] && [ -x "$from_env/bin/java" ]; then
        echo "$from_env"; return 0
    fi
    for d in /usr/lib/jvm/java-"$ver"-openjdk-amd64 \
             /usr/lib/jvm/java-1."$ver".0-openjdk-amd64 \
             /usr/lib/jvm/openjdk-"$ver" \
             "$HOME"/.sdkman/candidates/java/"$ver"*; do
        [ -x "$d/bin/java" ] && { echo "$d"; return 0; }
    done
    return 1
}

# Java major version required by the loader's active MC platform
# (java_version in <loader>/versions/<mc>.properties; default 17).
java_for() {
    local loader="$1"
    local mc="${MC_VERSION:-$(grep '^minecraft_version=' "$ROOT/$loader/gradle.properties" | cut -d= -f2)}"
    local vf="$ROOT/$loader/versions/$mc.properties"
    [ -f "$vf" ] && grep '^java_version=' "$vf" | cut -d= -f2 || echo 17
}

# Run a gradle task inside a loader dir on the platform-matching JDK.
# The Gradle project of the loader's active MC platform: the loader's own,
# or the subproject its versions/<mc>.properties names (`gradle_project`) —
# fabric's unobfuscated releases build in fabric/modern.
gradle_dir() {
    local loader="$1"
    local mc="${MC_VERSION:-$(grep '^minecraft_version=' "$ROOT/$loader/gradle.properties" | cut -d= -f2)}"
    local vf="$ROOT/$loader/versions/$mc.properties"
    local sub=""
    [ -f "$vf" ] && sub="$(grep '^gradle_project=' "$vf" | cut -d= -f2)"
    echo "$loader${sub:+/$sub}"
}

gradle_in() {
    local loader="$1"; shift
    local dir jv jh extra=()
    dir="$(gradle_dir "$loader")"
    jv="$(java_for "$loader")"
    find_java "$jv" >/dev/null || die "JDK $jv not found (set YOG_JAVA${jv}_HOME=/path/to/jdk$jv)"
    jh="$(find_java "$jv")"
    [ -n "$MC_VERSION" ] && extra+=("-Pminecraft_version=$MC_VERSION")
    [ "$DEV" = 0 ] && extra+=("-Pyog_release=true")
    # CI retries only failed dependency resolution; refresh cached negative lookups.
    [ "${YOG_GRADLE_REFRESH_DEPENDENCIES:-0}" = 1 ] && extra+=(--refresh-dependencies)
    ( cd "$ROOT/$dir" && JAVA_HOME="$jh" ./gradlew "${extra[@]}" "$@" )
}

# ── build steps ──────────────────────────────────────────────────────────────

cargo_build() {
    local flag=""; [ "$CONFIG" = "Release" ] && flag="--release"
    cargo build $flag --manifest-path "$ROOT/rust/Cargo.toml"
}

# Supported runtime targets: "triple|tag|os".
RUNTIME_TARGETS=(
    "x86_64-unknown-linux-gnu|linux-x86_64|linux"
    "aarch64-unknown-linux-gnu|linux-aarch64|linux"
    "x86_64-pc-windows-gnu|windows-x86_64|windows"
    "x86_64-apple-darwin|macos-x86_64|macos"
    "aarch64-apple-darwin|macos-aarch64|macos"
)

runtime_lib_for_os() {
    case "$1" in
        windows) echo "yog_runtime.dll" ;;
        macos)   echo "libyog_runtime.dylib" ;;
        *)       echo "libyog_runtime.so" ;;
    esac
}

cargo_builder() { command -v cargo-zigbuild >/dev/null 2>&1 && echo zigbuild || echo build; }

# A release's runtime keeps its debug info only to split it out: the jars get
# it stripped, artifacts/symbols/<tag>/ the rest (yog-symbols reads a
# `<native>.debug` beside the native; Yog Installer's runtime symbols component).
SYMBOLS_DIR="$ROOT/artifacts/symbols"
SYMBOLS_ZIP="$ROOT/artifacts/yog-runtime-symbols.zip"
rust_objcopy() {
    local sysroot host tool
    sysroot="$(rustc --print sysroot)"
    host="$(rustc -vV | sed -n 's/^host: //p')"
    tool="$sysroot/lib/rustlib/$host/bin/rust-objcopy"
    [ -x "$tool" ] || tool="$tool.exe"
    [ -x "$tool" ] || die "rust-objcopy not found for $host; install llvm-tools for the active Rust toolchain"
    # llvm-tools launches outside rustc; its shared LLVM library lives in the sysroot.
    LD_LIBRARY_PATH="$sysroot/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"         DYLD_FALLBACK_LIBRARY_PATH="$sysroot/lib${DYLD_FALLBACK_LIBRARY_PATH:+:$DYLD_FALLBACK_LIBRARY_PATH}"         "$tool" "$@"
}

# Build the runtime for every available platform and embed each into the loader
# jars (resources/natives/<tag>/) so a single jar works on all OSes.
build_rust() {
    echo "==> build rust ($CONFIG) — all platforms"
    local builder profile installed built l
    builder="$(cargo_builder)"
    profile=""; [ "$CONFIG" = "Release" ] && profile="--release"
    # Hot reload only in dev builds (`publish` builds without it).
    local features=""; [ "$DEV" = 1 ] && features="--features dev"
    installed="$(rustup target list --installed 2>/dev/null)"
    built=()
    local split=0
    if [ "$DEV" = 0 ] && [ "$CONFIG" = "Release" ]; then
        rust_objcopy --version >/dev/null
        split=1
        export CARGO_PROFILE_RELEASE_DEBUG=true CARGO_PROFILE_RELEASE_STRIP=none
        rm -rf "$SYMBOLS_DIR" "$SYMBOLS_ZIP"
    fi
    for spec in "${RUNTIME_TARGETS[@]}"; do
        IFS='|' read -r triple tag os <<<"$spec"
        # YOG_TARGETS (comma-separated tags/triples) narrows this, same as `yog build`.
        if [ -n "${YOG_TARGETS:-}" ] && [[ ",${YOG_TARGETS// /}," != *",$tag,"* && ",${YOG_TARGETS// /}," != *",$triple,"* ]]; then
            continue
        fi
        if ! grep -qx "$triple" <<<"$installed"; then
            [ "${YOG_REQUIRE_ALL_TARGETS:-0}" != 1 ] || die "Rust target $triple ($tag) is not installed"
            echo "    skip $tag (target not installed)"
            continue
        fi
        local sdk_env=()
        if [ "$os" = macos ] && [ "$builder" = zigbuild ] &&
            [ -z "${SDKROOT:-}" ] && [ -n "${YOG_ZIG_DARWIN_SDK:-}" ]; then
            test -s "$YOG_ZIG_DARWIN_SDK/SDKSettings.json" || die "Darwin SDK metadata missing"
            test -s "$YOG_ZIG_DARWIN_SDK/usr/lib/libSystem.tbd" || die "Darwin system stubs missing"
            sdk_env=("SDKROOT=$YOG_ZIG_DARWIN_SDK")
        fi
        if env "${sdk_env[@]}" cargo "$builder" $profile $features --target "$triple" -p yog-runtime \
                --manifest-path "$ROOT/rust/Cargo.toml"; then
            local src="$ROOT/rust/target/$triple/$(cargo_profile_dir)/$(runtime_lib_for_os "$os")"
            if [ -f "$src" ] && [ "$split" = 1 ]; then
                local lib; lib="$(basename "$src")"
                mkdir -p "$SYMBOLS_DIR/$tag" "$ROOT/rust/target/$triple/stripped"
                rust_objcopy --only-keep-debug "$src" "$SYMBOLS_DIR/$tag/$lib.debug"
                rust_objcopy --strip-debug "$src" "$ROOT/rust/target/$triple/stripped/$lib"
                src="$ROOT/rust/target/$triple/stripped/$lib"
            fi
            if [ -f "$src" ]; then
                for l in "${LOADERS[@]}"; do
                    mkdir -p "$ROOT/$l/src/main/resources/natives/$tag"
                    cp "$src" "$ROOT/$l/src/main/resources/natives/$tag/"
                done
                built+=("$tag")
            elif [ "${YOG_REQUIRE_ALL_TARGETS:-0}" = 1 ]; then
                die "runtime artifact not found for $tag: $src"
            fi
        else
            [ "${YOG_REQUIRE_ALL_TARGETS:-0}" != 1 ] || die "runtime build failed for $tag"
            echo "    skip $tag (build failed — toolchain/SDK?)"
        fi
    done
    [ ${#built[@]} -gt 0 ] || die "no runtime platform built"
    echo "    embedded runtime for: ${built[*]}"
    if [ "$split" = 1 ]; then
        unset CARGO_PROFILE_RELEASE_DEBUG CARGO_PROFILE_RELEASE_STRIP
        (cd "$(dirname "$SYMBOLS_DIR")" && zip -qr "$SYMBOLS_ZIP" "$(basename "$SYMBOLS_DIR")")
        echo "    runtime debug info -> ${SYMBOLS_ZIP#$ROOT/}"
    fi
}

# Gradle keeps build/ outputs from the previously selected MC platform; on a
# platform switch the stale expanded resources (mods.toml with the old version
# range) would leak into the next build/run. Clean when the platform changes.
ensure_platform_clean() {
    local loader="$1"
    local mc="${MC_VERSION:-$(grep '^minecraft_version=' "$ROOT/$loader/gradle.properties" | cut -d= -f2)}"
    local marker="$ROOT/$loader/build/.yog_platform"
    if [ -f "$marker" ] && [ "$(cat "$marker")" = "$mc" ]; then
        return 0
    fi
    if [ -d "$ROOT/$loader/build" ]; then
        # Cleaning stops every Gradle daemon — a dev game running from this
        # loader would die with it. Don't.
        if pgrep -f "$ROOT/$loader/run" >/dev/null 2>&1 || pgrep -af "devlaunchinjector|KnotClient|net.minecraftforge.bootstrap|cpw.mods.bootstraplauncher" | grep -q "$ROOT/$loader"; then
            echo "error: a game is running from $loader/ — switching it to $mc would stop it (Gradle daemons, build/)." >&2
            echo "       Close the game first, or build $(cat "$marker" 2>/dev/null || echo 'the current platform') only." >&2
            exit 1
        fi
        echo "    platform switch ($loader -> $mc): cleaning stale build outputs"
        rm -rf "$ROOT/$loader/build"
        # A warm Gradle daemon (Loom especially) keeps zip filesystems open
        # for jars under build/ — after deleting them the next remapJar dies
        # with ClosedFileSystemException. Restart the daemon on switch.
        gradle_in "$loader" --stop >/dev/null 2>&1 || true
    fi
    mkdir -p "$ROOT/$loader/build"
    printf '%s' "$mc" > "$marker"
}

# java-api's jar: what compiled Yog Script is checked against. Its bytecode
# is the oldest Java any loader version runs (versions/*.properties), so
# javac of every newer release reads it; built by a loader's Gradle wrapper.
build_api() {
    echo "==> build java-api"
    local jv jh
    jv="$(grep -h '^java_version=' "$ROOT"/*/versions/*.properties | cut -d= -f2 | sort -n | head -1)"
    jh="$(find_java "$jv")" || die "JDK $jv not found (set YOG_JAVA${jv}_HOME=/path/to/jdk$jv)"
    ( cd "$ROOT/${LOADERS[0]}" && JAVA_HOME="$jh" ./gradlew -p "$ROOT/java-api" -Pjava_release="$jv" jar )
}

build_loader() {
    echo "==> build $1"
    ensure_platform_clean "$1"
    gradle_in "$1" build
}

build_target() {
    case "$1" in
        rust) build_rust ;;
        api)  build_api ;;
        all)  build_rust; build_api; local l; for l in "${LOADERS[@]}"; do build_loader "$l"; done ;;
        *)    require_loader "$1"; build_rust; build_loader "$1" ;;
    esac
}

# ── commands ────────────────────────────────────────────────────────────────

cmd_restore() {
    echo "==> restore: cargo fetch"
    cargo fetch --manifest-path "$ROOT/rust/Cargo.toml"
    local l
    for l in "${LOADERS[@]}"; do
        echo "==> restore: $l (resolve plugins/deps)"
        gradle_in "$l" --quiet help
    done
}

cmd_build() { build_target "${1:-all}"; }

cmd_run() {
    require_loader "${1:-}"
    local loader="$1"
    if [ "$NO_BUILD" -eq 0 ]; then
        build_rust
    else
        echo "==> run: $loader — skipping build (--no-build)"
    fi
    ensure_platform_clean "$loader"
    if [ "$RUN_CLIENT" = 1 ]; then
        echo "==> run: $loader dev client"
        gradle_in "$loader" runClient
    else
        echo "==> run: $loader dev server"
        gradle_in "$loader" runServer
    fi
}

cmd_test() {
    echo "==> test: cargo test ($CONFIG)"
    local flag=""; [ "$CONFIG" = "Release" ] && flag="--release"
    cargo test $flag --manifest-path "$ROOT/rust/Cargo.toml"
}

cmd_clean() {
    echo "==> clean"
    cargo clean --manifest-path "$ROOT/rust/Cargo.toml" || true
    local l
    for l in "${LOADERS[@]}"; do gradle_in "$l" clean || true; done
    rm -rf "$ROOT/artifacts"
    echo "    removed rust/target, <loader>/build, artifacts/"
}

# Publish a single loader for a specific MC version.
publish_loader() {
    local loader="$1"
    local mc="$2"
    echo "==> publish $loader $mc"
    # The jars are where that platform's Gradle project builds them.
    local libs="$ROOT/$(MC_VERSION="$mc" gradle_dir "$loader")/build/libs"
    # Jars from previous mod versions linger in build/libs (Gradle never
    # removes them) and would be copied into artifacts/ alongside the fresh
    # one — always start from an empty libs dir.
    rm -f "$libs/"*.jar
    # Scaffold / unported platforms fail to compile — skip with a warning
    # rather than aborting the whole publish.
    if MC_VERSION="$mc" build_loader "$loader"; then
        local out="$ROOT/artifacts/$loader/$mc"
        rm -rf "$out"; mkdir -p "$out"
        local archive="$(grep '^archives_base_name=' "$ROOT/$loader/gradle.properties" | cut -d= -f2)"
        find "$libs" -maxdepth 1 -name "${archive}*${mc}*.jar" \
            ! -name '*-dev.jar' ! -name '*-sources.jar' ! -name '*-slim.jar' -exec cp {} "$out/" \; 2>/dev/null || true
        echo "    artifacts/$loader/$mc/ <- $(ls -1 "$out" 2>/dev/null | tr '\n' ' ')"
    else
        echo "    WARNING: $loader $mc build failed — skipping (scaffold / unported?)"
    fi
}

# List all MC versions available for a loader (from versions/ directory).
list_versions() {
    local loader="$1"
    local vdir="$ROOT/$loader/versions"
    if [ -d "$vdir" ]; then
        find "$vdir" -name '*.properties' -exec basename {} .properties \; | sort -V
    fi
}

cmd_publish() {
    [ -n "${1:-}" ] || die "publish needs a target: a loader (${LOADERS[*]}) or 'all'"
    CONFIG="Release"
    DEV=0           # a release: no hot reload, in the runtime or the jars
    # Natives already in <loader>/src/main/resources/natives/ (CI builds
    # them once, then each jar apart): taken as they are.
    if [ "${YOG_PREBUILT_NATIVES:-0}" = 1 ]; then
        echo "==> natives: prebuilt (YOG_PREBUILT_NATIVES)"
    else
        build_rust  # embeds all-platform natives into the loader jars
    fi

    if [ "$1" = "all" ]; then
        local l v
        for l in "${LOADERS[@]}"; do
            local versions
            versions="$(list_versions "$l")"
            if [ -z "$versions" ]; then
                # No version dir — fall back to default from gradle.properties.
                publish_loader "$l" "${MC_VERSION:-$(grep '^minecraft_version=' "$ROOT/$l/gradle.properties" | cut -d= -f2)}"
            else
                for v in $versions; do
                    publish_loader "$l" "$v"
                done
            fi
        done
    else
        require_loader "$1"
        publish_loader "$1" "${MC_VERSION:-$(grep '^minecraft_version=' "$ROOT/$1/gradle.properties" | cut -d= -f2)}"
    fi

    echo "==> published to artifacts/ (self-contained jars)"
}

# The GitHub release of version.properties' version, `notes` its text: every
# loader's jars and the runtime's debug info — a release without it can't
# give Yog Installer's runtime symbols component, so there's none.
cmd_release() {
    local notes="${1:-}"
    [ -f "$notes" ] || die "release needs its notes: ./build.sh release <notes.md>"
    command -v gh >/dev/null 2>&1 || die "releasing needs gh (the GitHub CLI)"
    [ -z "$(git -C "$ROOT" status --porcelain)" ] || die "uncommitted changes: commit before releasing"
    local version; version="$(grep '^mod_version=' "$ROOT/version.properties" | cut -d= -f2)"
    cmd_publish all
    [ -f "$SYMBOLS_ZIP" ] || die "no ${SYMBOLS_ZIP#$ROOT/}: the release would lack the runtime's debug info"
    local jars; mapfile -t jars < <(find "$ROOT/artifacts" -name '*.jar' | sort)
    [ "${#jars[@]}" -gt 0 ] || die "no jars in artifacts/"
    git -C "$ROOT" tag "$version"
    git -C "$ROOT" push origin "$version"
    # A version with a suffix (0.7.0-beta.1) is a pre-release.
    local pre=(); [[ "$version" == *-* ]] && pre=(--prerelease)
    (cd "$ROOT" && gh release create "$version" "${jars[@]}" "$SYMBOLS_ZIP" \
        --title "Yog $version" --notes-file "$notes" "${pre[@]}")
    echo "==> released $version: ${#jars[@]} jar(s) and ${SYMBOLS_ZIP#$ROOT/}"
}

# ── dispatch ─────────────────────────────────────────────────────────────────

[ $# -eq 0 ] && { usage; exit 0; }
cmd="$1"; shift

targets=()
while [ $# -gt 0 ]; do
    case "$1" in
        -c|--configuration)
            case "${2:-}" in
                [Dd]ebug)   CONFIG="Debug" ;;
                [Rr]elease) CONFIG="Release" ;;
                *) die "configuration must be Debug or Release" ;;
            esac
            shift 2 ;;
        --client) RUN_CLIENT=1; shift ;;
        --server) RUN_CLIENT=0; shift ;;
        --no-build) NO_BUILD=1; shift ;;
        --mc)
            [ -n "${2:-}" ] || die "--mc needs a version (e.g. 1.21.1)"
            MC_VERSION="$2"; shift 2 ;;
        -h|--help) usage; exit 0 ;;
        -*) die "unknown option: $1" ;;
        *)  targets+=("$1"); shift ;;
    esac
done

target="${targets[0]:-}"

case "$cmd" in
    restore)        cmd_restore ;;
    build)          cmd_build "${target:-all}" ;;
    run)            cmd_run "$target" ;;
    test)           cmd_test ;;
    clean)          cmd_clean ;;
    runtime)        CONFIG="Release"; DEV=0; build_rust ;;
    publish)        cmd_publish "$target" ;;
    release)        cmd_release "$target" ;;
    -h|--help|help) usage ;;
    *) echo "unknown command: $cmd" >&2; usage; exit 2 ;;
esac