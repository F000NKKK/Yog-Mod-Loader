"""List active Java hosts, using the same metadata as build.sh."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
matrix = []
for loader in ("fabric", "forge", "neoforge"):
    for path in sorted((ROOT / loader / "versions").glob("*.properties")):
        properties = dict(
            line.strip().split("=", 1)
            for line in path.read_text(encoding="utf-8").splitlines()
            if "=" in line and not line.lstrip().startswith("#")
        )
        if properties.get("status") != "ported":
            continue
        project = Path(loader) / properties.get("gradle_project", "")
        for name in ("gradlew", "gradle/wrapper/gradle-wrapper.properties"):
            if not (ROOT / project / name).is_file():
                raise SystemExit(f"{path.name}: missing {project / name}")
        matrix.append({
            "loader": loader,
            "mc": path.stem,
            "java": properties["java_version"],
            "project": project.as_posix(),
        })
if not matrix:
    raise SystemExit("No ported Java hosts found")
print(json.dumps({"include": matrix}, separators=(",", ":")))
