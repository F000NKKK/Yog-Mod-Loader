#!/usr/bin/env python3
"""Synchronize declared SDK versions in authored release documentation.

The workspace manifests are authoritative. Historical release notes and design
documents are intentionally not rewritten.
"""
import argparse
import pathlib
import re
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[1]
CRATES = ROOT / "crates"
API_MANIFEST = CRATES / "yog-script-toolchain/src/project/manifest.rs"
NATIVE_MANIFEST = CRATES / "yog-script-toolchain/src/script/native.rs"


def versions():
    return {
        package["name"]: package["version"]
        for file in CRATES.glob("*/Cargo.toml")
        for package in [tomllib.loads(file.read_text(encoding="utf-8"))["package"]]
    }


def synchronize(text, version_map):
    def cargo_version(match):
        name = match["name"]
        return match["prefix"] + version_map.get(name, match["version"])

    text = re.sub(
        r"(?m)^(?P<prefix>cargo add (?P<name>yog-[\w-]+)@)(?P<version>\d+\.\d+\.\d+)(?=\s*$)",
        cargo_version,
        text,
    )
    text = re.sub(
        r"(?m)^(?P<prefix>cargo install --locked (?P<name>yog-[\w-]+) --version )(?P<version>\d+\.\d+\.\d+)(?=\s*$)",
        cargo_version,
        text,
    )
    return re.sub(
        r'(yog_api = ")\d+\.\d+\.\d+(")',
        lambda m: m[1] + version_map["yog-api"] + m[2],
        text,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail without modifying stale documentation")
    args = parser.parse_args()
    version_map = versions()
    paths = sorted(CRATES.glob("*/README*.md")) + sorted(ROOT.parent.glob("README*.md"))
    changes = []
    for path in paths:
        before = path.read_text(encoding="utf-8")
        after = synchronize(before, version_map)
        if before != after:
            changes.append((path, after))
    before = API_MANIFEST.read_text(encoding="utf-8")
    after, count = re.subn(
        r'(const FALLBACK_API_VERSION: &str = ")\d+\.\d+(?:\.\d+)?(";)',
        lambda m: m[1] + version_map["yog-api"].rsplit(".", 1)[0] + ".0" + m[2],
        before,
    )
    if count != 1:
        raise RuntimeError("expected exactly one CLI API fallback")
    if before != after:
        changes.append((API_MANIFEST, after))
    before = NATIVE_MANIFEST.read_text(encoding="utf-8")
    after = before
    for name, package in (("RUNTIME_VERSION", "yog-script-runtime"), ("DI_VERSION", "yog-di")):
        after, count = re.subn(
            rf'(const {name}: &str = ")\d+\.\d+\.\d+(";)',
            lambda m: m[1] + version_map[package] + m[2],
            after,
        )
        if count != 1:
            raise RuntimeError(f"expected exactly one native dependency version: {name}")
    if before != after:
        changes.append((NATIVE_MANIFEST, after))
    for path, content in changes:
        print(f'{"stale" if args.check else "updated"}: {path.relative_to(ROOT.parent)}')
        if not args.check:
            path.write_text(content, encoding="utf-8")
    if args.check and changes:
        return 1
    print(f"Checked {len(paths)} README files, CLI fallback and native dependency versions")
    return 0


if __name__ == "__main__":
    sys.exit(main())
