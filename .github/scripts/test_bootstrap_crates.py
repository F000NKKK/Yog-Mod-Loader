from unittest import TestCase
from unittest.mock import patch
import bootstrap_crates as bootstrap


class BootstrapCratesTests(TestCase):
    @patch.object(bootstrap, "registry_rows", return_value=[])
    def test_new_crate(self, rows):
        self.assertFalse(bootstrap.first_version_present("yog-test", "0.1.0"))

    @patch.object(bootstrap, "registry_rows", return_value=[{"vers": "0.1.0", "yanked": False}])
    def test_exact_resumption(self, rows):
        self.assertTrue(bootstrap.first_version_present("yog-test", "0.1.0"))
        with self.assertRaises(RuntimeError):
            bootstrap.first_version_present("yog-test", "0.2.0")

    @patch.object(bootstrap, "registry_rows", return_value=[{"vers": "0.1.0", "yanked": True}])
    def test_yanked_first_release_not_reused(self, rows):
        with self.assertRaises(RuntimeError):
            bootstrap.first_version_present("yog-test", "0.1.0")

    @patch.object(bootstrap, "publisher_request")
    def test_existing_config_is_not_duplicated(self, request):
        request.return_value = {"github_configs": [bootstrap.PUBLISHER]}
        bootstrap.attach_publisher("yog-test", "not-a-token")
        request.assert_called_once_with("not-a-token", name="yog-test")

    @patch.object(bootstrap, "publisher_request")
    def test_create_and_verify_publisher(self, request):
        request.side_effect = [
            {"github_configs": []},
            {"github_config": bootstrap.PUBLISHER},
            {"github_configs": [bootstrap.PUBLISHER]},
        ]
        bootstrap.attach_publisher("yog-test", "not-a-token")
        self.assertEqual(request.call_count, 3)

    @patch.object(bootstrap, "publisher_request")
    def test_unconfirmed_publisher_fails(self, request):
        request.return_value = {"github_configs": []}
        with self.assertRaises(RuntimeError):
            bootstrap.attach_publisher("yog-test", "not-a-token")

    def test_request_must_match_reviewed_parent(self):
        import json
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / ".github").mkdir()
            (root / bootstrap.REQUEST_FILE).write_text(json.dumps({
                "expected_sha": "a" * 40,
                "packages": {"yog-test": "0.1.0"},
                "publish": True,
            }))
            with patch.object(bootstrap, "ROOT", root), patch.object(
                bootstrap, "git", side_effect=[bootstrap.REQUEST_FILE, "b" * 40]
            ):
                with self.assertRaisesRegex(ValueError, "commit mismatch"):
                    bootstrap.request_packages()
