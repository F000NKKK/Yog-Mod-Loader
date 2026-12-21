#!/usr/bin/env python3
"""Adapt Rust's GNU linker flags for the pinned Zig 0.16 release toolchain.

Zig 0.16 ignores linker -O1; rustc still emits -Wl,-O1 in
optimized builds. Drop that exact no-op before invoking Zig. Other
arguments, compiler/linker warnings and exit codes remain untouched.
Remove this adapter when cargo-zigbuild upstream handles the flag.
"""
import os
from pathlib import Path
import sys


def linker_args(args: list[str]) -> list[str]:
    if not args or args[0] not in ("cc", "c++"):
        return args
    result = []
    for arg in args:
        if arg == "-Wl,-O1":
            continue
        if arg.startswith("@") and arg.endswith("linker-arguments"):
            # cargo-zigbuild uses rustc's UTF-8, newline-delimited GNU
            # response file and has already normalized its arguments.
            path = Path(arg[1:])
            content = path.read_bytes()
            lines = content.splitlines(keepends=True)
            filtered = b"".join(
                line for line in lines if line.rstrip(b"\r\n") != b"-Wl,-O1"
            )
            if filtered != content:
                path.write_bytes(filtered)
        result.append(arg)
    return result


if __name__ == "__main__":
    zig = os.environ["YOG_REAL_ZIG"]
    os.execv(zig, [zig, *linker_args(sys.argv[1:])])
