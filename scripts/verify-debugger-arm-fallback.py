"""One reviewed beta.8 release only; never waive an executed test failure."""
import hashlib
import json
import tomllib

SOURCE = "5c549655f67d73d1867a8cb772027ffb14618531"
PRIOR = "9e8e940a70616264a481015bc4c3064cff0471ae"
CRATES = "29ec5f335b413e1b8e330fb99d601f5b5d9335eb"
RUN, PRIOR_RUN = 51362143977, 51048651138
ARM = "test (macos-latest)"
JOBS = {ARM, "test (macos-15-intel)", "test (ubuntu-24.04)", "test (windows-latest)"}
TREES = {
    "yog-codegen": "120dc6e88d8d14f9b7ece1b8ccf16c4301d8122b",
    "yog-codegen-java": "395dc427e1be413fd52ffdedb897136b3653d240",
    "yog-codegen-typescript": "132cd2fb371e0c67b85ab7cd9f2f981fe9140c83",
    "yog-data": "81cb0f48f467958ccc20cd7894cccf8187566b88",
    "yog-debugger": "e8dd481d83eec69fadf43686f5d60e35f4037c5e",
    "yog-hot-reload": "b1ab126fd55a5bbe54a4ae0b5093920cf11b32a3",
    "yog-ids": "24f23a8ed6f13ae7330e6b523b50c4debf0a6ca3",
    "yog-logging": "cc99c6211d71ec4f6487abfc8467029301dd3812",
    "yog-symbols": "02620f3084e2bd1cd453f441fb67f80d1f903dde",
    "yog-sync": "acc58d5daec4faa6e352d1b1184f7525eb183b9a",
}
LOCK_HASH = "1fc2a5b1b5c02b1dac08ad42f1a3cb275aa3ad49c429760f0627abe1654e2384"
TOOLCHAIN = "73cd44aca13e7e3757fd11cc9d3a2a89d66d6b37"
FILES = {".github/workflows/publish-binary-release.yml", "scripts/verify-binary-release-request.py",
         "scripts/verify-debugger-arm-fallback.py", "scripts/test-debugger-arm-fallback.py"}
EVIDENCE = dict(prior_sha=PRIOR, crate_request_sha=CRATES, debugger_run_id=RUN, debugger_attempt=3,
                prior_debugger_run_id=PRIOR_RUN, quality_run_id=51362144037, crate_run_id=51369220611,
                toolchain_blob=TOOLCHAIN, closure_sha256=LOCK_HASH, trees=TREES, approve_missing_arm_runner=True)

def require(ok, message):
    if not ok:
        raise ValueError(message)

def closure(lock):
    entries = tomllib.loads(lock)["package"]
    def key(p):
        return p["name"], p["version"], p.get("source", "local")
    by_key = {key(p): p for p in entries}
    require(len(by_key) == len(entries), "Duplicate lock records")
    def resolve(spec):
        name, *rest = spec.split(" ", 2)
        candidates = [p for p in entries if p["name"] == name and (not rest or p["version"] == rest[0])
                      and (len(rest) < 2 or p.get("source") == rest[1][1:-1])]
        require(len(candidates) == 1, f"Ambiguous lock dependency {spec}")
        return candidates[0]
    pending, visited = [resolve("yog-debugger"), resolve("yog-symbols")], set()
    while pending:
        p = pending.pop()
        if key(p) not in visited:
            visited.add(key(p))
            pending.extend(resolve(dep) for dep in p.get("dependencies", []))
    return [by_key[k] for k in sorted(visited)]

def compare_inputs(read):
    require(read("merge-base", PRIOR, SOURCE) == PRIOR, "Prior source not ancestor")
    for sha in (PRIOR, SOURCE):
        require(read("rev-parse", f"{sha}:rust-toolchain.toml") == TOOLCHAIN, "Rust toolchain changed")
        for crate, tree in TREES.items():
            require(read("rev-parse", f"{sha}:rust/crates/{crate}") == tree, f"Changed crate {crate}")
    before, after = [closure(read("show", f"{sha}:rust/Cargo.lock")) for sha in (PRIOR, SOURCE)]
    require(before == after and len(after) == 128, "Lock closure changed")
    require(hashlib.sha256(json.dumps(after, sort_keys=True, separators=(",", ":")).encode()).hexdigest() == LOCK_HASH, "Unreviewed closure")
    require({p["name"] for p in after if "source" not in p} == set(TREES), "Unreviewed local dependency")
    a,b = [tomllib.loads(read("show", f"{sha}:rust/Cargo.toml")) for sha in (PRIOR, SOURCE)]
    aw,bw = a["workspace"], b["workspace"]
    ad,bd = aw.pop("dependencies"), bw.pop("dependencies")
    am,bm = aw.pop("members"), bw.pop("members")
    require(a == b, "Workspace settings changed")
    members = {"crates/" + c for c in TREES}
    require(members <= set(am) and members <= set(bm), "Workspace membership changed")
    names = {p["name"] for p in after}
    for dep in ad.keys() | bd.keys():
        def actual(d):
            v = d.get(dep)
            return v.get("package", dep) if isinstance(v, dict) else dep
        if actual(ad) in names or actual(bd) in names:
            require(ad.get(dep) == bd.get(dep), f"Changed workspace dependency {dep}")
    require(not read("diff", "--name-only", PRIOR, SOURCE, "--", ".cargo", "rust/.cargo", "rust-toolchain", "rust/rust-toolchain.toml", "rust/rust-toolchain"), "Cargo config changed")
    w = [read("show", f"{sha}:.github/workflows/debugger.yml") for sha in (PRIOR, SOURCE)]
    require(w[0].split("\nconcurrency:",1)[1] == w[1].split("\nconcurrency:",1)[1], "Debugger workflow settings changed")

def verify(request, repo, read, api, validate_run):
    require(request["source_sha"] == SOURCE and request["version"] == "0.7.0-beta.8" and request["run_id"] == 51362144299, "Fallback confined to reviewed beta.8")
    require(request["arm_equivalence"] == EVIDENCE, "Unreviewed fallback evidence")
    parent = request["expected_sha"]
    require(read("rev-parse", parent+"^") == CRATES and set(read("diff", "--name-only", CRATES, parent).splitlines()) == FILES, "Unexpected fallback review changes")
    require(read("rev-parse", CRATES+"^") == SOURCE and read("diff", "--name-only", SOURCE, CRATES) == "rust/release-request.json", "Wrong crate request")
    base = f"repos/{repo}/actions/runs/"
    release = api(base+str(request["run_id"]))
    validate_run(release, SOURCE, ".github/workflows/release.yml")
    require(release.get("run_attempt") == 2, "Unreviewed release artifact attempt")
    validate_run(api(base+str(EVIDENCE["crate_run_id"])), CRATES, ".github/workflows/publish-crates.yml")
    validate_run(api(base+str(EVIDENCE["quality_run_id"])), SOURCE, ".github/workflows/rust-quality.yml")
    validate_run(api(base+str(PRIOR_RUN)), PRIOR, ".github/workflows/debugger.yml")
    current = api(base+str(RUN))
    require(current.get("head_sha")==SOURCE and current.get("path")==".github/workflows/debugger.yml" and current.get("event")=="push" and current.get("head_branch")=="master" and current.get("status")=="completed" and current.get("conclusion")=="failure" and current.get("run_attempt")==3, "Current run not reviewed cancellation")
    def jobs(run, tail):
        page = api(base+str(run)+tail)
        rows = page["jobs"]
        require(page.get("total_count")==len(rows)==len({j["name"] for j in rows}), "Incomplete or duplicate jobs")
        require(all(j.get("status")=="completed" for j in rows), "Unfinished debugger job")
        return {j["name"]:j for j in rows}
    previous = jobs(PRIOR_RUN, "/jobs?per_page=100")
    require(set(previous)==JOBS and all(j["conclusion"]=="success" for j in previous.values()), "Missing prior coverage")
    require(any(s["name"]=="Test (macOS, as root)" and s["conclusion"]=="success" for s in previous[ARM].get("steps",[])), "Prior ARM test not executed")
    latest = jobs(RUN, "/jobs?per_page=100")
    require(set(latest)==JOBS and all(j["conclusion"]=="success" for n,j in latest.items() if n!=ARM), "Missing current non-ARM coverage")
    def check_arm(job):
        require(job.get("conclusion")=="cancelled" and not job.get("steps") and job.get("runner_id") in (None,0), "Current ARM job executed or failed")
    check_arm(latest[ARM])
    for attempt in range(1,4):
        rows = jobs(RUN, f"/attempts/{attempt}/jobs?per_page=100")
        require(set(rows)==JOBS, "Missing current debugger attempt jobs")
        check_arm(rows[ARM])
        require(all(j["conclusion"]=="success" for n,j in rows.items() if n!=ARM), "Actual non-ARM debugger failure")
    compare_inputs(read)
