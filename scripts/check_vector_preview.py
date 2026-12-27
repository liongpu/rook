#!/usr/bin/env python3
"""Owned native SVG/layer/point output, actual normalized PNG pixels."""
import datetime,hashlib,json,subprocess,sys
from pathlib import Path
sys.dont_write_bytecode=True
from png_capture import decode_png
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();paths=[Path(__file__),R/'examples/vectors.py',R/'scripts/mcp_client.py',R/'scripts/png_capture.py',R/'benchmarks/fixtures/vector-preview.html',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();p=subprocess.run([sys.executable,str(R/'examples/vectors.py'),str(binary)],capture_output=True,text=True,timeout=30);assert p.returncode==0 and p.stdout.strip()=='Hello Rook',(p.stdout,p.stderr);out=R/'reports/latest/vector-preview.png';data=out.read_bytes();image=decode_png(data,reconstruct=True);assert (image['width'],image['height'])==(480,320);rgba=image['rgba'];pixel=lambda x,y:list(rgba[(y*480+x)*4:(y*480+x)*4+4]);assert pixel(410,200)==[18,98,74,255],pixel(410,200);assert pixel(470,200)==[244,247,251,255];assert pins()==before;(R/'reports/latest/vector-preview.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned actual HTTP -> native SVG/local-use/group-opacity PNG -> native SVG shape point activation -> PNG. Not external SVG/full SVG/CSS/platform/performance parity.',input_sha256=before,inputs_unchanged=True,artifacts={str(out.relative_to(R)):dict(bytes=len(data),sha256=hashlib.sha256(data).hexdigest())},results=[dict(name='native-vector-layer-and-shape-action',correct=True)]),indent=2)+'\n');print('Native SVG paths, group layers, precise shape action and PNG verified')
if __name__=='__main__':main()
