#!/usr/bin/env python3
"""Local real JVM -> Yog runtime -> native Yog Script smoke (no game world).

Build the supplied compiler and runtime from the same checkout first. A JDK
that compiles all of its loader targets and the real java-api jar are needed.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path(__file__).resolve().parent


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('compiler', 'runtime', 'jdk', 'slf4j'):
        parser.add_argument(f'--{name}', required=True, type=Path)
    parser.add_argument('--platform', required=True, help='Host platform tag, e.g. linux-x86_64')
    args = parser.parse_args()
    compiler, runtime, jdk, slf4j = (getattr(args, name).resolve() for name in ('compiler', 'runtime', 'jdk', 'slf4j'))
    suffix = '.exe' if os.name == 'nt' else ''
    java, javac = (jdk / 'bin' / f'{name}{suffix}' for name in ('java', 'javac'))
    api = ROOT / 'java-api/build/libs/yog-java-api.jar'
    for path in (compiler, runtime, java, javac, slf4j, api):
        if not path.is_file():
            parser.error(f'missing build input: {path}')
    with tempfile.TemporaryDirectory(prefix='yog-native-service-') as tmp:
        tmp = Path(tmp)
        project = tmp / 'mod'
        src = project / 'src'
        src.mkdir(parents=True)
        home = tmp / 'home'
        home.mkdir()
        (home / 'local.toml').write_text(f'[sdk]\nloader={json.dumps(str(ROOT))}\n[java]\n' + ''.join(f'{v}={json.dumps(str(jdk))}\n' for v in (17, 21, 25)), encoding='utf-8')
        (project / 'yog.toml').write_text('[mod]\nid="yog-vlsi"\nname="Isolated native quote test"\nversion="0.1.0"\n[script]\ntarget="jvm"\n[script.files]\n"src/FabricationQuote.ys"="rust"\n[dev]\nyog_api_path=' + json.dumps(str(ROOT / 'rust/crates/yog-api')) + '\n', encoding='utf-8')
        shutil.copyfile(ROOT / 'rust/crates/yog-script-build/tests/fixtures/FabricationQuote.ys', src / 'FabricationQuote.ys')
        shutil.copyfile(FIXTURE / 'Caller.ys', src / 'Caller.ys')
        env = dict(os.environ, YOG_HOME=str(home), YOG_TARGETS=args.platform, JAVA_HOME=str(jdk), PATH=str(jdk / 'bin') + os.pathsep + os.environ.get('PATH', ''))
        env.pop('YOG_PRODUCT_ID', None)
        subprocess.run([compiler, 'build'], cwd=project, env=env, check=True)
        package = project / 'bin/yog-vlsi.yog'
        caller = tmp / 'caller.jar'
        with zipfile.ZipFile(package) as archive:
            caller.write_bytes(archive.read('scripts/1.21.1/yog-vlsi.jar'))
        with zipfile.ZipFile(caller) as archive:
            assert all('FabricationQuote' not in name for name in archive.namelist()), 'native source was also compiled to Java'
        classes = tmp / 'classes'
        classes.mkdir()
        cp = os.pathsep.join(map(str, (classes, api, slf4j, caller)))
        subprocess.run([javac, '-cp', cp, '-d', classes, FIXTURE / 'dev/yog/NativeBridge.java', FIXTURE / 'Probe.java'], check=True)
        subprocess.run([java, '-cp', cp, 'Probe', runtime, project / 'bin'], cwd=tmp, env=env, check=True)


if __name__ == '__main__':
    main()
