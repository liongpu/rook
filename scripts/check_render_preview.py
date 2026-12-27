#!/usr/bin/env python3
"""Actual native AI vector export and passive validation, then OS raster for review."""
import datetime,hashlib,json,platform,struct,subprocess,sys
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();svg=ROOT/'reports/latest/preview.svg';png=ROOT/'reports/latest/preview.png';paths=[Path(__file__),ROOT/'examples/render_svg.py',ROOT/'scripts/svg_preview.py',ROOT/'scripts/mcp_client.py',ROOT/'benchmarks/fixtures/layout-preview.html',ROOT/'benchmarks/fixtures/images/checker.png',ROOT/'build/fonts.json',binary,binary.parent/'rook-worker',Path('/usr/bin/sips')];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    p=subprocess.run([sys.executable,str(ROOT/'examples/render_svg.py'),str(binary)],capture_output=True,text=True,timeout=30)
    if p.returncode or p.stdout.strip()!='Hello Rook':raise RuntimeError((p.returncode,p.stdout,p.stderr))
    p=subprocess.run(['/usr/bin/sips','-s','format','png',str(svg),'--out',str(png)],capture_output=True,text=True,timeout=15)
    if p.returncode:raise RuntimeError((p.returncode,p.stdout,p.stderr))
    data=png.read_bytes()
    if data[:8]!=b'\x89PNG\r\n\x1a\n' or struct.unpack('>II',data[16:24])!=(1280,720):raise RuntimeError('Native vector review raster bounds')
    if before!=pins():raise RuntimeError('Render proof input drift')
    artifacts={str(p.relative_to(ROOT)):dict(bytes=p.stat().st_size,sha256=hashlib.sha256(p.read_bytes()).hexdigest()) for p in [svg,png]}
    (ROOT/'reports/latest/render-preview.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned HTTP/native AI click/trusted Rust normal-flow, decoded PNG and real glyph-outline SVG, passive client decode, macOS sips/ImageIO raster for visual review; not native PNG renderer/window/full CSS/pixel parity/performance',input_sha256=before,inputs_unchanged=True,artifacts=artifacts,host=platform.platform(),results=[dict(name='native-AI-action-and-passive-vector-export',correct=True),dict(name='OS-review-raster-1280x720',correct=True)]),indent=2)+'\n');print('Actual AI vector preview and 1280x720 review raster verified')
if __name__=='__main__':main()
