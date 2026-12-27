#!/usr/bin/env python3
"""Exercise the release planner without invoking Cargo or changing manifests."""
import os
import pathlib
import re
import shutil
import subprocess
import tempfile
import tomllib
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parents[1] / "release.sh"
BUMP = re.compile(r"\[dry-run\]\s+(yog-[\w-]+): (\d+\.\d+\.\d+) → (\d+\.\d+\.\d+)")


class ReleasePlanTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = pathlib.Path(self.temp.name)
        shutil.copyfile(SCRIPT, self.root / "release.sh")
        manifests = {
            "yog-api": [],
            "yog-base": [],
            "yog-left": ["yog-base"],
            "yog-right": ["yog-base"],
            "yog-cli": ["yog-left", "yog-right"],
            "yog-unused": [],
        }
        for name, deps in manifests.items():
            path = self.root / "crates" / name / "Cargo.toml"
            path.parent.mkdir(parents=True)
            dependencies = "".join(f'{dep} = {{ workspace = true }}\n' for dep in deps)
            path.write_text(
                f'[package]\nname = "{name}"\nversion = "0.3.2"\n'
                f'[dependencies]\n{dependencies}', encoding="utf-8"
            )
        self.before = self.snapshot()

    def snapshot(self):
        return {p.relative_to(self.root): p.read_bytes() for p in self.root.rglob("*") if p.is_file()}

    def run_plan(self, *args, success=True):
        result = subprocess.run(
            ["bash", str(self.root / "release.sh"), *args, "--dry-run"],
            capture_output=True, text=True, encoding="utf-8", check=False,
        )
        self.assertEqual(result.returncode == 0, success, result.stdout + result.stderr)
        self.assertEqual(self.snapshot(), self.before)
        return BUMP.findall(re.sub(r"\x1b\[[0-9;]*m", "", result.stderr))

    def test_overlapping_roots_and_duplicate(self):
        self.assertEqual(self.run_plan("yog-base", "yog-left", "yog-base", "--minor"), [
            ("yog-base", "0.3.2", "0.4.0"), ("yog-left", "0.3.2", "0.4.0"),
            ("yog-right", "0.3.2", "0.4.0"), ("yog-cli", "0.3.2", "0.4.0"),
        ])

    def test_major_explicit_roots_minor_dependents(self):
        self.assertEqual(self.run_plan("yog-base", "yog-left", "--major"), [
            ("yog-base", "0.3.2", "1.0.0"), ("yog-left", "0.3.2", "1.0.0"),
            ("yog-right", "0.3.2", "0.4.0"), ("yog-cli", "0.3.2", "0.4.0"),
        ])

    def test_patch_does_not_cascade(self):
        self.assertEqual(self.run_plan("yog-left", "yog-base", "--patch"), [
            ("yog-base", "0.3.2", "0.3.3"), ("yog-left", "0.3.2", "0.3.3"),
        ])

    def test_no_cascade(self):
        self.assertEqual(self.run_plan("yog-left", "yog-base", "--minor", "--no-cascade"), [
            ("yog-base", "0.3.2", "0.4.0"), ("yog-left", "0.3.2", "0.4.0"),
        ])

    def test_api_semantic_dependency(self):
        self.assertEqual(self.run_plan("yog-api", "--minor"), [
            ("yog-api", "0.3.2", "0.4.0"), ("yog-cli", "0.3.2", "0.4.0"),
        ])

    def test_all_and_conflicting_selection(self):
        plan = self.run_plan("--all", "--minor")
        self.assertEqual(len(plan), 6)
        self.assertEqual(len({name for name, _, _ in plan}), 6)
        self.run_plan("--all", "yog-left", "--minor", success=False)
        self.run_plan("--all", "--patch", success=False)

    def test_applies_union_once_without_publishing(self):
        # The fixture has no Rust sources. Stub the validation tools, then inspect
        # the actual shell script's manifest mutation, not a second planner.
        scripts = self.root / "scripts"
        scripts.mkdir()
        (scripts / "sync-release-docs.py").write_text("", encoding="utf-8")
        bin_dir = self.root / "bin"
        bin_dir.mkdir()
        cargo = bin_dir / "cargo"
        cargo.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        cargo.chmod(0o755)
        workspace = self.root / "Cargo.toml"
        workspace.write_text('[workspace.dependencies]\nyog-base = { version = "=0.3.2", path = "crates/yog-base" }\nyog-left = "~0.3.2"\n')
        result = subprocess.run(
            ["bash", str(self.root / "release.sh"), "yog-base", "yog-left", "--minor", "--no-publish"],
            env={**os.environ, "PATH": f"{bin_dir}:{os.environ['PATH']}"},
            capture_output=True, text=True, encoding="utf-8", check=False,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        requirements = tomllib.loads(workspace.read_text())["workspace"]["dependencies"]
        self.assertEqual(requirements["yog-base"]["version"], "=0.4.0")
        self.assertEqual(requirements["yog-left"], "~0.4.0")
        expected = {"yog-base", "yog-left", "yog-right", "yog-cli"}
        for path in (self.root / "crates").glob("*/Cargo.toml"):
            package = tomllib.loads(path.read_text(encoding="utf-8"))["package"]
            self.assertEqual(package["version"], "0.4.0" if package["name"] in expected else "0.3.2")

    def test_missing_root_is_rejected_before_bumps(self):
        self.assertEqual(self.run_plan("yog-base", "yog-missing", "--minor", success=False), [])


if __name__ == "__main__":
    unittest.main()
