#!/usr/bin/env python3
"""Offline byte/Git-blob identity of complete pinned upstream URL data."""
import hashlib,json
from pathlib import Path
R=Path(__file__).resolve().parents[1]
def main():
    manifest=json.loads((R/'build/url-tests.json').read_text())
    for name,row in manifest['files'].items():
        data=(R/name).read_bytes()
        if len(data)!=row['bytes'] or hashlib.sha256(data).hexdigest()!=row['sha256'] or hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest()!=row['git_blob_sha1']:raise RuntimeError('URL upstream source drift: '+name)
    rows=[x for x in json.loads((R/'benchmarks/vendor/wpt-urltestdata.json').read_text()) if isinstance(x,dict)]
    setters=json.loads((R/'benchmarks/vendor/wpt-setters_tests.json').read_text())
    if len(rows)!=987 or sum(len(v) for k,v in setters.items() if k!='comment')!=284:raise RuntimeError('URL complete case inventory changed')
    if not (R/manifest['license']).is_file():raise RuntimeError('Missing WPT license')
    source=json.loads((R/'build/url-source.json').read_text());patched={'src/parser.rs','src/lib.rs','src/quirks.rs','src/host.rs'}
    if source['crate']!='url' or source['version']!='2.5.9' or source['archive_sha256']!='f00cd2407bb42c0ef17be88d4cf020f5cceffd121665bac9b8b9493a369b3b1a' or set(source['patch_base_files'])!=patched or len(source['files'])!=19:raise RuntimeError('URL source identity/patch closure changed')
    actual={str(p.relative_to(R/source['path'])) for p in (R/source['path']).rglob('*') if p.is_file()}
    if actual!=set(source['files']):raise RuntimeError('Unrecorded vendored URL file')
    for name,row in source['files'].items():
        data=(R/source['path']/name).read_bytes();original=(R/source['patch_base_path']/name).read_bytes() if name in patched else data
        if len(original)!=row['bytes'] or hashlib.sha256(original).hexdigest()!=row['upstream_sha256']:raise RuntimeError('Original URL archive source changed: '+name)
        if row['patched']!=(name in patched) or len(data)!=row['bytes_after'] or hashlib.sha256(data).hexdigest()!=row['sha256']:raise RuntimeError('URL patch bytes changed: '+name)
    print('Pinned complete WPT URL parser987/JS-only3/setters284 and original19/four-patch Rust URL source verified')
if __name__=='__main__':main()
