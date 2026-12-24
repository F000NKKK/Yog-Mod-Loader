#!/usr/bin/env python3
"""One-time additive registration, restricted to this reviewed Yog workspace."""
import argparse
import http.client
import json
import os
import sys
import time
from urllib.parse import urlencode

HOST = "crates.io"
PATH = "/api/v1/trusted_publishing/github_configs"
OWNER = "F000NKKK"
OWNER_ID = 22719371
REPO = "Yog-Mod-Loader"
WORKFLOW = "publish-crates.yml"
ENVIRONMENT = "crates-io"
REPOSITORY = f"https://github.com/{OWNER}/{REPO}"
NAMES = frozenset("""yog-abi yog-analysis yog-api yog-body yog-book yog-cli yog-codegen
    yog-codegen-java yog-codegen-rust yog-codegen-typescript yog-codegen-ys yog-command
    yog-config yog-core yog-data yog-debugger yog-di yog-dimensions yog-event yog-font
    yog-formats yog-gfx yog-graphics yog-home yog-hot-reload yog-ids yog-interop yog-inventory
    yog-kit yog-logging yog-mappings yog-media yog-mirror yog-network yog-registry yog-runtime
    yog-script yog-script-analyze yog-script-analyzer yog-script-build yog-script-ids
    yog-script-java yog-script-run yog-storage yog-symbols yog-sync yog-ui yog-worker-channel
    yog-worldgen""".split())


def selection(metadata):
    members = set(metadata["workspace_members"])
    crates = [p for p in metadata["packages"] if p["id"] in members
              and (p["publish"] is None or "crates-io" in p["publish"])]
    names = {p["name"] for p in crates}
    if names != NAMES or len(crates) != len(names):
        raise ValueError("Publishable crate selection changed; stop for review")
    if any(p["repository"] != REPOSITORY for p in crates):
        raise ValueError("Crate outside the reviewed repository")
    return ["yog-worker-channel", *sorted(names - {"yog-worker-channel"})]


def matches(config, name):
    return (config.get("crate") == name
            and config.get("repository_owner", "").casefold() == OWNER.casefold()
            and config.get("repository_owner_id") == OWNER_ID
            and config.get("repository_name", "").casefold() == REPO.casefold()
            and config.get("workflow_filename") == WORKFLOW
            and config.get("environment") == ENVIRONMENT)


class Registry:
    def __init__(self, token):
        self.token = token
        self.next_call = 0.0

    def request(self, method, path, body=None):
        # Fixed origin, no redirects, no token in arguments, output or URLs.
        time.sleep(max(0.0, self.next_call - time.monotonic()))
        self.next_call = time.monotonic() + 1.1
        connection = http.client.HTTPSConnection(HOST, timeout=30)
        try:
            headers = {"Authorization": self.token, "Accept": "application/json",
                       "User-Agent": "Yog-Mod-Loader trusted publisher setup (F000NKKK/Yog-Mod-Loader)"}
            if body is not None:
                headers["Content-Type"] = "application/json"
                body = json.dumps(body).encode("utf-8")
            connection.request(method, path, body, headers)
            response = connection.getresponse()
            raw = response.read(1024 * 1024)
            return response.status, json.loads(raw) if response.status == 200 else None
        except (OSError, http.client.HTTPException, ValueError):
            return 503, None
        finally:
            connection.close()

    def list(self, name):
        path = PATH + "?" + urlencode({"crate": name, "per_page": 20})
        for delay in (1, 3, 10):
            status, data = self.request("GET", path)
            if status not in (429, 500, 502, 503, 504):
                break
            time.sleep(delay)
        if status != 200:
            return status, []
        configs = data["github_configs"]
        meta = data["meta"]
        if meta.get("next_page") is not None or len(configs) != meta["total"]:
            raise ValueError("Unexpected pagination; refusing to create a duplicate")
        return status, configs

    def add(self, name):
        body = {"github_config": {"crate": name, "repository_owner": OWNER,
                "repository_name": REPO, "workflow_filename": WORKFLOW,
                "environment": ENVIRONMENT}}
        return self.request("POST", PATH, body)[0]


def configure(registry, name):
    status, configs = registry.list(name)
    if status == 404:
        return "unpublished"
    if status != 200:
        return f"failed: list HTTP {status}"
    if any(matches(config, name) for config in configs):
        return "already configured"
    if len(configs) >= 5:
        return "failed: existing publisher limit"
    # Never blindly retry a write: a lost response may have created it.
    for _ in range(2):
        status = registry.add(name)
        verified, configs = registry.list(name)
        if verified == 200 and any(matches(config, name) for config in configs):
            return "configured and verified"
        if verified != 200 or status not in (429, 500, 502, 503, 504) or len(configs) >= 5:
            return f"failed: create HTTP {status}, verification HTTP {verified}"
        time.sleep(3)
    return "failed: not verified"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("metadata")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    with open(args.metadata, encoding="utf-8") as source:
        names = selection(json.load(source))
    if args.check:
        print(f"Reviewed {len(names)} publishable Yog workspace crates")
        return 0
    token = os.environ.get("CRATES_IO_BOOTSTRAP_TOKEN")
    if not token:
        raise SystemExit("Temporary environment secret is missing")
    registry = Registry(token)
    counts = {}
    for name in names:
        result = configure(registry, name)
        print(f"{name}: {result}", flush=True)
        counts[result] = counts.get(result, 0) + 1
        if name == "yog-worker-channel" and result not in ("already configured", "configured and verified"):
            raise SystemExit("Known owner crate was not configured; no further changes attempted")
    print("Summary:", json.dumps(counts, sort_keys=True), flush=True)
    return 1 if any(result.startswith("failed:") for result in counts) else 0


if __name__ == "__main__":
    sys.exit(main())
