#!/usr/bin/env python3
"""Same pinned TTF bytes in Rust worker and isolated Chrome; geometry, not paint/performance."""
import argparse,datetime,hashlib,json,sys,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
METRICS=['width','actualBoundingBoxLeft','actualBoundingBoxRight','actualBoundingBoxAscent','actualBoundingBoxDescent','fontBoundingBoxAscent','fontBoundingBoxDescent']
# Strict numeric comparison for owned pinned fonts only. Advances/outlines are
# unhinted; first-font hhea is rounded and em baselines use 1/64 CSS px.
TOLERANCE={key:.005 for key in METRICS}
def main():
    parser=argparse.ArgumentParser();parser.add_argument('binary',nargs='?',default='target/release/rook');a=parser.parse_args();binary=Path(a.binary).resolve()
    manifest=json.loads((ROOT/'build/fonts.json').read_text());cases=json.loads((ROOT/'benchmarks/text-metrics.json').read_text());hits=[];rows=[]
    files={Path(f['path']).name:ROOT/f['path'] for f in manifest['files'] if f['path'].endswith('.ttf')}
    paths=[Path(__file__),ROOT/'scripts/chrome_pipe.py',ROOT/'scripts/mcp_client.py',ROOT/'benchmarks/text-metrics.json',ROOT/'build/fonts.json',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework'),*files.values()]
    def pins():return {str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    before=pins()
    for f in manifest['files']:assert hashlib.sha256((ROOT/f['path']).read_bytes()).hexdigest()==f['sha256']
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            path=files.get(self.path.removeprefix('/'))
            if path is None:self.send_error(404);return
            data=path.read_bytes();hits.append(dict(path=self.path,sha256=hashlib.sha256(data).hexdigest(),bytes=len(data)));self.send_response(200);self.send_header('Access-Control-Allow-Origin','*');self.send_header('Content-Type','font/ttf');self.send_header('Cache-Control','no-store');self.send_header('Content-Length',str(len(data)));self.end_headers();self.wfile.write(data)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
    client=McpClient([str(binary),'mcp']);chrome=ChromePipe();context=None
    def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
    try:
        client.initialize();sid=tool('session_create')['session'];tool('load',session=sid,html='<canvas id=c></canvas>',url='https://rook.invalid/')
        session,context=chrome.create('<canvas id=c></canvas>');font_specs=[]
        for name in files:
            family='Noto Sans Arabic' if 'Arabic' in name else 'Noto Sans'
            font_specs.append(dict(family=family,url=origin+'/'+name,weight='700' if 'Bold' in name else '400',style='italic' if 'Italic' in name else 'normal'))
        loaded=chrome.evaluate(session,'(async()=>{const specs='+json.dumps(font_specs)+';for(const s of specs){const f=new FontFace(s.family,`url(${s.url})`,{weight:s.weight,style:s.style});await f.load();document.fonts.add(f);}await document.fonts.ready;return [...document.fonts].map(f=>[f.family,f.weight,f.style,f.status]);})()');assert len(loaded)==5 and all(v[-1]=='loaded' for v in loaded),loaded
        for case in cases:
            source='JSON.stringify((()=>{const c=document.getElementById("c"),x=c.getContext("2d");x.reset();c.style.direction='+json.dumps(case.get('inherited_direction','ltr'))+';x.font='+json.dumps(case['font'])+';x.fontKerning='+json.dumps(case.get('kerning','normal'))+';x.direction='+json.dumps(case.get('direction','ltr'))+';x.textAlign='+json.dumps(case.get('align','left'))+';x.textBaseline='+json.dumps(case.get('baseline','alphabetic'))+';const m=x.measureText('+json.dumps(case['text'])+');return {font:x.font,metrics:Object.fromEntries('+json.dumps(METRICS)+'.map(k=>[k,m[k]]))};})())'
            rook=json.loads(tool('evaluate',session=sid,source=source)['page']['result']);reference=json.loads(chrome.evaluate(session,source));errors={k:abs(rook['metrics'][k]-reference['metrics'][k]) for k in METRICS};ok=rook['font']==reference['font'] and all(errors[k]<=TOLERANCE[k] for k in METRICS)
            row=dict(name=case['name'],correct=ok,rook=rook,chrome=reference,absolute_error_px=errors);rows.append(row)
            if not ok:print(json.dumps({"name":case["name"],"errors":errors,"rook":rook,"chrome":reference}),flush=True)
        assert len(hits)==5 and {h['sha256'] for h in hits}=={f['sha256'] for f in manifest['files'] if f['path'].endswith('.ttf')},hits
        tool('session_close',session=sid)
    finally:
        client.close()
        try:
            if context:chrome.call("Target.disposeBrowserContext",{"browserContextId":context})
        finally:
            chrome.close();server.shutdown();server.server_close();thread.join()
    assert before==pins()
    report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned same pinned font bytes, native shaping and measurement-only canvas; not pixel/layout/full fonts/bidi conformance/performance',input_sha256=before,inputs_unchanged=True,font_sources_sha256={f['path']:f['sha256'] for f in manifest['files']},chrome_loaded_fonts=loaded,actual_http_font_responses=hits,tolerance_css_px=TOLERANCE,ink_scope='unhinted Rust outline bounds/advances and rounded first-font hhea metrics compared to Chrome platform font backend, <=0.005px each metric; no pixel equivalence claim',results=rows)
    (ROOT/'reports/latest/text-metrics-correctness.json').write_text(json.dumps(report,indent=2)+'\n');print(dict(cases=len(rows),correct=sum(r['correct'] for r in rows)));assert all(r['correct'] for r in rows)
if __name__=='__main__':main()
