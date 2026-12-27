#!/usr/bin/env python3
"""Install the digest-pinned upstream comparison binary inside generated target/."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tarfile
import sys

root=Path(__file__).resolve().parents[1]
manifest=json.loads((root/'benchmarks/obscura-artifact.json').read_text())
directory=root/'target/obscura-baseline';directory.mkdir(parents=True,exist_ok=True)
archive=directory/'archive.tar.gz'
def valid():
    if not archive.is_file() or archive.stat().st_size!=manifest['bytes']:return False
    with archive.open('rb') as file:return hashlib.file_digest(file,'sha256').hexdigest()==manifest['sha256']
if not valid():
    subprocess.run(['curl','--fail','--location','--silent','--show-error','--retry','2','--max-time','120','--output',str(archive),manifest['url']],check=True,timeout=150)
    if not valid():
        archive.unlink(missing_ok=True);raise SystemExit('Obscura digest/size mismatch.')
with tarfile.open(archive) as source:
    for member in source.getmembers():
        name=Path(member.name).name
        if not member.isfile() or name not in ['obscura','obscura-worker']:continue
        if member.size>256*1024*1024:raise SystemExit('Unexpected baseline executable size.')
        with source.extractfile(member) as incoming,(directory/name).open('wb') as output:shutil.copyfileobj(incoming,output)
        (directory/name).chmod(0o755)
print(directory/'obscura')
print('Verified Obscura v0.2.9 no-render baseline',file=sys.stderr)
