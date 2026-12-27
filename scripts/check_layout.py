#!/usr/bin/env python3
"""Owned native normal-flow geometry against same-font isolated Chrome; not pixels or full layout."""
import argparse,datetime,hashlib,json,sys,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
def main():
    parser=argparse.ArgumentParser();parser.add_argument('binary',nargs='?',default='target/release/rook');a=parser.parse_args();binary=Path(a.binary).resolve()
    manifest=json.loads((ROOT/'build/fonts.json').read_text());cases=json.loads((ROOT/'benchmarks/layout.json').read_text());hits=[];rows=[]
    files={Path(f['path']).name:ROOT/f['path'] for f in manifest['files'] if f['path'].endswith('.ttf')}
    paths=[Path(__file__),ROOT/'scripts/chrome_pipe.py',ROOT/'scripts/mcp_client.py',ROOT/'benchmarks/layout.json',ROOT/'build/fonts.json',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework'),*files.values()]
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
        session,context=chrome.create('<canvas id=c></canvas>');chrome.call('Emulation.setDeviceMetricsOverride',{'width':1280,'height':720,'deviceScaleFactor':1,'mobile':False},session);font_specs=[]
        for name in files:
            family='Noto Sans Arabic' if 'Arabic' in name else 'Noto Sans'
            font_specs.append(dict(family=family,url=origin+'/'+name,weight='700' if 'Bold' in name else '400',style='italic' if 'Italic' in name else 'normal'))
        loaded=chrome.evaluate(session,'(async()=>{const specs='+json.dumps(font_specs)+';for(const s of specs){const f=new FontFace(s.family,`url(${s.url})`,{weight:s.weight,style:s.style});await f.load();document.fonts.add(f);}await document.fonts.ready;return [...document.fonts].map(f=>[f.family,f.weight,f.style,f.status]);})()');assert len(loaded)==5 and all(v[-1]=='loaded' for v in loaded),loaded
        def compare(a,b,path=''):
            if isinstance(a,(int,float)) and isinstance(b,(int,float)):
                return [] if abs(a-b)<=0.032 else [(path,a,b,abs(a-b))]
            if type(a)!=type(b):return [(path,a,b,'type')]
            if isinstance(a,list):
                if len(a)!=len(b):return [(path,len(a),len(b),'length')]
                return [e for i,(x,y) in enumerate(zip(a,b)) for e in compare(x,y,path+'/'+str(i))]
            if isinstance(a,dict):
                if set(a)!=set(b):return [(path,sorted(a),sorted(b),'keys')]
                return [e for k in a for e in compare(a[k],b[k],path+'/'+k)]
            return [] if a==b else [(path,a,b,'value')]
        base='<style>html{font:16px/20px "Noto Sans","Noto Sans Arabic"}body{margin:0}p{margin:0}</style>'
        for case in cases:
            html=base+case['html'];tool('load',session=sid,html=html,url='https://rook.invalid/')
            chrome.evaluate(session,'(async()=>{document.body.innerHTML='+json.dumps(html)+';await document.fonts.ready;return true;})()')
            source='JSON.stringify((()=>{'+case['source']+'})())'
            rook=json.loads(tool('evaluate',session=sid,source=source)['page']['result']);reference=json.loads(chrome.evaluate(session,source));errors=(compare(rook,case['expected_by_engine']['rook'])+compare(reference,case['expected_by_engine']['chrome'])) if case.get('expected_by_engine') else compare(rook,reference);ok=not errors
            row=dict(name=case['name'],correct=ok,shared_expectation=not bool(case.get('expected_by_engine')),reference_note=case.get('reference_note'),rook=rook,chrome=reference,errors=errors);rows.append(row)
            if not ok:print(json.dumps({'name':case['name'],'errors':errors}),flush=True)
        assert len(hits)==5 and {h['sha256'] for h in hits}=={f['sha256'] for f in manifest['files'] if f['path'].endswith('.ttf')},hits
        tool('session_close',session=sid)
    finally:
        client.close()
        try:
            if context:chrome.call("Target.disposeBrowserContext",{"browserContextId":context})
        finally:
            chrome.close();server.shutdown();server.server_close();thread.join()
    assert before==pins()
    report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned native normal-flow block/inline geometry, same pinned fonts; not pixel/render/full CSS layout/WPT/performance parity',input_sha256=before,inputs_unchanged=True,chrome_loaded_fonts=loaded,actual_http_font_responses=hits,tolerance_css_px=.032,results=rows)
    (ROOT/'reports/latest/layout-correctness.json').write_text(json.dumps(report,indent=2)+'\n');print(dict(cases=len(rows),correct=sum(r['correct'] for r in rows)));assert all(r['correct'] for r in rows)

if __name__=='__main__':main()
