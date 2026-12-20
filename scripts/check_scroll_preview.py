#!/usr/bin/env python3
"""Native scrolled action artifact, actual pixels, no SVG/system renderer."""
import datetime,hashlib,json,subprocess,sys
from pathlib import Path
sys.dont_write_bytecode=True
from png_capture import decode_png
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();paths=[Path(__file__),R/'examples/scroll.py',R/'scripts/png_capture.py',R/'scripts/mcp_client.py',R/'benchmarks/fixtures/scroll-preview.html',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();p=subprocess.run([sys.executable,str(R/'examples/scroll.py'),str(binary)],capture_output=True,text=True,timeout=30);assert p.returncode==0 and p.stdout.strip()=='Hello Rook',(p.stdout,p.stderr);out=R/'reports/latest/scroll-preview.png';data=out.read_bytes();image=decode_png(data,reconstruct=True);assert (image['width'],image['height'])==(640,360);rgba=image['rgba'];pixel=lambda x,y:list(rgba[(y*640+x)*4:(y*640+x)*4+4]);assert pixel(400,100)==[23,105,224,255];assert pixel(620,100)==[244,247,251,255];assert sum(rgba[i]<40 and 70<rgba[i+1]<130 and rgba[i+2]<100 for i in range(220*640*4,280*640*4,4))>100;assert pins()==before;report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned actual HTTP -> native root scroll280/nested scroll100 -> PNG -> native point activation -> PNG with status ink. Not full platform/CSS/site/paint/performance parity.',input_sha256=before,inputs_unchanged=True,artifacts={str(out.relative_to(R)):dict(bytes=len(data),sha256=hashlib.sha256(data).hexdigest())},results=[dict(name='native-scrolled-point-action-and-RGBA',correct=True)]);(R/'reports/latest/scroll-preview.json').write_text(json.dumps(report,indent=2)+'\n');print('Native root/nested scroll, clipped PNG and point action verified')
if __name__=='__main__':main()
