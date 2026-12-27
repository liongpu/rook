#!/usr/bin/env python3
"""Offline pin/notice verification for native layout dependencies."""
import hashlib,json,sys,tomllib
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
def require(ok,why):
    if not ok:raise RuntimeError(why)
def main():
    require(sys.argv[1:]==['--check'],'Usage: verify_layout.py --check')
    packages=json.loads((ROOT/'build/layout-dependencies.json').read_text())['packages'];lock=tomllib.loads((ROOT/'Cargo.lock').read_text())['package']
    require({p['name'] for p in packages}=={'unicode-linebreak','unicode-segmentation','icu_casemap','icu_casemap_data','icu_locale_core','writeable','base64','flate2','crc32fast','cfg-if','miniz_oxide','adler2','simd-adler32'},'Layout dependency set drift')
    for d in packages:
        if d['name']=='unicode-linebreak':require(d['version']=='0.1.5','Line breaker version drift')
        p=[x for x in lock if x['name']==d['name'] and x['version']==d['version']];require(len(p)==1,'Ambiguous layout dependency')
        for k in ['source','version','checksum']:require(p[0][k]==d[k],'Layout dependency drift')
        require(d['notices'],'Missing layout notices')
        for n in d['notices']:
            f=ROOT/n['path'];require((f.parent==ROOT/'licenses/layout' or (d['name']=='unicode-segmentation' and f==ROOT/'licenses/unicode-segmentation-1.13.3-MIT.txt')) and hashlib.sha256(f.read_bytes()).hexdigest()==n['sha256'],'Layout notice drift')
    print('Pinned Unicode text and SVG codec dependencies/notices verified')
if __name__=='__main__':main()
