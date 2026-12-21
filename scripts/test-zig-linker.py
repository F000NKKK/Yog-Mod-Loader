#!/usr/bin/env python3
"""Check that the Zig shim removes only the unsupported release flag."""
import importlib.util
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("zig_linker", Path(__file__).with_name("zig-linker.py"))
assert spec and spec.loader
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class ZigLinkerTests(unittest.TestCase):
    def test_exact_linker_flag(self):
        for target in ("x86_64-linux-gnu", "aarch64-linux-gnu", "x86_64-windows-gnu",
                       "aarch64-macos", "x86_64-macos"):
            args = ["cc", "-target", target, "-O1", "-Wl,-O1", "-Wl,-O2",
                    "-Wl,--gc-sections", "some path.o"]
            self.assertEqual(module.linker_args(args), args[:4] + args[5:])

    def test_nontarget_commands_unchanged(self):
        for args in (["version"], ["env"], ["ar", "-Wl,-O1"]):
            self.assertEqual(module.linker_args(args), args)

    def test_response_file(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "linker-arguments"
            path.write_bytes(b"file.o\r\n-Wl,-O1\n-Wl,-O2\n--keep")
            args = ["cc", "-target", "x86_64-linux-gnu", f"@{path}"]
            self.assertEqual(module.linker_args(args), args)
            self.assertEqual(path.read_bytes(), b"file.o\r\n-Wl,-O2\n--keep")


if __name__ == "__main__":
    unittest.main()
