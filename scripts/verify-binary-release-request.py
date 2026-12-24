#!/usr/bin/env python3
"""Validate the immutable, already-tested loader binary release selection."""

import json
import importlib.util
import os
import re
import subprocess
from pathlib import Path


REQUEST_PATH = "binary-release-request.json"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def parse_request(request):
    require(set(request) in ({"expected_sha", "source_sha", "version", "run_id", "publish"}, {"expected_sha", "source_sha", "version", "run_id", "publish", "arm_equivalence"}), "Unexpected release request fields")
    for key in ("expected_sha", "source_sha"):
        require(isinstance(request[key], str) and re.fullmatch(r"[0-9a-f]{40}", request[key]), f"Invalid {key}")
    require(isinstance(request["version"], str) and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.]+)?", request["version"]), "Invalid release version")
    require(type(request["run_id"]) is int and request["run_id"] > 0, "Invalid release run ID")
    require(request["publish"] is True, "Publication requires an explicit request")
    return request


def validate_run(run, sha, path):
    require(run.get("head_sha") == sha, f"Wrong source SHA for {path}")
    require(run.get("path") == path, f"Unexpected workflow for {path}")
    require(run.get("event") == "push" and run.get("head_branch") == "master", "Not a master push run")
    require(run.get("status") == "completed" and run.get("conclusion") == "success", f"CI is not successful: {path}")


def require_workflow(runs, sha, path):
    matching = [run for run in runs if run.get("head_sha") == sha and run.get("path") == path]
    require(bool(matching), f"Missing workflow: {path}")
    latest = max(matching, key=lambda run: (run.get("run_number", 0), run.get("run_attempt", 0)))
    validate_run(latest, sha, path)


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def gh_api(path):
    return json.loads(subprocess.check_output(["gh", "api", path], text=True))


def require_crate_release_chain(source, parent, repo, git_read, api):
    """Allow only explicitly successful, linear publication requests after source."""
    workflows = {
        "rust/release-request.json": ".github/workflows/publish-crates.yml",
        ".github/bootstrap-crates-request.json": ".github/workflows/bootstrap-crates.yml",
    }
    commits = git_read("rev-list", "--reverse", "--first-parent", f"{source}..{parent}").splitlines()
    require(bool(commits) and commits[-1] == parent, "Missing publication request chain")
    previous = source
    for commit in commits:
        require(git_read("rev-list", "--parents", "-n1", commit).split() == [commit, previous],
                "Publication requests must follow the reviewed source linearly")
        changed = git_read("diff", "--name-only", previous, commit).splitlines()
        require(len(changed) == 1 and changed[0] in workflows, "Only crate release requests may follow the reviewed source")
        path = changed[0]
        request = json.loads(git_read("show", f"{commit}:{path}"))
        require(request.get("expected_sha") == previous and request.get("publish") is True,
                "Invalid crate publication request identity")
        runs = api(f"repos/{repo}/actions/runs?head_sha={commit}&event=push&per_page=100")["workflow_runs"]
        require_workflow(runs, commit, workflows[path])
        previous = commit


def verify(request, repo, git_read=git, api=gh_api):
    source = request["source_sha"]
    parent = request["expected_sha"]
    require(git_read("rev-parse", "HEAD^") == parent, "Request parent is not the reviewed master")
    require(git_read("diff", "--name-only", "HEAD^", "HEAD").splitlines() == [REQUEST_PATH], "Only the binary release request may change")
    if "arm_equivalence" in request:
        spec = importlib.util.spec_from_file_location("arm_fallback", Path(__file__).with_name("verify-debugger-arm-fallback.py"))
        fallback = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(fallback)
        fallback.verify(request, repo, git_read, api, validate_run)
    elif source != parent:
        require_crate_release_chain(source, parent, repo, git_read, api)
    version = request["version"]
    require(f"mod_version={version}" in git_read("show", f"{source}:version.properties").splitlines(), "Version does not match the reviewed source")
    require(bool(git_read("show", f"{source}:docs/releases/{version}.md")), "Missing release notes")
    validate_run(api(f"repos/{repo}/actions/runs/{request['run_id']}"), source, ".github/workflows/release.yml")
    runs = api(f"repos/{repo}/actions/runs?head_sha={source}&event=push&per_page=100")["workflow_runs"]
    for path in (".github/workflows/rust-quality.yml",) if "arm_equivalence" in request else (".github/workflows/rust-quality.yml", ".github/workflows/debugger.yml"):
        require_workflow(runs, source, path)


def main():
    request = parse_request(json.loads(Path(REQUEST_PATH).read_text()))
    verify(request, os.environ["GITHUB_REPOSITORY"])
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        for key in ("source_sha", "version", "run_id"):
            print(f"{key}={request[key]}", file=output)


if __name__ == "__main__":
    main()
