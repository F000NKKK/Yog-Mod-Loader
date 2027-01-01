"""Package the reviewed Loader sources, Java 17 API and pinned Java data port."""

import argparse
import hashlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
PREFIX = "yog-loader-sdk/"
API_JAR = "java-api/build/libs/yog-java-api.jar"
SUBSTRATE_REVISION = (ROOT / "installer/substrate-data-revision.txt").read_text(encoding="ascii").strip()
REQUIRED_CLASSES = {"dev/yog/api/YogBus.class", "dev/yog/script/threading/tasks/Task.class", "substrate/data/Value.class"}


def git(root: Path, *args: str) -> str:
    return subprocess.check_output(["git", "-C", str(root), *args], text=True).strip()


def verify_api(jar: Path | io.BytesIO) -> None:
    with zipfile.ZipFile(jar) as archive:
        names = set(archive.namelist())
        if not REQUIRED_CLASSES <= names or archive.testzip() is not None:
            raise ValueError("Java API is incomplete or corrupt")
        for name in names:
            if name.endswith(".class"):
                header = archive.read(name)[:8]
                if len(header) != 8 or header[:4] != b"\xca\xfe\xba\xbe" or not 45 <= int.from_bytes(header[6:8], "big") <= 61:
                    raise ValueError(f"Java API is not Java 17 compatible: {name}")


def add_bytes(archive: zipfile.ZipFile, name: str, data: bytes) -> None:
    if name in archive.namelist():
        raise ValueError(f"duplicate SDK entry: {name}")
    info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
    info.external_attr = 0o100644 << 16
    info.compress_type = zipfile.ZIP_DEFLATED
    archive.writestr(info, data)


def write_sdk(root: Path, substrate: Path, output: Path, expected_source: str) -> None:
    if git(root, "rev-parse", "HEAD") != expected_source:
        raise ValueError("loader SDK checkout is not the reviewed source")
    if git(substrate, "rev-parse", "HEAD") != SUBSTRATE_REVISION:
        raise ValueError("Substrate Data checkout is not the pinned source")
    if git(root, "status", "--porcelain", "--untracked-files=no") or git(substrate, "status", "--porcelain", "--untracked-files=no"):
        raise ValueError("SDK source has tracked changes")
    jar = root / API_JAR
    verify_api(jar)
    port = Path("ports/java/src/main/java")
    sources = git(substrate, "ls-files", str(port)).splitlines()
    if not sources or not all((substrate / name).is_file() for name in sources):
        raise ValueError("Substrate Java source is missing")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        candidate = Path(temp) / "sdk.zip"
        subprocess.run(["git", "-C", str(root), "archive", "--format=zip", f"--prefix={PREFIX}", f"--output={candidate}", expected_source], check=True)
        jar_bytes = jar.read_bytes()
        with zipfile.ZipFile(candidate, "a") as archive:
            add_bytes(archive, PREFIX + API_JAR, jar_bytes)
            for name in [*sources, "LICENSE-APACHE", "LICENSE-MIT"]:
                add_bytes(archive, PREFIX + "vendor/substrate-data/" + name, (substrate / name).read_bytes())
            record = {"source_sha": expected_source, "substrate_sha": SUBSTRATE_REVISION,
                      "java_api_sha256": hashlib.sha256(jar_bytes).hexdigest()}
            add_bytes(archive, PREFIX + "yog-loader-sdk.json", (json.dumps(record, sort_keys=True) + "\n").encode())
        verify_archive(candidate, expected_source)
        candidate.replace(output)


def verify_archive(path: Path, expected_source: str) -> None:
    with zipfile.ZipFile(path) as archive:
        names = archive.namelist()
        if len(set(names)) != len(names) or not all(name.startswith(PREFIX) for name in names) or archive.testzip() is not None:
            raise ValueError("unexpected or corrupt SDK archive entries")
        required = {PREFIX + name for name in (API_JAR, "build.sh", "yog-loader-sdk.json",
                    "vendor/substrate-data/ports/java/src/main/java/substrate/data/Value.java",
                    "vendor/substrate-data/LICENSE-APACHE", "vendor/substrate-data/LICENSE-MIT")}
        if not required <= set(names):
            raise ValueError("incomplete Loader SDK archive")
        record = json.loads(archive.read(PREFIX + "yog-loader-sdk.json"))
        jar = archive.read(PREFIX + API_JAR)
        if record != {"source_sha": expected_source, "substrate_sha": SUBSTRATE_REVISION,
                      "java_api_sha256": hashlib.sha256(jar).hexdigest()}:
            raise ValueError("Loader SDK provenance or API hash mismatch")
        verify_api(io.BytesIO(jar))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--substrate", type=Path)
    parser.add_argument("--verify", action="store_true")
    parser.add_argument("--source-sha", required=True)
    args = parser.parse_args()
    if args.verify:
        verify_archive(args.output, args.source_sha)
    elif args.substrate:
        write_sdk(ROOT, args.substrate, args.output, args.source_sha)
    else:
        parser.error("--substrate is required to build the SDK")


if __name__ == "__main__":
    main()
