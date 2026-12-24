#!/usr/bin/env python3
"""Fixture release merge, identity, symbols and actual JAR ZIP checks."""
import importlib.util
from pathlib import Path
import struct
import tempfile
import unittest
import warnings
import zipfile

spec = importlib.util.spec_from_file_location("merger", Path(__file__).with_name("merge-runtime-artifacts.py"))
merger = importlib.util.module_from_spec(spec)
spec.loader.exec_module(merger)
SHA = "a" * 40


def binary(tag):
    _, kind, machine = merger.PLATFORMS[tag]
    header = bytearray(128)
    if kind == "elf":
        header[:6] = b"\x7fELF\x02\x01"
        struct.pack_into("<H", header, 18, machine)
    elif kind == "mach":
        header[:4] = b"\xcf\xfa\xed\xfe"
        struct.pack_into("<I", header, 4, machine)
    else:
        header = bytearray(1024)
        header[:2] = b"MZ"
        struct.pack_into("<I", header, 60, 64)
        header[64:68] = b"PE\0\0"
        struct.pack_into("<H", header, 68, machine)
        struct.pack_into("<H", header, 86, 0x2000)
        struct.pack_into("<H", header, 88, 0x20B)
        struct.pack_into("<H", header, 70, 2)  # two sections
        struct.pack_into("<H", header, 84, 240)  # optional header size
        struct.pack_into("<I", header, 196, 16)  # data directories
        struct.pack_into("<II", header, 200, 0x1000, 256)
        # .edata at file offset 512/RVA 0x1000, .text at 768/RVA 0x2000.
        struct.pack_into("<IIII", header, 336, 256, 0x1000, 256, 512)
        struct.pack_into("<I", header, 364, 0x40000040)
        struct.pack_into("<IIII", header, 376, 256, 0x2000, 256, 768)
        struct.pack_into("<I", header, 404, 0x60000020)
        struct.pack_into("<IIIII", header, 532, 1, 1, 0x1028, 0x102c, 0x1030)
        struct.pack_into("<IIH", header, 552, 0x2000, 0x1040, 0)
        export = b"Java_dev_yog_NativeBridge_nativeInit\0"
        header[576:576 + len(export)] = export
    return bytes(header)


class RuntimeParts(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.parts = self.root / "parts"
        self.output = self.root / "merged"
        for part, tags in merger.PARTS.items():
            root = self.parts / part
            for tag in tags:
                native = merger.PLATFORMS[tag][0]
                for directory, name in (("natives", native), ("symbols", native + ".debug")):
                    path = root / directory / tag / name
                    path.parent.mkdir(parents=True)
                    path.write_bytes(binary(tag) + directory.encode())
            (root / "source-sha").write_text(SHA + "\n")

    def merge(self):
        merger.merge(self.parts, self.output, SHA)

    def test_exact_five_native_and_symbol_paths(self):
        self.merge()
        merger.verify_tree(self.output / "natives", merger.paths(merger.PLATFORMS))
        with zipfile.ZipFile(self.output / "yog-runtime-symbols.zip") as archive:
            self.assertEqual(len(archive.namelist()), 5)
            for tag, (native, _, _) in merger.PLATFORMS.items():
                self.assertEqual(archive.read(f"symbols/{tag}/{native}.debug"), binary(tag) + b"symbols")

    def test_wrong_source_rejected_without_output(self):
        (self.parts / "windows/source-sha").write_text("b" * 40)
        with self.assertRaisesRegex(ValueError, "Wrong source SHA"):
            self.merge()
        self.assertFalse(self.output.exists())

    def test_wrong_architecture_rejected(self):
        path = self.parts / "linux/natives/macos-aarch64/libyog_runtime.dylib"
        path.write_bytes(binary("macos-x86_64"))
        with self.assertRaisesRegex(ValueError, "architecture"):
            self.merge()

    def test_wrong_windows_symbols_rejected(self):
        path = self.parts / "windows/symbols/windows-x86_64/yog_runtime.dll.debug"
        path.write_bytes(binary("linux-x86_64"))
        with self.assertRaisesRegex(ValueError, "PE binary"):
            self.merge()

    def corrupt_export(self, offset, value, message):
        dll = self.parts / "windows/natives/windows-x86_64/yog_runtime.dll"
        data = bytearray(dll.read_bytes())
        data[offset:offset + len(value)] = value
        dll.write_bytes(data)
        with self.assertRaisesRegex(ValueError, message):
            self.merge()
        self.assertFalse(self.output.exists())

    def test_missing_export_rejected(self):
        self.corrupt_export(576, b"x", "Missing runtime JNI export")

    def test_nonexact_export_name_rejected(self):
        length = len(b"Java_dev_yog_NativeBridge_nativeInit")
        self.corrupt_export(576 + length, b"X", "Missing runtime JNI export")

    def test_bad_export_ordinal_rejected(self):
        self.corrupt_export(560, struct.pack("<H", 1), "Invalid JNI export ordinal")

    def test_forwarded_export_rejected(self):
        self.corrupt_export(552, struct.pack("<I", 0x1080), "forwarded JNI export")

    def test_data_export_rejected(self):
        self.corrupt_export(552, struct.pack("<I", 0x1100), "Unmapped PE export RVA")

    def test_nonexecutable_export_rejected(self):
        self.corrupt_export(404, struct.pack("<I", 0x40000040), "executable code")

    def test_debug_sidecar_may_lack_export_directory(self):
        path = self.parts / "windows/symbols/windows-x86_64/yog_runtime.dll.debug"
        data = bytearray(path.read_bytes())
        data[200:208] = bytes(8)
        path.write_bytes(data)
        self.merge()

    def test_export_directory_missing(self):
        self.corrupt_export(200, bytes(8), "Missing PE export directory")

    def test_missing_and_duplicate_partition_rejected(self):
        path = self.parts / "windows/natives/windows-x86_64/yog_runtime.dll"
        path.unlink()
        with self.assertRaisesRegex(ValueError, "Wrong artifact paths"):
            self.merge()
        path.write_bytes(binary("windows-x86_64"))
        extra = self.parts / "linux/natives/windows-x86_64/yog_runtime.dll"
        extra.parent.mkdir()
        extra.write_bytes(binary("windows-x86_64"))
        with self.assertRaisesRegex(ValueError, "Wrong artifact paths"):
            self.merge()

    def test_no_overwrite(self):
        self.merge()
        with self.assertRaises(FileExistsError):
            self.merge()

    def make_jar(self, replacement=None, duplicate=False):
        jar = self.root / "loader.jar"
        natives = self.output / "natives"
        with zipfile.ZipFile(jar, "w") as archive:
            for relative in merger.paths(merger.PLATFORMS):
                archive.writestr(f"natives/{relative}",
                                 b"wrong" if relative == replacement else (natives / relative).read_bytes())
            if duplicate:
                with warnings.catch_warnings():
                    warnings.simplefilter("ignore", UserWarning)
                    archive.writestr("natives/windows-x86_64/yog_runtime.dll", b"duplicate")
        return jar

    def test_jar_preserves_exact_native_bytes(self):
        self.merge()
        natives = self.output / "natives"
        merger.verify_jars(natives, [self.make_jar()])
        with self.assertRaisesRegex(ValueError, "bytes differ"):
            merger.verify_jars(natives, [self.make_jar("windows-x86_64/yog_runtime.dll")])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            merger.verify_jars(natives, [self.make_jar(duplicate=True)])


if __name__ == "__main__":
    unittest.main()
