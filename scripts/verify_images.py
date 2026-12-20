#!/usr/bin/env python3
"""Offline explicit image format/dependency/notice/fixture pins, also active under -O."""
import hashlib,json,sys,tomllib
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
def require(ok,why):
    if not ok:raise RuntimeError(why)
def main():
    require(sys.argv[1:]==['--check'],'Usage: verify_images.py --check')
    manifest=json.loads((ROOT/'build/image-dependencies.json').read_text());lock=tomllib.loads((ROOT/'Cargo.lock').read_text())['package'];dep=tomllib.loads((ROOT/'crates/rook-image/Cargo.toml').read_text())['dependencies']['image']
    require(dep=={'version':'=0.25.10','default-features':False,'features':['png','jpeg','gif','webp']},'Image feature/version drift')
    expected={'adler2','autocfg','bitflags','bytemuck','byteorder-lite','cfg-if','color_quant','crc32fast','fdeflate','flate2','gif','image','image-webp','miniz_oxide','moxcms','num-traits','png','pxfm','quick-error','simd-adler32','weezl','zune-core','zune-jpeg'}
    require({p['name'] for p in manifest['packages']}==expected and len(manifest['packages'])==24,'Image dependency closure drift')
    notices=set()
    for d in manifest['packages']:
        found=[p for p in lock if p['name']==d['name'] and p['version']==d['version']];require(len(found)==1,'Ambiguous image pin')
        for k in ['source','checksum']:require(found[0][k]==d[k],'Image lock drift')
        require(d['notices'],'Missing image notices')
        for n in d['notices']:
            p=ROOT/n['path'];require(p.parent==ROOT/'licenses/images' and hashlib.sha256(p.read_bytes()).hexdigest()==n['sha256'],'Image notice drift');notices.add(p)
    require(notices==set((ROOT/'licenses/images').iterdir()),'Unrecorded image notice')
    files=manifest['original_synthetic_fixtures'];require(len(files)==10,'Image fixture count drift')
    for f in files:require(hashlib.sha256((ROOT/f['path']).read_bytes()).hexdigest()==f['sha256'],'Image fixture drift')
    print('24 selected image dependency pins, upstream notices and 10 original raster fixtures verified')
if __name__=='__main__':main()
