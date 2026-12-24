#!/usr/bin/env python3
"""Merge the exact runtime parts produced on Linux and Windows."""
import argparse
import hashlib
from pathlib import Path
import re
import shutil
import struct
import zipfile

PLATFORMS = {
    "linux-x86_64": ("libyog_runtime.so", "elf", 62),
    "linux-aarch64": ("libyog_runtime.so", "elf", 183),
    "macos-x86_64": ("libyog_runtime.dylib", "mach", 0x01000007),
    "macos-aarch64": ("libyog_runtime.dylib", "mach", 0x0100000C),
    "windows-x86_64": ("yog_runtime.dll", "pe", 0x8664),
}
PARTS = {"linux": set(PLATFORMS) - {"windows-x86_64"}, "windows": {"windows-x86_64"}}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def paths(tags, debug=False):
    return {f"{tag}/{PLATFORMS[tag][0]}{'.debug' if debug else ''}" for tag in tags}


def verify_tree(root, expected):
    require(root.is_dir(), f"Missing artifact directory: {root}")
    entries = set()
    for entry in root.rglob("*"):
        require(not entry.is_symlink(), f"Unexpected symbolic link: {entry}")
        if entry.is_file():
            require(entry.stat().st_size > 0, f"Empty artifact: {entry}")
            entries.add(entry.relative_to(root).as_posix())
    require(entries == expected,
            f"Wrong artifact paths in {root}: missing {expected - entries}; extra {entries - expected}")


def verify_binary(path, tag):
    _, kind, machine = PLATFORMS[tag]
    with path.open("rb") as stream:
        header = stream.read(64)
        require(len(header) == 64, f"Truncated binary: {path}")
        if kind == "elf":
            require(header[:6] == b"\x7fELF\x02\x01"
                    and struct.unpack_from("<H", header, 18)[0] == machine,
                    f"Wrong ELF architecture: {path}")
        elif kind == "mach":
            require(header[:4] == b"\xcf\xfa\xed\xfe"
                    and struct.unpack_from("<I", header, 4)[0] == machine,
                    f"Wrong Mach-O architecture: {path}")
        else:
            require(header[:2] == b"MZ", f"Not a PE binary: {path}")
            offset = struct.unpack_from("<I", header, 60)[0]
            stream.seek(offset)
            pe = stream.read(26)
            require(len(pe) == 26 and pe[:4] == b"PE\0\0"
                    and struct.unpack_from("<H", pe, 4)[0] == machine
                    and struct.unpack_from("<H", pe, 24)[0] == 0x20B
                    and (struct.unpack_from("<H", pe, 22)[0] & 0x2000),
                    f"Wrong PE architecture: {path}")


def merge(parts, output, source_sha):
    require(re.fullmatch(r"[a-f0-9]{40}", source_sha), "Invalid source SHA")
    for part, tags in PARTS.items():
        root = parts / part
        require((root / "source-sha").read_text().strip() == source_sha,
                f"Wrong source SHA for {part}")
        verify_tree(root / "natives", paths(tags))
        verify_tree(root / "symbols", paths(tags, debug=True))
        for tag in tags:
            native = PLATFORMS[tag][0]
            verify_binary(root / "natives" / tag / native, tag)
            verify_binary(root / "symbols" / tag / (native + ".debug"), tag)
    # All inputs validated before creating the destination. Never overwrite.
    output.mkdir()
    with zipfile.ZipFile(output / "yog-runtime-symbols.zip", "x",
                         compression=zipfile.ZIP_DEFLATED) as archive:
        for part, tags in PARTS.items():
            root = parts / part
            for tag in sorted(tags):
                native = PLATFORMS[tag][0]
                destination = output / "natives" / tag / native
                destination.parent.mkdir(parents=True)
                shutil.copyfile(root / "natives" / tag / native, destination)
                archive.write(root / "symbols" / tag / (native + ".debug"),
                              f"symbols/{tag}/{native}.debug")
    verify_tree(output / "natives", paths(PLATFORMS))
    with zipfile.ZipFile(output / "yog-runtime-symbols.zip") as archive:
        require(set(archive.namelist()) == {f"symbols/{p}" for p in paths(PLATFORMS, debug=True)},
                "Wrong debug archive entries")
        require(archive.testzip() is None, "Corrupted debug archive")


def verify_jars(natives, jars):
    verify_tree(natives, paths(PLATFORMS))
    expected = {}
    for relative in paths(PLATFORMS):
        path = natives / relative
        with path.open("rb") as stream:
            expected[f"natives/{relative}"] = hashlib.file_digest(stream, "sha256").digest()
    for jar in jars:
        with zipfile.ZipFile(jar) as archive:
            entries = [info.filename for info in archive.infolist()
                       if info.filename.startswith("natives/") and not info.is_dir()]
            require(len(entries) == len(expected) and set(entries) == set(expected),
                    f"Wrong or duplicate native entries in {jar}: {entries}")
            for name, digest in expected.items():
                with archive.open(name) as stream:
                    require(hashlib.file_digest(stream, "sha256").digest() == digest,
                            f"Native bytes differ in {jar}: {name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    merger = commands.add_parser("merge")
    merger.add_argument("parts", type=Path)
    merger.add_argument("output", type=Path)
    merger.add_argument("source_sha")
    verifier = commands.add_parser("verify-jars")
    verifier.add_argument("natives", type=Path)
    verifier.add_argument("jars", type=Path, nargs="+")
    args = parser.parse_args()
    if args.command == "merge":
        merge(args.parts, args.output, args.source_sha)
    else:
        verify_jars(args.natives, args.jars)


if __name__ == "__main__":
    main()
