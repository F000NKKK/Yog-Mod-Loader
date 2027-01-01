import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import loader_sdk as sdk


def commit(root: Path) -> str:
    subprocess.run(["git", "-C", str(root), "add", "."], check=True)
    subprocess.run(["git", "-C", str(root), "-c", "user.name=SDK test", "-c", "user.email=sdk-test@invalid", "commit", "-qm", "fixture"], check=True)
    return sdk.git(root, "rev-parse", "HEAD")


def fixture_repo(root: Path) -> None:
    root.mkdir()
    subprocess.run(["git", "init", "-q", str(root)], check=True)


def fixture_jar(path: Path, major: int = 61, complete: bool = True) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "w") as archive:
        names = sorted(sdk.REQUIRED_CLASSES)
        for name in names if complete else names[:-1]:
            archive.writestr(name, b"\xca\xfe\xba\xbe\x00\x00" + major.to_bytes(2, "big"))


class LoaderSdkTest(unittest.TestCase):
    def test_java_port_checkout_and_sdk_share_one_revision(self):
        self.assertRegex(sdk.SUBSTRATE_REVISION, r"^[0-9a-f]{40}$")
        checkout = "repository: F000NKKK/Substrate-Data"
        ref = "ref: ${{ steps.substrate-revision.outputs.sha }}"
        count = 0
        for workflow in (sdk.ROOT / ".github/workflows").glob("*.yml"):
            source = workflow.read_text(encoding="utf-8")
            if checkout not in source:
                continue
            count += source.count(checkout)
            self.assertEqual(source.count(checkout), source.count(ref), workflow.name)
            self.assertEqual(source.count(checkout),
                             source.count("cat installer/substrate-data-revision.txt"),
                             workflow.name)
        self.assertGreaterEqual(count, 4)

    def test_exact_sources_api_and_data_are_delivered_under_one_root(self):
        with tempfile.TemporaryDirectory() as temp:
            root, data = Path(temp) / "loader", Path(temp) / "data"
            fixture_repo(root)
            fixture_repo(data)
            (root / "build.sh").write_text("#!/bin/sh\n")
            (root / "build.sh").chmod(0o755)
            (root / ".gitignore").write_text("java-api/build/\n")
            source = commit(root)
            port = data / "ports/java/src/main/java/substrate/data/Value.java"
            port.parent.mkdir(parents=True)
            port.write_text("package substrate.data; class Value {}\n")
            for name in ("LICENSE-APACHE", "LICENSE-MIT"):
                (data / name).write_text(name)
            revision = commit(data)
            jar = root / sdk.API_JAR
            fixture_jar(jar)
            output = Path(temp) / "sdk.zip"
            with patch.object(sdk, "SUBSTRATE_REVISION", revision):
                sdk.write_sdk(root, data, output, source)
                original = output.read_bytes()
                sdk.verify_archive(output, source)
                with self.assertRaises(ValueError):
                    sdk.verify_archive(output, "0" * 40)
                with zipfile.ZipFile(output) as archive:
                    self.assertIsNone(archive.testzip())
                    self.assertTrue(all(name.startswith(sdk.PREFIX) for name in archive.namelist()))
                    self.assertEqual(archive.read(sdk.PREFIX + sdk.API_JAR), jar.read_bytes())
                    self.assertEqual(archive.read(sdk.PREFIX + "vendor/substrate-data/" + str(port.relative_to(data))), port.read_bytes())
                    self.assertEqual(json.loads(archive.read(sdk.PREFIX + "yog-loader-sdk.json"))["source_sha"], source)
                    self.assertTrue((archive.getinfo(sdk.PREFIX + "build.sh").external_attr >> 16) & 0o111)
                for invalid in ["0" * 40, "1" * 40]:
                    with self.assertRaises(ValueError):
                        sdk.write_sdk(root, data, output, invalid)
                (root / "build.sh").write_text("changed")
                with self.assertRaises(ValueError):
                    sdk.write_sdk(root, data, output, source)
                self.assertEqual(output.read_bytes(), original)

    def test_missing_classes_and_newer_bytecode_fail_closed(self):
        with tempfile.TemporaryDirectory() as temp:
            jar = Path(temp) / "wrong.jar"
            fixture_jar(jar, complete=False)
            with self.assertRaises(ValueError):
                sdk.verify_api(jar)
            fixture_jar(jar, major=65)
            with self.assertRaises(ValueError):
                sdk.verify_api(jar)


if __name__ == "__main__":
    unittest.main()
