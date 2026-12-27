#!/usr/bin/env python3
"""Offline codec, feature, notice and independent WHATWG label pins, including -O."""
import sys
sys.dont_write_bytecode=True
import hashlib,json,tomllib
from pathlib import Path
R=Path(__file__).resolve().parents[1]
def require(ok,message):
    if not ok:raise RuntimeError(message)
def main():
    require(sys.argv[1:]==['--check'],'Usage: verify_encoding.py --check')
    m=json.loads((R/'build/encoding-dependencies.json').read_text());lock=tomllib.loads((R/'Cargo.lock').read_text())['package'];notices=set()
    for crate in ['rook-net','rook-runtime']:
        dep=tomllib.loads((R/'crates'/crate/'Cargo.toml').read_text())['dependencies']['encoding_rs']
        require(dep=={'version':'=0.8.44','default-features':False,'features':['alloc']},'Codec feature/version drift')
    require({p['name'] for p in m['packages']}=={'encoding_rs','cfg-if','core_detect','multiversion_no_op','rustversion','scopeguard','simdutf8'} and len(m['packages'])==7,'Codec closure drift')
    for p in m['packages']:
        found=[x for x in lock if x['name']==p['name'] and x['version']==p['version']];require(len(found)==1,'Ambiguous codec dependency')
        for k in ['source','checksum']:require(found[0][k]==p[k],'Codec lock drift')
        require(p['notices'],'Codec notice missing')
        for n in p['notices']:
            path=R/n['path'];require(path.parent==R/'licenses/encoding' and hashlib.sha256(path.read_bytes()).hexdigest()==n['sha256'],'Codec notice drift');notices.add(path)
    w=m['whatwg_labels'];path=R/w['path'];require(path.stat().st_size==w['bytes'] and hashlib.sha256(path.read_bytes()).hexdigest()==w['sha256'],'WHATWG labels drift')
    groups=json.loads(path.read_bytes());require(sum(len(g['encodings']) for g in groups)==w['encodings']==40 and sum(len(e['labels']) for g in groups for e in g['encodings'])==w['labels']==228,'WHATWG label count drift')
    n=w['license'];path=R/n['path'];require(hashlib.sha256(path.read_bytes()).hexdigest()==n['sha256'],'WHATWG notice drift');notices.add(path)
    require(notices==set((R/'licenses/encoding').iterdir()),'Unrecorded codec notice')
    print('7 pinned codec dependency records/notices and 40 encodings / 228 independent WHATWG labels verified')
if __name__=='__main__':main()
