import tempfile
import unittest
import tomllib
import zipfile
from pathlib import Path

from release_requirements import ROOT, requirements
from toolchain_sdk import SDK_ID, component_versions, sdk_manifest, write_archive


class ReleaseRequirementsTest(unittest.TestCase):
    def test_release_sdk_has_compiler_requirement_but_symbols_do_not(self):
        manifest = requirements(ROOT)
        self.assertEqual(set(manifest["components"]), {"yog.sdk.loader", SDK_ID})
        self.assertTrue(manifest["components"]["yog.sdk.loader"]["requires"]["rust.toolchain"].startswith(">="))
        self.assertNotIn("requires", manifest)

    def test_sdk_manifest_and_release_constraints_match(self):
        manifest = tomllib.loads(sdk_manifest(ROOT))
        self.assertEqual(manifest["components"], component_versions(ROOT))
        self.assertEqual(requirements(ROOT)["components"][SDK_ID]["requires"],
                         {key: "=" + value for key, value in manifest["components"].items()})
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            first, second = path / "a.zip", path / "b.zip"
            write_archive(ROOT, first)
            write_archive(ROOT, second)
            self.assertEqual(first.read_bytes(), second.read_bytes())
            with zipfile.ZipFile(first) as archive:
                self.assertEqual(archive.namelist(), ["yog-toolchain-sdk/sdk.toml"])
                self.assertEqual(tomllib.loads(archive.read(archive.namelist()[0]).decode()), manifest)

    def test_different_channel_cannot_publish(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            (path / "rust").mkdir()
            (path / "rust/Cargo.toml").write_text('[workspace.package]\nrust-version = "1.99.0"\n')
            (path / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.100.0"\n')
            with self.assertRaises(ValueError):
                requirements(path)
