#!/usr/bin/env python3
"""Replay pinned entity generator/tamper gates on isolated copies, including -O."""
import datetime,hashlib,json,shutil,subprocess,sys,tempfile
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
def main():
    paths=['scripts/generate_entities.py','build/html-entities.json','crates/rook-dom/data/entities.json','crates/rook-dom/src/entities_table.rs','scripts/build.sh',str(Path(__file__).relative_to(ROOT))];pins=lambda:{p:hashlib.sha256((ROOT/p).read_bytes()).hexdigest() for p in paths};before=pins();rows=[]
    with tempfile.TemporaryDirectory(prefix='entity-build-',dir=ROOT/'target') as d:
        temp=Path(d)
        for p in paths:
            dest=temp/p;dest.parent.mkdir(parents=True,exist_ok=True);shutil.copy2(ROOT/p,dest)
        source=temp/'crates/rook-dom/data/entities.json';table=temp/'crates/rook-dom/src/entities_table.rs';raw=source.read_bytes()
        for name,expected in [('valid','2231 pinned character references verified'),('source-tamper','Entity source pin mismatch'),('table-tamper','Generated entity table differs')]:
            source.write_bytes(b'['+raw[1:] if name=='source-tamper' else raw);table.write_bytes((ROOT/'crates/rook-dom/src/entities_table.rs').read_bytes()+(b'\n' if name=='table-tamper' else b''))
            p=subprocess.run([sys.executable,'-O',str(temp/'scripts/generate_entities.py'),'--check'],capture_output=True,text=True);ok=p.returncode==(0 if name=='valid' else 1) and expected in p.stdout+p.stderr
            if not ok:raise RuntimeError((name,p.returncode,p.stdout,p.stderr))
            rows.append(dict(name=name,returncode=p.returncode,stdout=p.stdout,stderr=p.stderr,correct=ok))
    if pins()!=before or 'python3 scripts/generate_entities.py --check' not in (ROOT/'scripts/build.sh').read_text():raise RuntimeError('Entity gate/source drift')
    (ROOT/'reports/latest/entities-build.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='fresh isolated Python -O source/table tamper checks and current build-wrapper gate',input_sha256=before,inputs_unchanged=True,results=rows),indent=2)+'\n');print('3 isolated entity generator/tamper checks passed')
if __name__=='__main__':main()
