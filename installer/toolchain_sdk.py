"""Create the platform-independent SDK manifest from exact package metadata."""

import json
from pathlib import Path
import re
import tomllib
import zipfile

SDK_ID = "yog.sdk.toolchain"
PACKAGES = {
    "yog.cli": "yog-cli",
    "yog.script.generator": "yog-script-generator",
    "yog.script.compiler": "yog-script-compiler",
    "yog.script.analyzer": "yog-script-analyzer",
}
SEMVER = re.compile(r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?")


def exact(value: str) -> str:
    if not SEMVER.fullmatch(value):
        raise ValueError(f"not an exact SDK version: {value}")
    return value


def component_versions(root: Path) -> dict[str, str]:
    workspace = tomllib.loads((root / "rust/Cargo.toml").read_text())["workspace"]["package"]
    versions = {"rust.toolchain": exact(workspace["rust-version"])}
    for component, package in PACKAGES.items():
        metadata = tomllib.loads((root / "rust/crates" / package / "Cargo.toml").read_text())["package"]
        if metadata["name"] != package:
            raise ValueError(f"unexpected package at {package}")
        versions[component] = exact(metadata["version"])
    return versions


def sdk_manifest(root: Path) -> str:
    version = exact(dict(line.split("=", 1) for line in (root / "version.properties").read_text().splitlines() if "=" in line and not line.startswith("#"))["mod_version"])
    protocol_source = (root / "rust/crates/yog-script-toolchain/src/service/protocol.rs").read_text()
    protocol = re.search(r"^pub\(super\) const VERSION: u16 = ([1-9][0-9]*);$", protocol_source, re.MULTILINE)
    if not protocol or int(protocol[1]) > 65535:
        raise ValueError("invalid worker protocol source")
    members = component_versions(root)
    lines = ["schema = 1", f"version = {json.dumps(version)}", f"protocol = {protocol[1]}", "", "[components]"]
    lines.extend(f"{json.dumps(component)} = {json.dumps(value)}" for component, value in sorted(members.items()))
    return "\n".join(lines) + "\n"


def write_archive(root: Path, output: Path) -> None:
    # Single enclosing directory follows the regular Installer archive contract.
    entry = zipfile.ZipInfo("yog-toolchain-sdk/sdk.toml", (1980, 1, 1, 0, 0, 0))
    entry.external_attr = 0o100644 << 16
    with zipfile.ZipFile(output, "w") as archive:
        archive.writestr(entry, sdk_manifest(root))
