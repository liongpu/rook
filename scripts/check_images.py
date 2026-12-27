#!/usr/bin/env python3
"""Owned real HTTP raster/DOM/replaced layout vs isolated Chrome, no WPT/pixel parity claim."""
import datetime,hashlib,json,sys,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();fixtures=ROOT/'benchmarks/fixtures/images';rows=[];hits=[]
    paths=[Path(__file__),ROOT/'scripts/chrome_pipe.py',ROOT/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework'),*sorted(fixtures.iterdir())]
    pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*a):pass
        def do_GET(self):
            name=self.path.split('?',1)[0].removeprefix('/');f=fixtures/name
            if not f.is_file():self.send_error(404);return
            data=f.read_bytes();hits.append(dict(path=self.path,bytes=len(data),sha256=hashlib.sha256(data).hexdigest()));self.send_response(200);self.send_header('Content-Type',{'png':'image/png','jpg':'image/jpeg','gif':'image/gif','webp':'image/webp'}[f.suffix[1:]]);self.send_header('Cache-Control','no-store');self.send_header('Access-Control-Allow-Origin','*');self.send_header('Content-Length',str(len(data)));self.end_headers();self.wfile.write(data)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);chrome=ChromePipe();context=None
    def tool(name,**kw):return json.loads(client.tool('rook_'+name,kw))
    def check(name,a,b):
        def same(a,b):
            if type(a) in [int,float] and type(b) in [int,float]:return abs(a-b)<=.032
            if isinstance(a,list) and isinstance(b,list):return len(a)==len(b) and all(same(x,y) for x,y in zip(a,b))
            if isinstance(a,dict) and isinstance(b,dict):return set(a)==set(b) and all(same(a[k],b[k]) for k in a)
            return type(a)==type(b) and a==b
        ok=same(a,b);rows.append(dict(name=name,correct=ok,rook=a,chrome=b));print(name,ok,flush=True)
    try:
        client.initialize();sid=tool('session_create')['session'];session,context=chrome.create('<p>Owned</p>');chrome.call('Emulation.setDeviceMetricsOverride',{'width':1280,'height':720,'deviceScaleFactor':1,'mobile':False},session)
        base='<base href="'+origin+'/"><style>html{font-size:16px;line-height:20px}body{margin:0;font-size:0;line-height:0}img{vertical-align:top}</style>'
        def case(name,html,code):
            html=base+html;tool('load',session=sid,html=html,url=origin+'/index.html')
            chrome.evaluate(session,'(async()=>{document.body.innerHTML='+json.dumps(html)+';await Promise.all([...document.querySelectorAll("img")].map(i=>i.decode().catch(()=>{})));return true;})()')
            expr='JSON.stringify((()=>{'+code+'})())';r=json.loads(tool('evaluate',session=sid,source=expr)['page']['result']);c=json.loads(chrome.evaluate(session,expr));check(name,r,c)
        geometry='return [...document.querySelectorAll("[id]")].map(i=>{const r=i.getBoundingClientRect();return [i.id,r.x,r.y,r.width,r.height,...(i.localName==="img"?[i.width,i.height,i.naturalWidth,i.naturalHeight,i.complete]:[])]})'
        for ext in ['png','jpg','gif','webp']:case('HTTP-'+ext+'-native-pixels-and-intrinsic-size','<img id=x src="checker.'+ext+'">',geometry)
        for name,attr in [('width-hint','width=80'),('height-hint','height=48'),('both-hints','width=100 height=30'),('CSS-overrides-hints','width=80 height=48 style="width:50px;height:auto"'),('width-auto-ratio','style="width:100px"'),('height-auto-ratio','style="height:60px"'),('both-CSS','style="width:90px;height:30px"'),('max-width','style="max-width:20px"'),('max-height','style="max-height:12px"'),('min-width','style="min-width:80px"'),('conflicting-ratio-constraints','style="min-width:80px;max-height:12px"'),('width-zero','style="width:0"'),('padding-content-width','style="padding:4px;width:80px"'),('padding-border-box','style="padding:4px;box-sizing:border-box;width:80px"'),('block-auto-margins','style="display:block;margin:auto;width:80px"'),('inline-baselines','style="vertical-align:baseline"')]:case(name,'<div id=p style="width:200px"><img id=x src=checker.png '+attr+'></div>',geometry)
        case('percentage-replaced-size','<div id=p style="width:200px;height:100px"><img id=x src=checker.png style="width:50%;height:50%"></div>',geometry)
        case('inline-wrap-two-rasters','<div id=p style="width:60px"><img id=x src=checker.png><img id=y src=portrait.png></div>',geometry)
        for name,style,img in [('row-natural','width:200px',''),('column-natural','flex-direction:column;width:100px;height:120px','style="align-self:flex-start"'),('row-grow','width:200px','style="flex:1;min-width:0"'),('row-shrink','width:50px','style="min-width:0"'),('row-no-stretch','width:200px;height:80px;align-items:center',''),('column-grow','flex-direction:column;width:100px;height:120px;align-items:flex-start','style="flex:1;min-height:0"')]:case('flex-image-'+name,'<div id=p style="display:flex;'+style+'"><img id=x src=checker.png '+img+'><img id=y src=portrait.png '+img+'></div>',geometry)
        for name,style,img in [('column-auto-minimum','flex-direction:column;width:100px;height:120px',''),('row-definite-cross','width:80px;height:30px','style="height:30px"'),('row-auto-minimum','width:30px',''),('column-definite-width','flex-direction:column;width:100px;height:120px','style="width:60px"')]:case('flex-image-'+name,'<div id=p style="display:flex;'+style+'"><img id=x src=checker.png '+img+'><img id=y src=portrait.png '+img+'></div>',geometry)
        case('inline-block-image-intrinsic-width','<span id=p style="display:inline-block"><img id=x src=checker.png></span>',geometry)
        case('block-image-percent-max-width','<div id=p style="width:20px"><img id=x src=checker.png style="display:block;max-width:100%"></div>',geometry)
        case('image-native-brand-reflections','<img id=x src=checker.png alt="Owned">','const i=document.getElementById("x");return [i instanceof HTMLImageElement,i instanceof HTMLElement,Object.prototype.toString.call(i),i.alt,i.src.endsWith("/checker.png"),i.currentSrc.endsWith("/checker.png"),i.crossOrigin]')
        case('detached-and-hidden-dimension-hints','<img id=x src=checker.png width=70 height=30>','const i=document.getElementById("x");i.remove();const a=[i.width,i.height,i.naturalWidth,i.naturalHeight];document.body.append(i);i.style.display="none";return [a,[i.width,i.height,i.naturalWidth,i.naturalHeight]]')
        # Async decode/lifecycle uses source scripts in both engines, rather than evaluate's return coercion.
        html=base+'<script>globalThis.trace=[];const im=new Image();im.onload=()=>trace.push("load");im.src="checker.png";im.decode().then(()=>trace.push("decoded"));window.addEventListener("load",()=>trace.push("window"));</script>'
        tool('load',session=sid,html=html,url=origin+'/');r=json.loads(tool('evaluate',session=sid,source='JSON.stringify([im.complete,im.naturalWidth,trace.includes("load"),trace.includes("decoded"),trace.includes("window")])')['page']['result'])
        frame=chrome.call('Page.getFrameTree',session=session)['frameTree']['frame']['id'];chrome.call('Page.setDocumentContent',{'frameId':frame,'html':'<!doctype html>'+html},session)
        c=chrome.evaluate(session,'(async()=>{await im.decode();await new Promise((resolve,reject)=>{let n=0;const poll=()=>{if(trace.includes("load")&&trace.includes("decoded")&&trace.includes("window"))resolve();else if(++n>100)reject(new Error("Image lifecycle deadline"));else setTimeout(poll,10)};poll()});return [im.complete,im.naturalWidth,trace.includes("load"),trace.includes("decoded"),trace.includes("window")]})()');check('detached-new-Image-load-decode-and-window-load',r,c)
        tool('session_close',session=sid)
    finally:
        client.close()
        try:
            if context:chrome.call('Target.disposeBrowserContext',{'browserContextId':context})
        finally:chrome.close();server.shutdown();server.server_close();thread.join()
    assert pins()==before
    report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned HTTP PNG/JPEG/GIF/WebP, native Image/DOM and replaced block/inline/flex geometry vs Chrome; no full image/layout/WPT/pixel/performance/security parity',input_sha256=before,inputs_unchanged=True,chrome=chrome.version,chrome_returncode=chrome.proc.returncode,actual_http_image_responses=hits,tolerance_css_px=.032,results=rows)
    (ROOT/'reports/latest/image-correctness.json').write_text(json.dumps(report,indent=2)+'\n');print(dict(checks=len(rows),correct=sum(r['correct'] for r in rows)));assert chrome.proc.returncode==0 and all(r['correct'] for r in rows)
if __name__=='__main__':main()
