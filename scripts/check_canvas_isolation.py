#!/usr/bin/env python3
"""Actual native font/canvas state, authority, work bounds and fresh-realm recovery."""
import datetime,hashlib,json,sys,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();paths=[Path(__file__),ROOT/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();rows=[];hits=[]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):hits.append(self.path);self.send_response(200);self.end_headers();self.wfile.write(b'owned-not-a-font')
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
    def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
    def load(session=None):return tool('load',session=session or sid,html='<button id=b>Owned</button><canvas id=c></canvas><div id=x></div>',url=origin+'/')
    def evaluate(source,session=None):return tool('evaluate',session=session or sid,source=source)['page']['result']
    def js(source,session=None):return json.loads(evaluate('JSON.stringify((()=>{'+source+'})())',session))
    def check(name,ok,actual=None):rows.append(dict(name=name,correct=bool(ok),actual=actual));assert ok,rows[-1]
    try:
        client.initialize();sid=tool('session_create')['session'];p=load();revision=p['page']['dom_revision'];old=next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')=='b')
        # JSON strings avoid shell/HTML escaping and execute through the real worker.
        source='const c=document.getElementById("c"),x=c.getContext("2d");x.font='+json.dumps('20px "Noto Sans"')+';x.measureText("Tiếng Việt").width'
        p=tool('evaluate',session=sid,source=source);check('measurement-does-not-mutate-native-DOM-revision',p['page']['dom_revision']==revision)
        stale=False
        try:tool('click',session=sid,ref=old)
        except Exception as e:stale='stale or foreign reference' in str(e)
        check('measurement-response-expires-old-snapshot-ref',stale)
        fresh=next(n['ref'] for n in tool('snapshot',session=sid)['page']['snapshot']['nodes'] if n['attributes'].get('id')=='b');check('latest-native-AI-ref-remains-usable',tool('click',session=sid,ref=fresh)['page']['url']==origin+'/')
        check('native-canvas-wrapper-and-stable-context',js('const c=document.getElementById("c");return [c instanceof HTMLCanvasElement,c.getContext("2d")===c.getContext("2d"),c.getContext("webgl")===null,c.getContext("2d").canvas===c]')==[True]*4)
        check('real-proportional-font-metrics',js('const x=document.getElementById("c").getContext("2d");return x.measureText("WWW").width>x.measureText("iii").width*3') is True)
        check('native-weight-selects-actual-distinct-face',js('const x=document.getElementById("c").getContext("2d");x.font="20px sans-serif";const a=x.measureText("Hello").width;x.font="bold 20px sans-serif";return x.measureText("Hello").width!==a') is True)
        check('invalid-font-update-is-atomic',js('const x=document.getElementById("c").getContext("2d"),old=x.font;x.font="url('+origin+'/font)";return x.font===old') is True)
        check('unsupported-small-caps-is-ignored-explicit-subset',js('const x=document.getElementById("c").getContext("2d"),old=x.font;x.font="small-caps 20px serif";return x.font===old') is True)
        check('font-face-and-font-family-have-no-native-IO',js('const s=document.createElement("style");s.textContent="@font-face{font-family:Owned;src:url('+origin+'/font)}";document.head.appendChild(s);document.getElementById("c").getContext("2d").font="20px Owned";return document.getElementById("c").getContext("2d").measureText("Hello").width>0') is True and not hits)
        check('save-and-restore-native-font-direction-alignment',js('const x=document.getElementById("c").getContext("2d");x.font="20px serif";x.direction="rtl";x.textAlign="center";x.fontKerning="none";x.save();x.font="30px serif";x.direction="ltr";x.textAlign="left";x.fontKerning="normal";x.restore();return [x.font,x.direction,x.textAlign,x.fontKerning]')==['20px serif','rtl','center','none'])
        check('canvas-dimension-set-same-value-resets-state',js('const c=document.getElementById("c"),x=c.getContext("2d");c.width=c.width;return [x.font,x.direction,x.textAlign,x.fontKerning]')==['10px sans-serif','inherit','start','auto'])
        check('native-attribute-width-set-resets-state',js('const c=document.getElementById("c"),x=c.getContext("2d");x.font="30px serif";c.setAttribute("width",c.getAttribute("width"));return x.font')=='10px sans-serif')
        check('namespaced-width-cannot-reset-context',js('const c=document.getElementById("c"),x=c.getContext("2d");x.font="30px serif";c.setAttributeNS("urn:owned","p:width","20");return x.font')=='30px serif')
        check('remove-native-width-resets-context',js('const c=document.getElementById("c"),x=c.getContext("2d");c.removeAttribute("width");return x.font')=='10px sans-serif')
        check('native-width-change-clears-save-stack',js('const c=document.getElementById("c"),x=c.getContext("2d");x.font="30px serif";x.save();c.setAttributeNS(null,"height","1");x.restore();return x.font')=='10px sans-serif')
        check('foreign-elements-cannot-borrow-canvas-authority',js('let ok=false;try{HTMLCanvasElement.prototype.getContext.call(document.createElementNS("urn:owned","canvas"),"2d")}catch(e){ok=e instanceof TypeError}return ok') is True)
        check('context-prototype-forgery-cannot-access-native-state',js('let ok=false;try{CanvasRenderingContext2D.prototype.measureText.call(Object.create(CanvasRenderingContext2D.prototype),"Hello")}catch(e){ok=e instanceof TypeError}return ok') is True)
        check('metric-brand-and-readonly-value',js('const m=document.getElementById("c").getContext("2d").measureText("Hello"),w=m.width;try{m.width=999}catch{}let forged=false;try{Object.getOwnPropertyDescriptor(TextMetrics.prototype,"width").get.call({width:999})}catch(e){forged=e instanceof TypeError}return [m instanceof TextMetrics,m.width===w,forged]')==[True]*3)
        check('font-input-reentrancy-converts-before-native-borrow',js('const x=document.getElementById("c").getContext("2d");x.font={toString(){x.font="15px serif";return "25px sans-serif"}};return x.font')=='25px sans-serif')
        other=tool('session_create')['session'];load(other);check('different-session-font-context-is-fresh',js('return document.getElementById("c").getContext("2d").font',other)=='10px sans-serif');tool('session_close',session=other)
        load();check('navigation-new-realm-resets-font-context',js('return document.getElementById("c").getContext("2d").font')=='10px sans-serif')
        trials=[('text','const x=document.getElementById("c").getContext("2d");x.measureText("x".repeat(4097))','font text limit exceeded'),('runs','const x=document.getElementById("c").getContext("2d");x.measureText("aα".repeat(256))','font run limit exceeded'),('contexts','for(let i=0;i<129;i++)document.createElement("canvas").getContext("2d")','canvas context limit exceeded'),('operations','const x=document.getElementById("c").getContext("2d");for(let i=0;i<4100;i++)x.measureText("")','canvas operation budget exceeded'),('work','const x=document.getElementById("c").getContext("2d");for(let i=0;i<30;i++)x.measureText(" ".repeat(4096))','canvas font work budget exceeded'),('stack','const x=document.getElementById("c").getContext("2d");for(let i=0;i<33;i++)x.save()','canvas state stack limit exceeded'),('retained','for(let i=0;i<4;i++){const x=document.createElement("canvas").getContext("2d");x.font="10px "+"A".repeat(3000);for(let j=0;j<28;j++)x.save()}','canvas retained state budget exceeded')]
        for name,source,expected in trials:
            load();failed=False;error=''
            try:
                # The work credit is document-lifetime; cross-RPC batches keep this
                # assertion independent of a single operation's250ms deadline.
                for _ in range(10 if name=='work' else 1):evaluate('(()=>{'+source+'})()')
            except Exception as e:error=str(e);failed=expected in error
            check(name+'-specific-native-budget-rejection',failed,error);load();check(name+'-fresh-document-recovery',js('return document.getElementById("c").getContext("2d").measureText("Hello").width>0') is True)
        check('owned-server-saw-no-implicit-font-requests',not hits,hits[:]);tool('session_close',session=sid)
    finally:client.close();server.shutdown();server.server_close();thread.join()
    assert before==pins();(ROOT/'reports/latest/canvas-isolation.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual native measurement-only canvas lifecycle/ref/receiver/session/budget/recovery; not paint/full canvas/font loading/security audit',input_sha256=before,inputs_unchanged=True,http_requests=hits,results=rows),indent=2)+'\n');print(dict(checks=len(rows),correct=sum(r['correct'] for r in rows)))
if __name__=='__main__':main()
