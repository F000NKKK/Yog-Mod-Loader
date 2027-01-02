"""Generate literal CI checkout pins from the reviewed SDK revision."""
import argparse
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
PIN = re.compile(r"(repository: F000NKKK/Substrate-Data\n\s+ref: )([^\n]+)")


def synchronize(root: Path, check: bool) -> int:
    revision = (root / "installer/substrate-data-revision.txt").read_text().strip()
    if not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise ValueError("Invalid reviewed Substrate Data SHA")
    count = 0
    for workflow in sorted((root / ".github/workflows").glob("*.yml")):
        old = workflow.read_text()
        new, matched = PIN.subn(lambda m: m[1] + revision, old)
        count += matched
        if new != old:
            if check:
                raise ValueError(f"Stale reviewed checkout pin: {workflow.name}")
            workflow.write_text(new)
    if count < 4:
        raise ValueError("Missing reviewed checkout pins")
    return count


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Reject drift without editing")
    args = parser.parse_args()
    print(f"{synchronize(ROOT, args.check)} verified Substrate Data checkout pins")
