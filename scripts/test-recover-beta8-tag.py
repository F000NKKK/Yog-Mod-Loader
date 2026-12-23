import importlib.util
import pathlib
import unittest
import json

spec=importlib.util.spec_from_file_location("recovery",pathlib.Path(__file__).with_name("recover-beta8-tag.py"))
m=importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)

class TagRecovery(unittest.TestCase):
    def test_validate_accept_and_reject(self):
        parent="a"*40
        req=dict(expected_sha=parent,publish_request_sha=m.ORIGINAL,source_sha=m.SOURCE,tag=m.TAG,publish_run_id=m.PUBLISH_RUN,artifact_run_id=m.RELEASE_RUN,create_tag_only=True,artifacts=m.ARTIFACTS)
        self.tag=""
        self.drafts=[]
        self.artifacts=[dict(a,expired=False) for a in m.ARTIFACTS]
        def git(*args):
            if args[0]=="ls-remote":return self.tag
            return {("rev-parse","HEAD^"):parent,("diff","--name-only",parent,"HEAD"):m.REQUEST,
            ("rev-parse",parent+"^"):m.ORIGINAL,("diff","--name-only",m.ORIGINAL,parent):"\n".join(m.FILES),
            ("show",m.ORIGINAL+":binary-release-request.json"):json.dumps(dict(source_sha=m.SOURCE,run_id=m.RELEASE_RUN,version=m.TAG,publish=True,arm_equivalence=dict(approve_missing_arm_runner=True))),
            ("diff","--name-only",m.ORIGINAL+"^",m.ORIGINAL):"binary-release-request.json",("show",m.SOURCE+":version.properties"):"mod_version="+m.TAG}[args]
        def api(path):
            if "/jobs?" in path:
                return dict(total_count=2,jobs=[dict(name="verify",id=158730796151,conclusion="success",status="completed"),dict(name="publish",id=158731058548,conclusion="failure",status="completed",steps=[dict(name="Run actions/download-artifact@v8",conclusion="success"),dict(name="Publish exact artifacts on the reviewed commit",conclusion="failure")])])
            if "/artifacts?" in path:
                return dict(total_count=len(self.artifacts),artifacts=self.artifacts)
            release=path.endswith(str(m.RELEASE_RUN))
            return dict(head_sha=m.SOURCE if release else m.ORIGINAL,path=".github/workflows/release.yml" if release else ".github/workflows/publish-binary-release.yml",head_branch="master",event="push",status="completed",conclusion="success" if release else "failure",run_attempt=2 if release else 1)
        def verify(r=req):
            return m.validate(r,"owner/repo",git,api,lambda _:self.drafts)
        self.assertTrue(verify())
        self.tag=m.SOURCE+"\trefs/tags/"+m.TAG
        self.assertFalse(verify())
        self.tag="b"*40+"\trefs/tags/"+m.TAG
        with self.assertRaises(ValueError):verify()
        self.tag=""
        self.drafts=[dict(tag_name=m.TAG,draft=True)]
        with self.assertRaises(ValueError):verify()
        self.drafts=[]
        self.artifacts[0]["expired"]=True
        with self.assertRaises(ValueError):verify()
        self.artifacts[0]["expired"]=False
        with self.assertRaises(ValueError):verify(req|dict(source_sha="c"*40))
if __name__=="__main__":
    unittest.main()
