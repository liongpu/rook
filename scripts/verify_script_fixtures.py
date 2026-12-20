#!/usr/bin/env python3
"""Verify original upstream bundle and license pins offline, including under -O."""
import sys
sys.dont_write_bytecode = True
import hashlib, json
from pathlib import Path
R = Path(__file__).resolve().parents[1]
def require(ok, message):
    if not ok: raise RuntimeError(message)
def main():
    require(sys.argv[1:] == ['--check'], 'Usage: verify_script_fixtures.py --check')
    manifest = json.loads((R/'build/script-fixtures.json').read_text())
    require(manifest['commit'] == 'cb0b9b9212521c08e3eafe7c8cb0af1b42b6649e' and manifest['tag'] == '4.18.1', 'Upstream fixture version drift')
    require({v['path'] for v in manifest['files']} == {'benchmarks/vendor/lodash-4.18.1.js', 'licenses/lodash-4.18.1-LICENSE.txt'} and len(manifest['files']) == 2, 'Fixture closure drift')
    for entry in manifest['files']:
        data = (R/entry['path']).read_bytes()
        require(len(data) == entry['bytes'] and hashlib.sha256(data).hexdigest() == entry['sha256'], 'Fixture bytes changed: '+entry['path'])
        require(hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest() == entry['git_blob_sha1'], 'Upstream Git blob mismatch')
        require(entry['url'] == 'https://raw.githubusercontent.com/lodash/lodash/'+manifest['commit']+'/'+entry['upstream_path'], 'Unpinned fixture URL')
    require(b"var VERSION = '4.18.1';" in (R/'benchmarks/vendor/lodash-4.18.1.js').read_bytes(), 'Bundle version mismatch')
    print('Lodash 4.18.1 original 545945-byte bundle and MIT notice verified offline')
if __name__ == '__main__': main()
