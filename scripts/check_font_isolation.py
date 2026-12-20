#!/usr/bin/env python3
"""Native font state/authority/budgets/recovery, not shaping/render/security audit."""
import datetime,hashlib,json,sys,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();paths=[Path(__file__),ROOT/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();rows=[];hits=[]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*a):pass
        def do_GET(self):hits.append(self.path);self.send_response(200);self.end_headers();self.wfile.write(b'owned-not-a-font')
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
    def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
    def load(html='<button id=x>Owned</button>',session=None):return tool('load',session=session or sid,html=html,url=origin+'/')
    def evaluate(source,session=None):return tool('evaluate',session=session or sid,source=source)['page']['result']
    def check(name,ok,actual=None):rows.append(dict(name=name,correct=bool(ok),actual=actual));assert ok,rows[-1]
    def js(source,session=None):return json.loads(evaluate('JSON.stringify((()=>{'+source+'})())',session))
    try:
        client.initialize();sid=tool('session_create')['session'];p=load();old=next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')=='x');revision=p['page']['dom_revision'];r=tool('evaluate',session=sid,source='document.getElementById("x").style.font="italic 20px/1.5 serif"');check('font-write-advances-native-revision',r['page']['dom_revision']>revision);stale=False
        try:tool('click',session=sid,ref=old)
        except Exception as e:stale=any(x in str(e).lower() for x in ['reference','changed','stale'])
        check('font-write-invalidates-old-native-AI-ref',stale);check('font-cascade-is-native-and-applied',js('const s=getComputedStyle(document.getElementById("x"));return [s.fontStyle,s.fontSize,s.lineHeight]')==['italic','20px','30px'])
        load()
        longhands = js("""const style=getComputedStyle(document.body);
            return Array.from({length:style.length}, (_, index) => style.item(index))""")
        feature_properties = {
            'font-feature-settings', 'font-kerning', 'font-variant-ligatures',
            'font-variant-numeric', 'font-variant-east-asian',
        }
        check('native-font-longhands-are-enumerable', feature_properties.issubset(longhands)
              and len(longhands) == len(set(longhands)) and all(longhands), longhands)
        check('new-document-drops-font-state', js('return [getComputedStyle(document.getElementById("x")).fontSize,document.getElementById("x").style.font]') == ['16px',''])
        other=tool('session_create')['session'];load('<button id=x style="font:30px serif">Other</button>',other);check('separate-session-font-cache-isolation',evaluate('getComputedStyle(document.getElementById("x")).fontSize',other)=='30px' and evaluate('getComputedStyle(document.getElementById("x")).fontSize')=='16px');tool('session_close',session=other)
        load('<style>:root{--f:italic small-caps 700 condensed 16px/1.5 serif}</style><button id=x>Owned</button>');evaluate('const x=document.getElementById("x");x.style.font="var(--f)";x.style.fontSize="10vw"');check('partial-pending-font-computes-native-values',js('const s=getComputedStyle(document.getElementById("x"));return [s.fontStyle,s.fontVariantCaps,s.fontSize,s.lineHeight,s.fontStretch]')==['italic','small-caps','128px','192px','75%']);tool('set_viewport',session=sid,width=500,height=900);check('pending-font-survives-native-viewport-change',js('const s=getComputedStyle(document.getElementById("x"));return [s.fontSize,s.lineHeight,s.fontStyle]')==['50px','75px','italic'])
        evaluate('document.getElementById("x").setAttribute("style","font:12px serif")');check('direct-attribute-epoch-replaces-pending-font-state',js('const s=getComputedStyle(document.getElementById("x"));return [s.fontSize,s.lineHeight,s.fontStyle]')==['12px','normal','normal'])
        load();check('font-reset-preserves-independent-synthesis-palette',js('const x=document.getElementById("x"),s=x.style;s.fontSynthesis="none";s.fontPalette="dark";s.font="16px serif";return [s.fontSynthesis,s.fontPalette,getComputedStyle(x).fontSynthesis]')==['none','dark','none'])
        check('invalid-font-is-atomic',js('const s=document.getElementById("x").style;const before=s.cssText;s.font="bold bold 16px serif";return before===s.cssText'))
        load();check('font-authority-survives-page-JSON-object-poisoning',js('JSON.parse=()=>({});Object.prototype.font="forged";const x=document.getElementById("x");x.style.font="20px/2 serif";return [getComputedStyle(x).fontSize,getComputedStyle(x).lineHeight]')==['20px','40px'])
        load();evaluate('const s=document.createElement("style");s.textContent="@font-face{font-family:Owned;src:url('+origin+'/font)}#x{font:16px Owned,serif;font-feature-settings: \\"liga\\" 0}";document.head.appendChild(s);getComputedStyle(document.getElementById("x")).fontFamily');check('font-face-and-family-grant-no-worker-font-IO',not hits,hits[:])
        check('font-family-URL-value-is-rejected-without-IO',js('const s=document.getElementById("x").style;s.fontFamily="serif";s.fontFamily="url('+origin+'/family)";return s.fontFamily')=='serif' and not hits)
        for name,source in [('font-retained-state-count','for(let i=0;i<129;i++){const x=document.createElement("div");document.body.appendChild(x);x.style.font="var(--f)";x.style.fontSize="1px"}'),('font-retained-state-bytes','const x=document.getElementById("x");x.style.font="var(--f,"+"x".repeat(16000)+" 16px serif)";x.style.fontSize="1px"')]:
            load();failed=False;error=''
            try:evaluate(source)
            except Exception as e:error=str(e);failed='CSSOM retained state budget exceeded' in error
            check(name+'-specific-budget-rejection',failed,error);load();check(name+'-fresh-document-recovery',evaluate('getComputedStyle(document.getElementById("x")).fontSize')=='16px')
        check('owned-server-saw-no-implicit-font-requests',not hits,hits[:]);tool('session_close',session=sid)
    finally:client.close();server.shutdown();server.server_close();thread.join()
    assert pins()==before
    (ROOT/'reports/latest/font-isolation.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual font CSSOM/native revisions/refs/session/cache/partial shorthand/viewport/epoch/no-font-IO/quotas/recovery, not full CSSOM/fonts/render/audit',input_sha256=before,inputs_unchanged=True,http_requests=hits,results=rows),indent=2)+'\n');print({'checks':len(rows),'correct':sum(r['correct'] for r in rows)})
if __name__=='__main__':main()
