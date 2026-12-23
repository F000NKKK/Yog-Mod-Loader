#!/usr/bin/env python3
"""Generate the compatibility contract for the exact loader release checkout."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import tomllib

ROOT = Path(__file__).resolve().parents[1]
VERSION = r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)"


def requirements(root: Path) -> dict:
    workspace = tomllib.loads((root / "rust/Cargo.toml").read_text())["workspace"]["package"]
    channel = tomllib.loads((root / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    rust = workspace["rust-version"]
    if not isinstance(rust, str) or not re.fullmatch(VERSION, rust) or rust != channel:
        raise ValueError("Loader Cargo MSRV and pinned Rust toolchain disagree")
    catalog = tomllib.loads((root / "installer/catalog.toml").read_text())
    components = {component["id"]: component for component in catalog["component"]}
    sdk, compiler = components["yog.sdk.loader"], components["rust.toolchain"]
    if "rust.toolchain" not in sdk["requires"] or compiler["source"]["toolchain"] != channel:
        raise ValueError("SDK catalog and compiler channel disagree")
    # The source SDK builds Rust. Downloading runtime debug symbols alone does not.
    return {"components": {"yog.sdk.loader": {"requires": {"rust.toolchain": ">=" + rust}}}}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.write_text(json.dumps(requirements(ROOT), sort_keys=True, indent=2) + "\n")


if __name__ == "__main__":
    main()
