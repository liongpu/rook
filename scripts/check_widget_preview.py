#!/usr/bin/env python3
"""Owned HTTP/widget pixels/native point+keys -> actual POST preview."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,subprocess
from pathlib import Path
from png_capture import decode_png
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();paths=[Path(__file__),R/'examples/widget_form.py',R/'scripts/png_capture.py',R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();p=subprocess.run([sys.executable,str(R/'examples/widget_form.py'),str(binary)],capture_output=True,text=True,timeout=30);assert p.returncode==0 and p.stdout.strip()=='Hello Rook',(p.stdout,p.stderr);out=R/'reports/latest/widget-preview.png';data=out.read_bytes();d=decode_png(data,reconstruct=True);assert (d['width'],d['height'])==(320,280);rgba=d['rgba'];pixel=lambda x,y:list(rgba[(y*320+x)*4:(y*320+x)*4+4]);assert pixel(20,76)==[23,105,224,255],pixel(20,76);assert pixel(20,124)==[100,110,122,255],pixel(20,124);assert pins()==before;(R/'reports/latest/widget-preview.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned actual HTTP -> Rust form PNG -> native point focus -> current keyboard editing -> PNG -> Enter -> exact actual POST. Not full theme/caret/selection/platform/paint/security/performance parity.',input_sha256=before,inputs_unchanged=True,artifacts={str(out.relative_to(R)):dict(bytes=len(data),sha256=hashlib.sha256(data).hexdigest())},results=[dict(name='native-widget-point-key-POST-preview',correct=True)]),indent=2)+'\n');print('Native widget pixels and actual keyboard POST preview verified')
if __name__=='__main__':main()
