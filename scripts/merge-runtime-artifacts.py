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


def verify_windows_export(path):
    """Read the actual PE32+ export directory, not arbitrary DLL strings."""
    expected = b"Java_dev_yog_NativeBridge_nativeInit\0"
    data = path.read_bytes()

    def read(offset, size):
        require(0 <= offset <= len(data) and 0 <= size <= len(data) - offset,
                f"Truncated PE export metadata: {path}")
        return data[offset:offset + size]

    def u16(offset):
        return struct.unpack("<H", read(offset, 2))[0]

    def u32(offset):
        return struct.unpack("<I", read(offset, 4))[0]

    pe_offset = u32(60)
    optional = pe_offset + 24
    optional_size = u16(pe_offset + 20)
    require(optional_size >= 120 and u32(optional + 108) >= 1,
            f"Missing PE export directory: {path}")
    export_rva, export_size = struct.unpack("<II", read(optional + 112, 8))
    require(export_rva != 0 and export_size >= 40,
            f"Missing PE export directory: {path}")
    sections = []
    section_offset = optional + optional_size
    section_count = u16(pe_offset + 6)
    read(section_offset, section_count * 40)
    for index in range(section_count):
        section = read(section_offset + index * 40, 40)
        virtual_size, address, raw_size, raw_offset = struct.unpack_from("<IIII", section, 8)
        characteristics = struct.unpack_from("<I", section, 36)[0]
        sections.append((address, virtual_size, raw_offset, raw_size, characteristics))

    def locate(rva, size):
        for address, virtual_size, raw_offset, raw_size, flags in sections:
            relative = rva - address
            if 0 <= relative < max(virtual_size, raw_size) and size <= raw_size - relative:
                offset = raw_offset + relative
                read(offset, size)
                return offset, raw_size - relative, flags
        raise ValueError(f"Unmapped PE export RVA {rva:#x}: {path}")

    directory, _, _ = locate(export_rva, 40)
    functions, names, function_rva, name_rva, ordinal_rva = struct.unpack(
        "<IIIII", read(directory + 20, 20))
    require(functions > 0 and names > 0, f"Empty PE export table: {path}")
    function_table, _, _ = locate(function_rva, functions * 4)
    name_table, _, _ = locate(name_rva, names * 4)
    ordinal_table, _, _ = locate(ordinal_rva, names * 2)
    for index in range(names):
        name_offset, available, _ = locate(u32(name_table + index * 4), 1)
        if available < len(expected) or read(name_offset, len(expected)) != expected:
            continue
        ordinal = u16(ordinal_table + index * 2)
        require(ordinal < functions, f"Invalid JNI export ordinal: {path}")
        address = u32(function_table + ordinal * 4)
        require(address != 0 and not export_rva <= address < export_rva + export_size,
                f"Missing or forwarded JNI export: {path}")
        _, _, flags = locate(address, 1)
        require(flags & 0x20000000, f"JNI export does not point to executable code: {path}")
        return
    raise ValueError(f"Missing runtime JNI export {expected[:-1].decode()}: {path}")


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
            if tag == "windows-x86_64":
                verify_windows_export(root / "natives" / tag / native)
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
