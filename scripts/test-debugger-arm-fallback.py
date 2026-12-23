import importlib.util
import pathlib
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("fallback", pathlib.Path(__file__).with_name("verify-debugger-arm-fallback.py"))
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)

class Fallback(unittest.TestCase):
    def test_exact_and_reject_failures(self):
        parent="a"*40
        request=dict(source_sha=m.SOURCE, expected_sha=parent, version="0.7.0-beta.8",run_id=51362144299,arm_equivalence=m.EVIDENCE)
        def read(*a):
            return {("rev-parse",parent+"^"):m.CRATES,("diff","--name-only",m.CRATES,parent):"\n".join(m.FILES),("rev-parse",m.CRATES+"^"):m.SOURCE,("diff","--name-only",m.SOURCE,m.CRATES):"rust/release-request.json"}[a]
        def api(path):
            if "/jobs?" in path:
                prior=str(m.PRIOR_RUN) in path
                rows=[dict(name=j,status="completed",conclusion="success",steps=[dict(name="Test (macOS, as root)",conclusion="success")]) for j in m.JOBS]
                if not prior:
                    arm=next(j for j in rows if j["name"]==m.ARM)
                    arm.update(conclusion=self.arm,steps=self.steps)
                return dict(jobs=rows,total_count=len(rows))
            if path.endswith("51362144299"):
                return dict(head_sha=m.SOURCE,path=".github/workflows/release.yml",event="push",head_branch="master",status="completed",conclusion="success",run_attempt=2)
            return dict(head_sha=m.SOURCE,path=".github/workflows/debugger.yml",event="push",head_branch="master",status="completed",conclusion="failure",run_attempt=3)
        self.arm,self.steps="cancelled",[]
        with patch.object(m,"compare_inputs") as cmp:
            m.verify(request,"owner/repo",read,api,lambda *a:None)
            cmp.assert_called_once()
            for arm,steps in [("failure",[]),("cancelled",[{}]),("success",[])]:
                self.arm,self.steps=arm,steps
                with self.assertRaises(ValueError):
                    m.verify(request,"owner/repo",read,api,lambda *a:None)
        with self.assertRaises(ValueError):
            m.verify(request|{"version":"0.7.0-beta.9"},"owner/repo",read,api,lambda *a:None)
    def test_closure(self):
        lock='''[[package]]
name="yog-debugger"
version="1"
dependencies=["a"]
[[package]]
name="yog-symbols"
version="1"
[[package]]
name="a"
version="1"
[[package]]
name="unrelated"
version="1"
'''
        self.assertEqual([p["name"] for p in m.closure(lock)],["a","yog-debugger","yog-symbols"])
        with self.assertRaises(ValueError):
            m.closure(lock.replace('dependencies=["a"]','dependencies=["missing"]'))
if __name__=="__main__":
    unittest.main()
