#!/usr/bin/env python3
"""Exercise rust-analyzer via stdio on a real yog prepare project graph."""
import argparse
import json
import os
from pathlib import Path
from queue import Queue, Empty
import subprocess
import tempfile
import tomllib
from threading import Thread
import time
from urllib.parse import unquote, urlsplit

SOURCE = "mod support;\npub fn run() -> u32 { support::answer() }\n"
SUPPORT = "pub fn answer() -> u32 { 42 }\n"
MANIFEST = """[mod]
id = "ide-probe"
name = "IDE probe"
version = "0.1.0"
description = "Native editor navigation"
"""


class Session:
    def __init__(self, process):
        self.process = process
        self.messages = Queue()
        self.next_id = 0
        Thread(target=self.read, daemon=True).start()

    def read(self):
        try:
            while True:
                headers = {}
                while True:
                    line = self.process.stdout.readline()
                    if not line:
                        raise EOFError("rust-analyzer stdout closed")
                    if line in (b"\r\n", b"\n"):
                        break
                    key, value = line.decode("ascii").split(":", 1)
                    headers[key.lower()] = value.strip()
                length = int(headers["content-length"])
                data = self.process.stdout.read(length)
                if len(data) != length:
                    raise EOFError("truncated language-server message")
                self.messages.put(json.loads(data))
        except (ValueError, KeyError, EOFError, OSError) as exc:
            self.messages.put(exc)

    def send(self, message):
        data = json.dumps({"jsonrpc": "2.0", **message}, ensure_ascii=False).encode("utf-8")
        self.process.stdin.write(f"Content-Length: {len(data)}\r\n\r\n".encode() + data)
        self.process.stdin.flush()

    def notify(self, method, params=None):
        self.send({"method": method, "params": params})

    def request(self, method, params=None, timeout=30):
        self.next_id += 1
        identifier = self.next_id
        self.send({"id": identifier, "method": method, "params": params})
        deadline = time.monotonic() + timeout
        while True:
            try:
                reply = self.messages.get(timeout=max(0, deadline - time.monotonic()))
            except Empty:
                raise TimeoutError(f"{method} timed out") from None
            if isinstance(reply, Exception):
                raise reply
            if "method" in reply:
                if "id" in reply:
                    self.server_request(reply)
                continue
            if reply.get("id") != identifier:
                continue
            return reply

    def server_request(self, message):
        # The server may request a progress token, capability registration,
        # or workspace configuration while loading the generated graph.
        method = message["method"]
        if method == "workspace/configuration":
            result = [None for _ in message.get("params", {}).get("items", [])]
        elif method in ("window/workDoneProgress/create", "client/registerCapability",
                        "client/unregisterCapability"):
            result = None
        else:
            self.send({"id": message["id"], "error": {"code": -32601, "message": "Unsupported client request"}})
            return
        self.send({"id": message["id"], "result": result})


def location_path(location):
    uri = location.get("targetUri", location.get("uri", ""))
    parsed = urlsplit(uri)
    return Path(unquote(parsed.path)).resolve() if parsed.scheme == "file" else None


def wait_for_location(session, method, params, expected, line, symbol=None):
    deadline = time.monotonic() + 180
    last = None
    while time.monotonic() < deadline:
        reply = session.request(method, params)
        last = reply
        if "error" in reply:
            # Loading the project or a document change can cancel a request.
            if reply["error"].get("code") not in (-32800, -32801, -32802):
                raise RuntimeError(f"{method}: {reply['error']}")
        else:
            result = reply.get("result")
            locations = result if isinstance(result, list) else [result] if isinstance(result, dict) else []
            for location in locations:
                if symbol is not None:
                    if location.get("name") != symbol:
                        continue
                    location = location.get("location", {})
                    if not isinstance(location, dict):
                        continue
                span = location.get("targetSelectionRange", location.get("range", location.get("targetRange", {})))
                if location_path(location) == expected.resolve() and span.get("start", {}).get("line") == line:
                    return
        time.sleep(1)
    raise AssertionError(f"{method} did not resolve {expected}: {last}")


def initialization_options(manifest, catalog):
    if catalog is None:
        options = {
            "checkOnSave": False,
            "cargo": {"buildScripts": {"enable": False}},
            "procMacro": {"enable": False},
            "workspace": {"symbol": {"search": {"kind": "all_symbols", "scope": "workspace"}}},
        }
    else:
        with catalog.open("rb") as source:
            options = tomllib.load(source)["language"]["rust"]["server"]["initialization_options"]
    # This is the declarative product configuration, not a Rust-specific query suffix.
    assert options["workspace"]["symbol"]["search"]["kind"] == "all_symbols"
    assert options["workspace"]["symbol"]["search"]["scope"] == "workspace"
    options["linkedProjects"] = [str(manifest)]
    return options


def check(binary, channel, directory, catalog=None):
    root = directory / "мод 中文 with spaces"
    (root / "src").mkdir(parents=True)
    (root / "yog.toml").write_text(MANIFEST, encoding="utf-8")
    main = root / "src/lib.rs"
    support = root / "src/support.rs"
    main.write_text(SOURCE, encoding="utf-8")
    support.write_text(SUPPORT, encoding="utf-8")
    env = dict(os.environ)
    env.pop("YOG_API_PATH", None)
    env["YOG_API_VERSION"] = "0.110.0"
    env["YOG_HOME"] = str(directory / "yog-home")
    env["RUSTUP_TOOLCHAIN"] = channel
    run = subprocess.run([str(binary), "prepare", "--json"], cwd=root, env=env,
                         capture_output=True, text=True, encoding="utf-8", timeout=30)
    assert run.returncode == 0, run.stderr
    manifest = Path(json.loads(run.stdout)["manifestPath"])
    assert manifest.resolve() == (root / "obj/Cargo.toml").resolve()
    assert not (root / "Cargo.toml").exists()

    log = directory / "rust-analyzer.log"
    with log.open("wb") as errors:
        process = subprocess.Popen(
            ["rustup", "run", channel, "rust-analyzer"], cwd=root, env=env,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=errors,
        )
        session = Session(process)
        try:
            initialize = session.request("initialize", {
                "processId": os.getpid(),
                "rootUri": root.as_uri(),
                "workspaceFolders": [{"uri": root.as_uri(), "name": root.name}],
                "capabilities": {"textDocument": {"definition": {"linkSupport": True}}},
                "initializationOptions": initialization_options(manifest, catalog),
            })
            assert "result" in initialize, initialize
            assert initialize["result"]["capabilities"]["workspaceSymbolProvider"], initialize
            session.notify("initialized", {})
            session.notify("textDocument/didOpen", {"textDocument": {
                "uri": main.as_uri(), "languageId": "rust", "version": 1, "text": SOURCE,
            }})
            position = {"line": 1, "character": SOURCE.splitlines()[1].index("answer")}
            wait_for_location(session, "textDocument/definition",
                              {"textDocument": {"uri": main.as_uri()}, "position": position}, support, 0)
            # A member must be searchable while its source is still closed.
            wait_for_location(session, "workspace/symbol", {"query": "answer"}, support, 0, symbol="answer")
            session.notify("textDocument/didOpen", {"textDocument": {
                "uri": support.as_uri(), "languageId": "rust", "version": 1, "text": SUPPORT,
            }})
            wait_for_location(session, "textDocument/references", {
                "textDocument": {"uri": support.as_uri()},
                "position": {"line": 0, "character": SUPPORT.index("answer")},
                "context": {"includeDeclaration": False},
            }, main, 1)
            session.notify("textDocument/didChange", {
                "textDocument": {"uri": support.as_uri(), "version": 2},
                "contentChanges": [{"text": SUPPORT + "pub fn fresh_reader() -> u32 { 99 }\n"}],
            })
            wait_for_location(session, "workspace/symbol", {"query": "fresh_reader"},
                              support, 1, symbol="fresh_reader")
            assert "fresh_reader" not in support.read_text(encoding="utf-8")
            print("rust-analyzer: cross-file definition, reverse references and workspace symbols in closed/unsaved files")
            assert "result" in session.request("shutdown", timeout=10)
            session.notify("exit")
            process.wait(timeout=10)
            assert process.returncode == 0, process.returncode
        except Exception:
            print(log.read_text(encoding="utf-8", errors="replace")[-12000:])
            raise
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("channel")
    parser.add_argument("--catalog", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="yog-real-rust-lsp-") as directory:
        check(args.binary.resolve(strict=True), args.channel, Path(directory), args.catalog)


if __name__ == "__main__":
    main()
