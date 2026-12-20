#!/usr/bin/env python3
"""Offline font/data/notice/dependency pin checks. Runtime never downloads fonts."""
import hashlib,json,sys,tomllib
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
def require(ok,why):
    if not ok:raise RuntimeError(why)
def main():
    require(sys.argv[1:]==['--check'],'Usage: verify_fonts.py --check')
    manifest=json.loads((ROOT/'build/fonts.json').read_text());lock=tomllib.loads((ROOT/'Cargo.lock').read_text());deps=json.loads((ROOT/'build/font-dependencies.json').read_text())
    names={'NotoSans-Regular.ttf','NotoSans-Bold.ttf','NotoSans-Italic.ttf','NotoSans-BoldItalic.ttf','NotoSansArabic-Regular.ttf','OFL.txt'}
    require(manifest['revision']=='ffebf8c1ee449e544955a7e813c54f9b73848eac' and manifest['license']=='OFL-1.1' and manifest['unmodified'] is True,'Font source revision/license drift')
    paths=set()
    for f in manifest['files']:
        p=ROOT/f['path'];require(p.parent==ROOT/'crates/rook-font/data' and p.name in names,'Unrecognized font data path');paths.add(p.name);data=p.read_bytes();require(len(data)==f['bytes'] and hashlib.sha256(data).hexdigest()==f['sha256'],'Font/notice bytes drift: '+str(p))
    require(paths==names and {p.name for p in (ROOT/'crates/rook-font/data').iterdir()}==names,'Font data set drift')
    require({p['name'] for p in deps['packages']}=={'rustybuzz','ttf-parser','unicode-bidi','unicode-script','bytemuck','unicode-bidi-mirroring','unicode-ccc','unicode-properties'},'Font dependency set drift')
    for dep in deps['packages']:
        matches=[p for p in lock['package'] if p['name']==dep['name']];require(len(matches)==1,'Ambiguous font dependency')
        for k in ['version','checksum','source']:require(matches[0][k]==dep[k],'Dependency pin drift: '+dep['name'])
        require(dep['notices'],'Missing dependency notice')
        for n in dep['notices']:
            p=ROOT/n['path'];require(p.parent==ROOT/'licenses/fonts' and hashlib.sha256(p.read_bytes()).hexdigest()==n['sha256'],'Dependency notice drift')
    print('5 immutable OFL font faces and 8 font dependency pins/notices verified')
if __name__=='__main__':main()
