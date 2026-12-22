#!/usr/bin/env python3
"""Check the real Yog CLI's editor preparation protocol from a clean workspace."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib

MANIFEST = """
[mod]
id = "ide-probe"
name = "IDE probe"
version = "0.1.0"
description = "Prepare without checking"
"""


def invoke(binary, root, env, *args):
    return subprocess.run(
        [str(binary), "prepare", *args],
        cwd=root,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        timeout=30,
        check=False,
    )


def success(result):
    assert result.returncode == 0, result.stderr
    return result.stdout


def check(binary, channel, directory):
    root = directory / "мод 中文 with spaces"
    (root / "src").mkdir(parents=True)
    (root / "yog.toml").write_text(MANIFEST, encoding="utf-8")
    (root / "src/lib.rs").write_text("pub fn value() -> u32 { 42 }\n")
    (root / "src/Broken.ys").write_text("i32 Broken() => Missing;\n")

    # The IDE preparation path must not invoke Cargo or rustup, including
    # a version lookup. The build directory may be the process's cwd.
    fake_bin = directory / "bin"
    fake_bin.mkdir()
    marker = directory / "unexpected-tool-invocation"
    for name in ("cargo", "rustup"):
        tool = fake_bin / name
        tool.write_text('#!/bin/sh\nprintf called > "$YOG_IDE_TEST_MARKER"\nexit 99\n')
        tool.chmod(0o755)
    env = dict(os.environ)
    env.pop("YOG_API_PATH", None)
    env.pop("YOG_API_VERSION", None)
    env["YOG_HOME"] = str(directory / "yog-home")
    env["YOG_IDE_TEST_MARKER"] = str(marker)
    env["PATH"] = str(fake_bin)

    response = success(invoke(binary, root, env, "--json"))
    assert len(response.splitlines()) == 1, response
    payload = json.loads(response)
    assert set(payload) == {"manifestPath"}, payload
    reported = Path(payload["manifestPath"])
    expected = root / "obj" / "Cargo.toml"
    assert reported.is_absolute() and reported.resolve() == expected.resolve()
    graph = tomllib.loads(expected.read_text(encoding="utf-8"))
    assert (expected.parent / graph["lib"]["path"]).resolve() == (root / "src/lib.rs").resolve()
    toolchain = tomllib.loads(expected.with_name("rust-toolchain.toml").read_text())
    assert toolchain["toolchain"]["channel"] == channel, toolchain
    stamp = expected.stat().st_mtime_ns
    plain = success(invoke(binary, root, env)).strip()
    assert Path(plain).resolve() == expected.resolve(), plain
    assert expected.stat().st_mtime_ns == stamp, "unchanged graph was rewritten"
    assert not (root / "Cargo.toml").exists()
    assert not (root / "yog.lock").exists()
    assert not (root / ".vscode").exists()

    missing = directory / "no-project"
    missing.mkdir()
    failed = invoke(binary, missing, env, "--json")
    assert failed.returncode != 0 and not failed.stdout.strip()
    assert not (missing / "obj").exists()
    assert not marker.exists(), "prepare attempted to invoke Cargo or rustup"
    print("IDE protocol: Unicode path, stdout JSON, pinned toolchain, unchanged graph, refusal outside project")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("channel")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="yog-ide-contract-") as directory:
        check(binary, args.channel, Path(directory))


if __name__ == "__main__":
    main()
