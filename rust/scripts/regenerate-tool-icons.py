#!/usr/bin/env python3
"""Regenerate resource-only COFF objects from the approved tool ICOs with Zig RC."""
import argparse
from pathlib import Path
import subprocess
import sys

from importlib.machinery import SourceFileLoader
from importlib.util import spec_from_loader, module_from_spec

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--zig", required=True, type=Path)
    opt = parser.parse_args()
    zig = opt.zig.resolve()
    # Keep the canonical asset index in the verifier.
    loader = SourceFileLoader("tool_icons", str(Path(__file__).with_name("check-tool-icons.py")))
    spec = spec_from_loader(loader.name, loader)
    verifier = module_from_spec(spec)
    loader.exec_module(verifier)
    for _, asset in verifier.ASSETS:
        for arch, machine in [("x86", "X86"), ("x86_64", "X64"), ("aarch64", "ARM64")]:
            subprocess.run(
                [str(zig), "rc", "/:auto-includes", "none", "/:output-format", "coff",
                 "/:target", machine, "/fo", f"{asset.name}.{arch}.coff", f"{asset.name}.rc"],
                cwd=asset.parent, check=True,
            )
    subprocess.run([sys.executable, str(Path(__file__).with_name("check-tool-icons.py"))], check=True)

if __name__ == "__main__":
    main()
