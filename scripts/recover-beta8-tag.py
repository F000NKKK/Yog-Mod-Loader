"""One exact tag only; never creates or edits a release."""
import json
import os
import re
import subprocess
from pathlib import Path

SOURCE = "5c549655f67d73d1867a8cb772027ffb14618531"
ORIGINAL = "5bc030ba9b3caef61905d11d34ba9a01ad3ff527"
TAG = "0.7.0-beta.8"
RELEASE_RUN = 51362144299
PUBLISH_RUN = 51375361142
REQUEST = "binary-tag-recovery-request.json"
FILES = {".github/workflows/recover-beta8-tag.yml", "scripts/recover-beta8-tag.py", "scripts/test-recover-beta8-tag.py"}
ARTIFACTS = [{"id":17677536143,"name":"jar-neoforge-1.20.1","digest":"sha256:8be827b9d558e1c0b26bf44ad87fa119bd5c01f37adeb2498d336e3104c09a4f","size_in_bytes":32119873},{"id":17677217838,"name":"jar-neoforge-26.2","digest":"sha256:3eb591a013a44f27cb08392214321246a62a45b378f9d24b3f27c516a04b8413","size_in_bytes":31954867},{"id":17676596855,"name":"jar-fabric-1.21.1","digest":"sha256:330a4e6a39517a07b640922d9577e281dc9cc146f33a8653dff000c69502b0e6","size_in_bytes":33024355},{"id":17676562671,"name":"jar-fabric-26.2","digest":"sha256:c40525f4fcb8692818e9023b3827d449ff1733d36c0a21d8c7b361ccaffc9b29","size_in_bytes":31960029},{"id":17676547146,"name":"jar-forge-1.20.1","digest":"sha256:cdac8ed57ee938ba486f89d7728bea201d36043697d1e9ba8bbf08921c9641d7","size_in_bytes":33061133},{"id":17676316444,"name":"natives","digest":"sha256:225f7d03955c5908880d496dc7917f87327449fa1aca8221912be524c4073a27","size_in_bytes":29456312},{"id":17676222728,"name":"jar-forge-26.2","digest":"sha256:505f02a957584228678043488b3e65444e3b72976d11d7c0e240030c8a27a176","size_in_bytes":31956422},{"id":17676156602,"name":"symbols","digest":"sha256:6fd8ec8cb19e3119919a8f98ca957860595cccbd725269b644aa3902c16f3cc9","size_in_bytes":149561536},{"id":17676142519,"name":"jar-neoforge-1.21.1","digest":"sha256:b20c77038c903301255051d0f9c68a6bd0bb3c22cf484fbc2858484d20406704","size_in_bytes":31956838},{"id":17676093934,"name":"jar-forge-1.21.1","digest":"sha256:70f5301823eb647bc6b55d1025129b32d8a27a7258f4fa9e69993147d8b9e20d","size_in_bytes":32113007},{"id":17675797710,"name":"jar-fabric-1.20.1","digest":"sha256:7e9fed05f3c22cb189cbdd16f96ef337091a75ffa52f5667b78a1c8df25bdb90","size_in_bytes":32893659},{"id":17675603363,"name":"jar-fabric-1.19.2","digest":"sha256:89850c687f42f1876d9b28e42986d8ada40a0a650a99175d041a7abccf1146fc","size_in_bytes":32813545},{"id":17675314202,"name":"jar-forge-1.19.2","digest":"sha256:74482359a4f061bb4b9adcf2b867cc7b36376022794adc18e34dbf277b3fe5b2","size_in_bytes":32976706}]

def require(ok, msg):
    if not ok:
        raise ValueError(msg)

def git(*args):
    return subprocess.check_output(["git",*args],text=True).strip()

def api(path):
    return json.loads(subprocess.check_output(["gh","api",path],text=True))

def releases(repo):
    pages=json.loads(subprocess.check_output(["gh","api","--paginate","--slurp",f"repos/{repo}/releases?per_page=100"],text=True))
    return [release for page in pages for release in page]

def validate_run(run, sha, path, conclusion, attempt):
    require(run.get("head_sha")==sha and run.get("path")==path
            and run.get("head_branch")=="master" and run.get("event")=="push"
            and run.get("status")=="completed" and run.get("conclusion")==conclusion
            and run.get("run_attempt")==attempt,"Unexpected run source, result or attempt")

def validate(req,repo,read=git,query=api,list_releases=releases):
    require(set(req)=={"expected_sha","publish_request_sha","source_sha","tag","publish_run_id","artifact_run_id","create_tag_only","artifacts"},"Unexpected request fields")
    parent=req["expected_sha"]
    require(isinstance(parent,str) and re.fullmatch(r"[a-f0-9]{40}",parent),"Invalid expected parent")
    require((req["publish_request_sha"],req["source_sha"],req["tag"],req["publish_run_id"],req["artifact_run_id"],req["create_tag_only"])
            ==(ORIGINAL,SOURCE,TAG,PUBLISH_RUN,RELEASE_RUN,True),"Wrong exact tag request")
    require(req["artifacts"]==ARTIFACTS,"Artifact pins differ from reviewed run")
    require(read("rev-parse","HEAD^")==parent and read("diff","--name-only",parent,"HEAD")==REQUEST,"Not a one-file request")
    require(read("rev-parse",parent+"^")==ORIGINAL and set(read("diff","--name-only",ORIGINAL,parent).splitlines())==FILES,"Unexpected recovery review changes")
    original=json.loads(read("show",f"{ORIGINAL}:binary-release-request.json"))
    require(original["source_sha"]==SOURCE and original["run_id"]==RELEASE_RUN and original["version"]==TAG and original["publish"] is True and original["arm_equivalence"]["approve_missing_arm_runner"] is True,"Original publication request differs")
    require(read("diff","--name-only",ORIGINAL+"^",ORIGINAL)=="binary-release-request.json","Original request not one-file")
    require(f"mod_version={TAG}" in read("show",f"{SOURCE}:version.properties").splitlines(),"Source version mismatch")
    base=f"repos/{repo}/actions/runs/"
    validate_run(query(base+str(PUBLISH_RUN)),ORIGINAL,".github/workflows/publish-binary-release.yml","failure",1)
    validate_run(query(base+str(RELEASE_RUN)),SOURCE,".github/workflows/release.yml","success",2)
    result=query(base+str(PUBLISH_RUN)+"/jobs?per_page=100")
    jobs={j["name"]:j for j in result["jobs"]}
    require(result["total_count"]==len(result["jobs"])==2 and set(jobs)=={"verify","publish"},"Unexpected publication jobs")
    require(jobs["verify"]["id"]==158730796151 and jobs["verify"]["conclusion"]=="success" and jobs["verify"]["status"]=="completed"
            and jobs["publish"]["id"]==158731058548 and jobs["publish"]["conclusion"]=="failure" and jobs["publish"]["status"]=="completed","Unreviewed publication outcome")
    steps={s["name"]:s["conclusion"] for s in jobs["publish"]["steps"]}
    require(steps.get("Run actions/download-artifact@v8")=="success" and steps.get("Publish exact artifacts on the reviewed commit")=="failure","Artifact download not verified")
    assets=query(base+str(RELEASE_RUN)+"/artifacts?per_page=100")
    require(assets["total_count"]==len(assets["artifacts"])==len(ARTIFACTS),"Artifact count changed")
    actual=[]
    for artifact in assets["artifacts"]:
        require(artifact.get("expired") is False,"Expired artifact")
        actual.append({k:artifact[k] for k in ("id","name","digest","size_in_bytes")})
    require(sorted(actual,key=lambda a:a["id"])==sorted(ARTIFACTS,key=lambda a:a["id"]),"Artifacts changed")
    require(not any(r["tag_name"]==TAG for r in list_releases(repo)),"Release or draft already exists")
    ref=f"refs/tags/{TAG}"
    existing=read("ls-remote","--tags","origin",ref,ref+"^{}")
    require(existing in ("",SOURCE+"\t"+ref),"Tag exists at unexpected object")
    return not existing

def run():
    req=json.loads(Path(REQUEST).read_text())
    repo=os.environ["GITHUB_REPOSITORY"]
    require(repo=="F000NKKK/Yog-Mod-Loader" and os.environ["GITHUB_REF"]=="refs/heads/master","Unexpected repository or branch")
    if validate(req,repo):
        # Non-force push of one exact object; competing writers cannot overwrite it.
        git("push","origin",f"{SOURCE}:refs/tags/{TAG}")
    require(git("ls-remote","--tags","origin",f"refs/tags/{TAG}")==SOURCE+f"\trefs/tags/{TAG}","Tag verification failed")
    print("Exact reviewed tag exists. No release created. Rerun only failed publication job.")

if __name__=="__main__":
    run()
