#!/usr/bin/env python3
"""Actual native PNG/chunk/frame/point authority and bounded recovery probes."""
import datetime,functools,hashlib,json,sys,threading
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
from mcp_client import McpClient
from png_capture import capture_png,decode_png
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();rows=[];hits=[];paths=[Path(__file__),ROOT/'scripts/mcp_client.py',ROOT/'scripts/png_capture.py',binary,binary.parent/'rook-worker',*sorted((ROOT/'benchmarks/fixtures/images').iterdir())];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    class Handler(SimpleHTTPRequestHandler):
        def log_message(self,*a):pass
        def do_GET(self):hits.append(self.path);super().do_GET()
    server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(ROOT/'benchmarks/fixtures')));thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
    def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
    def check(name,ok,actual=None):rows.append(dict(name=name,correct=bool(ok),actual=actual));print(name,bool(ok),flush=True);assert ok,rows[-1]
    base='<style>body{margin:0;font:16px/20px "Noto Sans"}#box{width:100px;height:40px;background-color:rgb(255,64,0)}</style><div id=box onclick="document.getElementById(\'out\').textContent=\'Clicked\'">Rook</div><p id=out>Ready</p>'
    def load(html=base,session=None):return tool('load',session=session or sid,html=html,url=origin+'/')
    def evaluate(source):return tool('evaluate',session=sid,source=source)['page']['result']
    def fail(name,n,expected='',**kw):
        error=''
        try:tool(n,**kw)
        except Exception as e:error=str(e)
        check(name,bool(error) and expected in error,error)
    try:
        negotiated=client.initialize();schemas={t['name']:t['inputSchema'] for t in negotiated['tools']};check('native-PNG-tools-and-point-schema',{'session','frame','x','y'}<=set(schemas['rook_click_at']['required']) and schemas['rook_read_png']['properties']['length']['maximum']==32768)
        sid=tool('session_create')['session'];load();tool('set_viewport',session=sid,width=320,height=240)
        meta,png=capture_png(tool,sid);pixels=decode_png(png,meta,reconstruct=True);check('actual-native-RGBA8-and-colored-box',list(pixels['rgba'][:4])==[255,64,0,255] and pixels['width']==320)
        first=meta['frame'];piece=tool('read_png',session=sid,frame=first,offset=0,length=1);check('single-byte-chunk-keeps-frame-metadata',json.loads(piece['page']['result'])['bytes']==1)
        for name,kw in [('zero-length',dict(offset=0,length=0)),('oversized-chunk',dict(offset=0,length=32769)),('out-of-bounds',dict(offset=meta['bytes'],length=1)),('negative-offset',dict(offset=-1,length=1))]:fail(name,'read_png',session=sid,frame=first,**kw)
        fail('frame-handle-is-not-a-file-path','read_png','foreign',session=sid,frame='file:///private/owned',offset=0,length=1)
        fail('unknown-output-path-grants-no-file-authority','read_png','unknown field',session=sid,frame=first,offset=0,length=1,path='/tmp/rook-owned-denied.png')
        other=tool('session_create')['session'];load(session=other);tool('set_viewport',session=other,width=320,height=240);other_meta,other_png=capture_png(tool,other);fail('PNG-frame-cannot-cross-sessions','read_png','foreign',session=other,frame=first,offset=0,length=1);check('session-private-capture-content',other_png==png and other_meta['frame']!=first);tool('session_close',session=other)
        evaluate('Element.prototype.getBoundingClientRect=()=>({x:999,y:999,width:999,height:999});document.querySelector=()=>{throw new Error("forged selector")};globalThis.getComputedStyle=()=>({color:"forged"});JSON.stringify=()=>"forged"')
        current,again=capture_png(tool,sid);check('native-pixels-ignore-page-geometry-style-query-and-JSON-overrides',again==png);fail('new-capture-revokes-previous-frame','read_png','foreign',session=sid,frame=first,offset=0,length=1)
        evaluate('globalThis.mouseTrace=[];document.getElementById("box").addEventListener("click",e=>mouseTrace=[e instanceof MouseEvent,e.clientX,e.clientY,e.x,e.y,e.offsetX,e.offsetY,e.button,e.buttons,e.isTrusted,e.detail,e.view===window])')
        tool('click_at',session=sid,frame=current['frame'],x=60,y=20);check('point-hit-and-activation-bypass-page-overrides',evaluate('document.getElementById("out").textContent')=='Clicked')
        check('native-point-delivers-branded-untrusted-MouseEvent-coordinates',evaluate('mouseTrace.join("|")')=='true|60|20|60|20|60|20|0|0|false|1|true')
        fail('point-rejects-stale-document-revision','click_at','stale PNG frame revision',session=sid,frame=current['frame'],x=60,y=20)
        old=tool('read_png',session=sid,frame=current['frame'],offset=0,length=32768);check('captured-PNG-remains-immutable-after-DOM-mutation',json.loads(old['page']['result'])['revision']==current['revision'])
        evaluate('document.getElementById("box").setAttribute("style","background-color:rgb(32,64,96)")')
        fresh,recolored=capture_png(tool,sid)
        check('scene-paint-style-invalidates-with-dom-revision',list(decode_png(recolored,fresh,reconstruct=True)['rgba'][:4])==[32,64,96,255])
        for name,x,y in [('negative-point',-1,0),('right-edge',320,0),('bottom-edge',0,240)]:fail(name,'click_at','outside PNG frame',session=sid,frame=fresh['frame'],x=x,y=y)
        tool('set_viewport',session=sid,width=400,height=300);fail('resize-rejects-old-frame-point','click_at','stale PNG frame revision',session=sid,frame=fresh['frame'],x=60,y=20)
        wide,_=capture_png(tool,sid);check('new-frame-captures-native-resized-viewport',(wide['width'],wide['height'])==(400,300))
        load();fail('navigation-revokes-PNG-frame','read_png','foreign',session=sid,frame=wide['frame'],offset=0,length=1)
        tool('set_viewport',session=sid,width=512,height=512);load('<style>body{margin:0}img{display:block}</style><img src="images/noise.jpg">');photo,png=capture_png(tool,sid);decoded=decode_png(png,photo,reconstruct=True);check('native-photo-bypasses-SVG-and-normalized-image-byte-limits',photo['bytes']>192*1024 and photo['bytes']>64*1024 and decoded['width']==512,photo)
        colors={bytes(decoded['rgba'][i:i+3]) for i in range(0,len(decoded['rgba']),4)};check('native-photo-is-real-decoded-pixels-not-an-empty-placeholder',len(colors)>10000,len(colors))
        fail('old-SVG-export-has-its-own-explicit-capacity-limit','render_svg','normalized PNG byte budget',session=sid)
        load();tool('set_viewport',session=sid,width=8192,height=128);wide,png=capture_png(tool,sid);check('wide-native-frame-uses-frame-bounds-not-image-element-bounds',wide['width']==8192 and decode_png(png,wide)['height']==128)
        tool('set_viewport',session=sid,width=4096,height=4096);fail('native-viewport-pixels-rejected-before-raster-allocation','render_png','viewport pixel budget',session=sid);tool('set_viewport',session=sid,width=320,height=240);meta,_=capture_png(tool,sid);check('oversize-frame-does-not-poison-native-document',meta['width']==320)
        load('<span style="position:sticky;top:0">Unsupported inline sticky paint</span>');fail('unimplemented-inline-sticky-paint-fails-explicitly','render_png','sticky non-atomic inline',session=sid);load();meta,_=capture_png(tool,sid);check('failed-paint-fresh-document-recovers',meta['mime']=='image/png')
        load('<style>body{margin:0}div{width:320px;height:240px;margin-bottom:-240px;background-color:red}</style>'+'<div></div>'*950)
        fail('native-overdraw-work-credit','render_png','pixel work budget',session=sid);load();meta,_=capture_png(tool,sid);check('overdraw-fresh-document-recovers',meta['mime']=='image/png')
        tool('session_close',session=sid);fail('closed-session-revokes-frame','read_png','unknown session',session=sid,frame=meta['frame'],offset=0,length=1)
    finally:client.close();server.shutdown();server.server_close();thread.join()
    assert pins()==before
    output=Path(sys.argv[2]) if len(sys.argv)>2 else ROOT/'reports/latest/raster-isolation.json'
    output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual native CPU PNG/frame/chunk/point/session/revision/quota and page-override probes. Immutable capture reads differ from revision-bound activation. No hard RSS/CPU, WPT/full hit/paint/platform or independent security audit claim',input_sha256=before,inputs_unchanged=True,actual_http_requests=hits,results=rows),indent=2)+'\n');print(dict(checks=len(rows),correct=sum(r['correct'] for r in rows)))
if __name__=='__main__':main()
