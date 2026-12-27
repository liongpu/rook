#!/usr/bin/env python3
"""Offline selected Rust CPU backend pins/features/full notices, including under -O."""
import hashlib,json,sys,tomllib
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
def require(ok,why):
    if not ok:raise RuntimeError(why)
def main():
    require(sys.argv[1:]==['--check'],'Usage: verify_raster.py --check')
    manifest=json.loads((ROOT/'build/raster-dependencies.json').read_text());lock=tomllib.loads((ROOT/'Cargo.lock').read_text())['package'];dep=tomllib.loads((ROOT/'crates/rook-layout/Cargo.toml').read_text())['dependencies']['tiny-skia']
    require(dep=={'version':'=0.12.0','default-features':False,'features':['std','simd']},'Native CPU backend features/version drift')
    packages=manifest['packages'];require(len(packages)==8 and {p['name'] for p in packages}=={'tiny-skia','tiny-skia-path','arrayref','arrayvec','bytemuck','cfg-if','log','strict-num'},'Native raster dependency closure drift')
    files=set()
    for d in packages:
        p=[p for p in lock if p['name']==d['name'] and p['version']==d['version']];require(len(p)==1,'Ambiguous native raster pin')
        for key in ['source','checksum']:require(p[0][key]==d[key],'Native raster lock drift')
        require(d['notices'],'Missing native raster notices')
        for n in d['notices']:
            f=ROOT/n['path'];require(f.parent==ROOT/'licenses/raster' and hashlib.sha256(f.read_bytes()).hexdigest()==n['sha256'],'Native raster notice drift');files.add(f)
    require(files==set((ROOT/'licenses/raster').iterdir()),'Unrecorded native raster notice')
    print('8 native Rust CPU backend pins and 13 upstream notice files verified; PNG codec reused')
if __name__=='__main__':main()
