"""One-time first publication with an explicitly scoped registry token."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import time
import tomllib
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode
from urllib.request import HTTPRedirectHandler, Request, build_opener

ROOT = Path(__file__).resolve().parents[2]
REQUEST_FILE = ".github/bootstrap-crates-request.json"
CONFIG_URL = "https://crates.io/api/v1/trusted_publishing/github_configs"
PUBLISHER = {
    "repository_owner": "F000NKKK",
    "repository_name": "Yog-Mod-Loader",
    "workflow_filename": "publish-crates.yml",
    "environment": "crates-io",
}

class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None

OPENER = build_opener(NoRedirect())


def git(*args: str) -> str:
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def request_packages() -> dict[str, str]:
    request = json.loads((ROOT / REQUEST_FILE).read_text())
    if set(request) != {"expected_sha", "packages", "publish"} or request["publish"] is not True:
        raise ValueError("An explicit first-publication request is required")
    if git("diff", "--name-only", "HEAD^", "HEAD").splitlines() != [REQUEST_FILE]:
        raise ValueError("Only the request may change in a bootstrap commit")
    if request["expected_sha"] != git("rev-parse", "HEAD^"):
        raise ValueError("Reviewed commit mismatch")
    packages = request["packages"]
    if not isinstance(packages, dict) or not packages:
        raise ValueError("Select exact crate versions explicitly")
    for name, version in packages.items():
        if not re.fullmatch(r"yog-[a-z0-9-]+", name):
            raise ValueError("Invalid package name")
        if not isinstance(version, str) or not re.fullmatch(r"\d+\.\d+\.\d+", version):
            raise ValueError("Invalid package version")
        manifest = tomllib.loads((ROOT / "rust/crates" / name / "Cargo.toml").read_text())["package"]
        if manifest["name"] != name or manifest["version"] != version or manifest.get("publish") is False:
            raise ValueError(f"{name}: manifest does not match the reviewed request")
    return packages


def registry_rows(name: str) -> list[dict]:
    url = f"https://index.crates.io/{name[:2]}/{name[2:4]}/{name}"
    req = Request(url, headers={"User-Agent": "Yog-release-bootstrap (github.com/F000NKKK/Yog-Mod-Loader)", "Cache-Control": "no-cache"})
    try:
        with OPENER.open(req, timeout=30) as reply:
            return [json.loads(line) for line in reply if line.strip()]
    except HTTPError as err:
        if err.code == 404:
            return []
        raise RuntimeError(f"{name}: registry returned HTTP {err.code}") from None
    except URLError:
        raise RuntimeError(f"{name}: registry unavailable") from None


def first_version_present(name: str, version: str) -> bool:
    rows = registry_rows(name)
    if not rows:
        return False
    if len(rows) == 1 and rows[0]["vers"] == version and not rows[0].get("yanked"):
        return True
    raise RuntimeError(f"{name}: already exists with another release history; refuse bootstrap")


def cargo_publish(names: list[str], token: str | None = None) -> None:
    env = dict(os.environ)
    for name in ("BOOTSTRAP_TOKEN", "CARGO_REGISTRY_TOKEN", "CARGO_REGISTRIES_CRATES_IO_TOKEN", "ACTIONS_ID_TOKEN_REQUEST_TOKEN", "ACTIONS_ID_TOKEN_REQUEST_URL"):
        env.pop(name, None)
    args = ["cargo", "publish", "--locked", "--registry", "crates-io"]
    if token is None:
        args.append("--dry-run")
    else:
        env["CARGO_REGISTRY_TOKEN"] = token
    for name in names:
        args.extend(["-p", name])
    result = subprocess.run(args, cwd=ROOT / "rust", env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    print(result.stdout.replace(token, "[REDACTED]") if token else result.stdout, end="", flush=True)
    if result.returncode:
        raise RuntimeError("Cargo publication failed; inspect the diagnostic and resume only the same versions")


def wait_for_index(name: str, version: str) -> None:
    for delay in (0, 5, 10, 20, 40, 60, 60):
        time.sleep(delay)
        if first_version_present(name, version):
            return
    raise RuntimeError(f"{name}: upload not confirmed in registry; resume the same version")


def publisher_request(token: str, *, name: str, create: bool = False) -> dict:
    headers = {
        "Authorization": token,
        "User-Agent": "Yog-release-bootstrap (github.com/F000NKKK/Yog-Mod-Loader)",
        "Accept": "application/json",
    }
    url = CONFIG_URL
    body = None
    if create:
        body = json.dumps({"github_config": {"crate": name, **PUBLISHER}}).encode()
        headers["Content-Type"] = "application/json"
    else:
        url += "?" + urlencode({"crate": name, "per_page": 100})
    try:
        with OPENER.open(Request(url, data=body, headers=headers, method="POST" if create else "GET"), timeout=30) as reply:
            return json.load(reply)
    except HTTPError as err:
        raise RuntimeError(f"{name}: trusted publishing API returned HTTP {err.code}") from None
    except URLError:
        raise RuntimeError(f"{name}: trusted publishing API unavailable") from None


def attach_publisher(name: str, token: str) -> None:
    def is_expected(config: dict) -> bool:
        return all(config.get(key) == value for key, value in PUBLISHER.items())
    configs = publisher_request(token, name=name)["github_configs"]
    if not any(is_expected(config) for config in configs):
        publisher_request(token, name=name, create=True)
        configs = publisher_request(token, name=name)["github_configs"]
    if not any(is_expected(config) for config in configs):
        raise RuntimeError(f"{name}: OIDC configuration not confirmed")
    print(f"{name}: Trusted Publishing configured", flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--dry-run", action="store_true")
    mode.add_argument("--publish", action="store_true")
    args = parser.parse_args()
    packages = request_packages()
    pending = [name for name, version in packages.items() if not first_version_present(name, version)]
    if args.check:
        print(f"{len(pending)} new packages; {len(packages) - len(pending)} already published exactly")
        return
    if args.dry_run:
        if pending:
            cargo_publish(pending)
        return
    token = os.environ.get("BOOTSTRAP_TOKEN", "")
    if not token or any(char.isspace() for char in token):
        raise RuntimeError("Missing or invalid CRATES_IO_BOOTSTRAP_TOKEN environment secret")
    for name, version in packages.items():
        if not first_version_present(name, version):
            cargo_publish([name], token)
            wait_for_index(name, version)
        attach_publisher(name, token)


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, ValueError, KeyError, OSError, subprocess.CalledProcessError) as err:
        # Never log authenticated API response bodies or credentials.
        raise SystemExit(str(err) if isinstance(err, (RuntimeError, ValueError)) else type(err).__name__) from None
