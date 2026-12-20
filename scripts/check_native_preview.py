#!/usr/bin/env python3
"""Owned full native HTTP/PNG/point activation preview, no SVG or OS raster step."""
import datetime,hashlib,json,subprocess,sys
from pathlib import Path
sys.dont_write_bytecode=True
from png_capture import decode_png
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();paths=[Path(__file__),ROOT/'examples/render_png.py',ROOT/'scripts/png_capture.py',ROOT/'scripts/mcp_client.py',ROOT/'benchmarks/fixtures/layout-preview.html',ROOT/'benchmarks/fixtures/images/checker.png',ROOT/'build/fonts.json',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    p=subprocess.run([sys.executable,str(ROOT/'examples/render_png.py'),str(binary)],capture_output=True,text=True,timeout=30)
    if p.returncode or p.stdout.strip()!='Hello Rook':raise RuntimeError((p.returncode,p.stdout,p.stderr))
    out=ROOT/'reports/latest/native-preview.png';data=out.read_bytes();decoded=decode_png(data,{'width':1280,'height':720},reconstruct=True);rgba=decoded['rgba'];rows=[]
    for name,x,y,expected in [('viewport-background',0,0,[244,247,251,255]),('native-card-background',240,160,[255,255,255,255]),('native-checker-orange',266,218,[240,100,32,255]),('native-button-background',280,460,[23,105,224,255])]:
        at=(y*1280+x)*4;actual=list(rgba[at:at+4]);rows.append(dict(name=name,correct=actual==expected,actual=actual,expected=expected));assert actual==expected,rows[-1]
    for name,rect in [('native-headline-glyph-ink',(240,70,940,102)),('native-post-activation-status-ink',(264,526,430,550))]:
        x0,y0,x1,y1=rect;ink=sum(max(rgba[(y*1280+x)*4:(y*1280+x)*4+3])<150 for y in range(y0,y1) for x in range(x0,x1));rows.append(dict(name=name,correct=ink>100,dark_pixels=ink));assert ink>100,rows[-1]
    assert pins()==before
    artifacts={str(out.relative_to(ROOT)):dict(bytes=len(data),sha256=hashlib.sha256(data).hexdigest())}
    (ROOT/'reports/latest/native-preview.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned HTTP, native immutable PNG chunks, revision-bound native point activation, original Rust scene/paint/glyph contours/RGBA/PNG encode. No SVG or OS raster generation step. Not full CSS paint/hit/desktop/WPT/performance/security parity',input_sha256=before,inputs_unchanged=True,artifacts=artifacts,results=rows),indent=2)+'\n');print('Native Rust PNG pixels, glyph ink and point-activated preview verified')
if __name__=='__main__':main()
