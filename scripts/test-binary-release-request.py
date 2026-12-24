#!/usr/bin/env python3
"""Regression tests with no repository writes and no network."""
import importlib.util
import pathlib
import json
import unittest

spec = importlib.util.spec_from_file_location("request", pathlib.Path(__file__).with_name("verify-binary-release-request.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)

SOURCE, PARENT = "a" * 40, "b" * 40


def run(sha, path, conclusion="success"):
    return dict(head_sha=sha, path=path, event="push", head_branch="master", status="completed", conclusion=conclusion)


class ReleaseRequest(unittest.TestCase):
    def request(self, **changes):
        return module.parse_request(dict(expected_sha=PARENT, source_sha=SOURCE, version="0.7.0-beta.6", run_id=123, publish=True) | changes)

    def git(self, *args):
        values = {("rev-parse", "HEAD^"): PARENT, ("rev-list", "--reverse", "--first-parent", f"{SOURCE}..{PARENT}"): PARENT, ("rev-list", "--parents", "-n1", PARENT): f"{PARENT} {SOURCE}", ("show", PARENT + ":rust/release-request.json"): json.dumps({"expected_sha": SOURCE, "publish": True}), ("diff", "--name-only", "HEAD^", "HEAD"): module.REQUEST_PATH, ("diff", "--name-only", SOURCE, PARENT): "rust/release-request.json", ("show", SOURCE + ":version.properties"): "mod_version=0.7.0-beta.6", ("show", SOURCE + ":docs/releases/0.7.0-beta.6.md"): "Release"}
        return values[args]

    def api(self, path):
        if path.endswith("/123"):
            return run(SOURCE, ".github/workflows/release.yml")
        if PARENT in path:
            return {"workflow_runs": [run(PARENT, ".github/workflows/publish-crates.yml")]}
        return {"workflow_runs": [run(SOURCE, ".github/workflows/rust-quality.yml"), run(SOURCE, ".github/workflows/debugger.yml")]}

    def test_reviewed_request(self):
        module.verify(self.request(), "owner/repo", self.git, self.api)

    def test_unrelated_changes_rejected(self):
        with self.assertRaises(ValueError):
            module.verify(self.request(), "owner/repo", lambda *a: "README.md" if a == ("diff", "--name-only", "HEAD^", "HEAD") else self.git(*a), self.api)

    def test_wrong_version_rejected(self):
        with self.assertRaises(ValueError):
            module.verify(self.request(version="0.7.0-beta.7"), "owner/repo", self.git, self.api)

    def test_wrong_artifact_run_rejected(self):
        with self.assertRaises(ValueError):
            module.verify(self.request(), "owner/repo", self.git, lambda p: run(PARENT, ".github/workflows/release.yml") if p.endswith("/123") else self.api(p))

    def test_failed_native_quality_rejected(self):
        with self.assertRaises(ValueError):
            module.verify(self.request(), "owner/repo", self.git, lambda p: {"workflow_runs": [run(SOURCE, ".github/workflows/rust-quality.yml", "failure")]} if SOURCE in p else self.api(p))

    def test_false_publish_rejected(self):
        with self.assertRaises(ValueError):
            self.request(publish=False)

    def test_invalid_request_rejected(self):
        for changes in ({"source_sha": "main"}, {"run_id": True}, {"version": "bad/tag"}):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                self.request(**changes)

    def chain(self, failing=None, unexpected=None, wrong_parent=None, wrong_request=None):
        first, second = "c" * 40, "d" * 40
        commits = [first, second, PARENT]
        paths = ["rust/release-request.json", ".github/bootstrap-crates-request.json", "rust/release-request.json"]
        workflows = [".github/workflows/publish-crates.yml", ".github/workflows/bootstrap-crates.yml", ".github/workflows/publish-crates.yml"]
        values = {("rev-list", "--reverse", "--first-parent", f"{SOURCE}..{PARENT}"): "\n".join(commits)}
        previous = SOURCE
        for commit, path in zip(commits, paths):
            values[("rev-list", "--parents", "-n1", commit)] = f"{commit} {previous if commit != wrong_parent else SOURCE}"
            values[("diff", "--name-only", previous, commit)] = path if commit != unexpected else "src/unreviewed.rs"
            values[("show", f"{commit}:{path}")] = json.dumps({"expected_sha": previous, "publish": commit != wrong_request})
            previous = commit
        def git_read(*args):
            return values[args] if args in values else self.git(*args)
        def api(path):
            for commit, workflow in zip(commits, workflows):
                if f"head_sha={commit}" in path:
                    return {"workflow_runs": [run(commit, workflow, "failure" if commit == failing else "success")]}
            return self.api(path)
        return git_read, api

    def test_existing_crates_bootstrap_then_cli(self):
        module.verify(self.request(), "owner/repo", *self.chain())

    def test_unsuccessful_bootstrap_rejected(self):
        with self.assertRaises(ValueError):
            module.verify(self.request(), "owner/repo", *self.chain(failing="d" * 40))

    def test_unrelated_intermediate_change_rejected(self):
        with self.assertRaises(ValueError):
            module.verify(self.request(), "owner/repo", *self.chain(unexpected="d" * 40))

    def test_non_linear_request_chain_rejected(self):
        with self.assertRaises(ValueError):
            module.verify(self.request(), "owner/repo", *self.chain(wrong_parent="d" * 40))

    def test_unapproved_bootstrap_request_rejected(self):
        with self.assertRaises(ValueError):
            module.verify(self.request(), "owner/repo", *self.chain(wrong_request="d" * 40))


if __name__ == "__main__":
    unittest.main()
