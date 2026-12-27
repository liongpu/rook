#!/usr/bin/env python3
"""Actual native geometry/ref/cache/session/receiver/quota and SVG authority checks."""
import datetime,hashlib,json,sys,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
from mcp_client import McpClient
from svg_preview import decode_preview
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();paths=[Path(__file__),ROOT/'scripts/mcp_client.py',ROOT/'scripts/svg_preview.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();rows=[];hits=[]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*a):pass
        def do_GET(self):hits.append(self.path);self.send_response(200);self.end_headers();self.wfile.write(b'owned-not-a-font')
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
    html='<style>html{font:16px/20px "Noto Sans"}body{margin:0}#x{width:100px;height:40px;background-color:red}button{display:block;width:80px;height:20px;padding:0}</style><div id=x>Text</div><button id=b>Owned</button>'
    def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
    def load(text=None,session=None):return tool('load',session=session or sid,html=text or html,url=origin+'/')
    def evaluate(source,session=None):return tool('evaluate',session=session or sid,source=source)['page']['result']
    def js(source,session=None):return json.loads(evaluate('JSON.stringify((()=>{'+source+'})())',session))
    def check(name,ok,actual=None):rows.append(dict(name=name,correct=bool(ok),actual=actual));assert ok,rows[-1]
    def render():
        r=tool('render_svg',session=sid);return decode_preview(r['page']['result'],r['page']['dom_revision'],r['viewport'])
    try:
        client.initialize();sid=tool('session_create')['session'];p=load();revision=p['page']['dom_revision'];old=next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')=='b')
        p=tool('evaluate',session=sid,source='document.getElementById("x").getBoundingClientRect().width');check('native-geometry-result-from-CSS',p['page']['result']=='100');check('layout-read-leaves-native-DOM-revision-unchanged',p['page']['dom_revision']==revision)
        stale=False
        try:tool('click',session=sid,ref=old)
        except Exception as e:stale='stale or foreign reference' in str(e)
        check('geometry-response-expires-old-AI-snapshot-ref',stale)
        check('DOMRect-is-mutable-snapshot-not-native-box',js('const x=document.getElementById("x"),r=x.getBoundingClientRect();r.width=999;return [r instanceof DOMRect,r instanceof DOMRectReadOnly,r.width,x.getBoundingClientRect().width]')==[True,True,999,100])
        check('layout-rebuilds-after-inline-CSS',js('const x=document.getElementById("x"),r=x.getBoundingClientRect();x.style.width="200px";return [r.width,x.getBoundingClientRect().width]')==[100,200])
        check('layout-rebuilds-after-selector-attribute-change',js('const s=document.createElement("style");s.textContent=".wide{width:300px!important}";document.head.appendChild(s);document.getElementById("x").className="wide";return document.getElementById("x").getBoundingClientRect().width')==300)
        check('layout-rebuilds-after-content-change',js('const x=document.getElementById("x");x.style.height="auto";const a=x.getBoundingClientRect().height;x.innerHTML="one<br>two";return [a,x.getBoundingClientRect().height]')==[20,40])
        load();check('native-hit-is-in-page-coordinates',evaluate('document.elementFromPoint(10,10).id')=='x');check('out-of-viewport-nonfinite-hit-is-null',js('return [document.elementFromPoint(-1,0),document.elementFromPoint(Infinity,0),document.elementFromPoint(0,NaN)]')==[None]*3)
        check('hidden-box-retains-geometry-but-is-not-hit',js('const x=document.getElementById("x");x.style.visibility="hidden";return [x.getBoundingClientRect().height,document.elementFromPoint(10,10).id]')==[40,''])
        check('display-none-has-no-rectangles',js('const x=document.getElementById("x");x.style.display="none";return [x.getClientRects().length,x.getBoundingClientRect().width,x.getBoundingClientRect().height]')==[0,0,0])
        check('detached-box-does-not-reuse-connected-layout',js('const x=document.getElementById("x");x.style.display="block";document.body.removeChild(x);return [x.getClientRects().length,x.getBoundingClientRect().width]')==[0,0])
        load();check('rect-list-is-branded-snapshot-with-item',js('const x=document.getElementById("x"),r=x.getClientRects();x.style.width="222px";return [r instanceof DOMRectList,r.length,r.item(0).width,r.item(1),[...r].length]')==[True,1,100,None,1])
        check('DOMRect-prototype-forgery-does-not-acquire-state',js('let ok=false;try{Object.getOwnPropertyDescriptor(DOMRectReadOnly.prototype,"width").get.call({width:999})}catch(e){ok=e instanceof TypeError}return ok') is True)
        check('Element-prototype-forgery-does-not-acquire-geometry',js('let ok=false;try{Element.prototype.getBoundingClientRect.call(Object.create(Element.prototype))}catch(e){ok=e instanceof TypeError}return ok') is True)
        load();evaluate('document.getElementById("x").style.width="50%"');check('initial-percent-box-width',evaluate('document.getElementById("x").getBoundingClientRect().width')=='640');tool('set_viewport',session=sid,width=800,height=600);check('trusted-viewport-invalidates-layout-cache',evaluate('document.getElementById("x").getBoundingClientRect().width')=='400')
        other=tool('session_create')['session'];load(session=other);check('other-session-layout-is-isolated',evaluate('document.getElementById("x").getBoundingClientRect().width',other)=='100');tool('session_close',session=other)
        load();check('fresh-document-does-not-reuse-old-scene-ids',evaluate('document.getElementById("x").getBoundingClientRect().width')=='100')
        check('unsupported-formatting-fails-explicitly',js('document.getElementById("x").style.display="table-cell";let name="";try{document.getElementById("x").getBoundingClientRect()}catch(e){name=e.name}return name')=='NotSupportedError')
        load();check('bounded-vector-is-passive-and-has-real-outlines','<path ' in render() and '<text' not in render());baseline=render();evaluate('Element.prototype.getBoundingClientRect=()=>({width:999});globalThis.getComputedStyle=()=>({width:"999px"});globalThis.__rook_layout={width:999};JSON.stringify=()=>"forged"');check('trusted-render-bypasses-page-geometry-JSON-and-style-overrides',render()==baseline)
        load();evaluate('const s=document.createElement("style");s.textContent="@font-face{font-family:Owned;src:url('+origin+'/font)}";document.head.appendChild(s);document.getElementById("x").style.fontFamily="Owned"');render();check('layout-rendering-grants-no-font-network-IO',not hits,hits[:])
        atomic='<style>body{margin:0;font-size:0;line-height:0}#p{width:100px}.box{display:inline-block;width:60px}#x{height:20px}#a{height:10px}</style><div id=p><span id=x class=box></span><span id=a class=box></span></div>'
        load(atomic);check('atomic-wrap-and-baseline-geometry',js('return ["x","a","p"].map(id=>{const r=document.getElementById(id).getBoundingClientRect();return [r.x,r.y,r.width,r.height]})')==[[0,0,60,20],[0,20,60,10],[0,0,100,30]])
        check('atomic-container-width-invalidates-layout',js('document.getElementById("p").style.width="200px";return [document.getElementById("a").getBoundingClientRect().x,document.getElementById("a").getBoundingClientRect().y,document.getElementById("p").getBoundingClientRect().height]')==[60,10,20])
        check('atomic-reordering-invalidates-intrinsic-scene',js('const p=document.getElementById("p");p.insertBefore(document.getElementById("a"),document.getElementById("x"));return [document.getElementById("a").getBoundingClientRect().x,document.getElementById("x").getBoundingClientRect().x]')==[0,60])
        check('atomic-hit-target-is-native-child',evaluate('document.elementFromPoint(70,5).id')=='x')
        load('<style>body{margin:0;font:16px/20px "Noto Sans"}</style><span id=x style="display:inline-block">Hi</span>');check('intrinsic-text-mutation-rebuilds-sizes',js('const x=document.getElementById("x"),a=x.getBoundingClientRect().width;x.textContent="Hello Rook";return x.getBoundingClientRect().width>a') is True)
        load('<style>body{margin:0}</style><span id=x style="display:inline-block;overflow:hidden">Hi</span>');failed=False
        try:render()
        except Exception as e:failed='SVG overflow clipping' in str(e)
        check('atomic-geometry-does-not-promise-unimplemented-SVG-clips',failed)
        flex='<style>body{margin:0;font-size:0;line-height:0}#p{display:flex;width:210px}#x{flex:1;height:20px}#a{flex:2;height:30px}</style><div id=p><span id=x></span><span id=a></span></div>'
        load(flex);check('native-flex-growth-uses-CSS-not-page-overrides',js('return ["x","a"].map(id=>{const r=document.getElementById(id).getBoundingClientRect();return [r.x,r.width,r.height]})')==[[0,70,20],[70,140,30]])
        check('flex-gap-CSSOM-invalidates-layout',js('document.getElementById("p").style.gap="30px";return [document.getElementById("a").getBoundingClientRect().x,document.getElementById("a").getBoundingClientRect().width]')==[90,120])
        check('flex-order-keeps-node-identity-and-rebuilds-scene',js('document.getElementById("a").style.order="-1";return [document.getElementById("a").getBoundingClientRect().x,document.getElementById("x").getBoundingClientRect().x]')==[0,150])
        check('flex-hit-follows-native-ordered-element',evaluate('document.elementFromPoint(5,5).id')=='a')
        load('<style>body{margin:0;font:16px/20px "Noto Sans"}</style><div id=p style="display:flex">Hello</div>');check('anonymous-flex-text-hit-returns-parent-element',evaluate('document.elementFromPoint(5,5).id')=='p')
        load(flex);check('fresh-document-drops-flex-order-and-size-cache',js('return [document.getElementById("x").getBoundingClientRect().width,document.getElementById("a").getBoundingClientRect().x]')==[70,70])
        for name,source,expected in [('read','for(let i=0;i<4100;i++)document.getElementById("x").getBoundingClientRect()','geometry read budget exceeded'),('rebuild','const x=document.getElementById("x");for(let i=0;i<130;i++){x.style.width=(100+i)+"px";x.getBoundingClientRect()}','layout rebuild budget exceeded'),('coordinate','const x=document.getElementById("x");x.style.width="10000001px";x.getBoundingClientRect()','layout coordinate limit exceeded'),('font-text','const x=document.getElementById("x");x.textContent="x".repeat(4097);x.getBoundingClientRect()','font text limit exceeded')]:
            load();failed=False;error=''
            try:evaluate(source)
            except Exception as e:error=str(e);failed=expected in error
            check(name+'-specific-native-budget-rejection',failed,error);load();check(name+'-new-document-recovers',evaluate('document.getElementById("x").getBoundingClientRect().width')=='100')
        tool('session_close',session=sid)
    finally:client.close();server.shutdown();server.server_close();thread.join()
    assert pins()==before;(ROOT/'reports/latest/geometry-isolation.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual normal-flow geometry/cache/refs/session/receiver/quota/recovery and trusted passive-vector authority, not full layout/hit testing/paint/security audit',input_sha256=before,inputs_unchanged=True,results=rows),indent=2)+'\n');print(dict(checks=len(rows),correct=sum(r['correct'] for r in rows)))
if __name__=='__main__':main()
