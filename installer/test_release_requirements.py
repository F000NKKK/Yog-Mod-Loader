import tempfile
import unittest
from pathlib import Path

from release_requirements import ROOT, requirements


class ReleaseRequirementsTest(unittest.TestCase):
    def test_release_sdk_has_compiler_requirement_but_symbols_do_not(self):
        manifest = requirements(ROOT)
        self.assertEqual(set(manifest["components"]), {"yog.sdk.loader"})
        self.assertTrue(manifest["components"]["yog.sdk.loader"]["requires"]["rust.toolchain"].startswith(">="))
        self.assertNotIn("requires", manifest)

    def test_different_channel_cannot_publish(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            (path / "rust").mkdir()
            (path / "rust/Cargo.toml").write_text('[workspace.package]\nrust-version = "1.99.0"\n')
            (path / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.100.0"\n')
            with self.assertRaises(ValueError):
                requirements(path)
