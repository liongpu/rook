#!/usr/bin/env python3
"""Owned viewport authority/ref/session/resource/quota probes, no audit claim."""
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
        def do_GET(self):
            hits.append(self.path);body=(b'@media(max-width:600px){#x{color:green;font-size:10vw}}' if self.path=='/sheet.css' else b'<p id=x>New document</p>');self.send_response(200);self.send_header('Content-Type','text/css' if self.path.endswith('.css') else 'text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
    def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
    def check(name,ok,actual=None):rows.append(dict(name=name,correct=bool(ok),actual=actual));assert ok,rows[-1]
    def load(html='<button id=x>Owned</button>',session=None):return tool('load',session=session or sid,html=html,url=origin+'/')
    def evaluate(source,session=None):return tool('evaluate',session=session or sid,source=source)['page']['result']
    def resize(w,h):return tool('set_viewport',session=sid,width=w,height=h)
    try:
        info=client.initialize();sid=tool('session_create')['session'];schema=next(t['inputSchema'] for t in info['tools'] if t['name']=='rook_set_viewport');check('strict-native-viewport-schema',schema['additionalProperties'] is False and all(schema['properties'][n]['maximum']==16384 for n in ['width','height']))
        unloaded=False
        try:resize(500,900)
        except Exception as e:unloaded='load' in str(e)
        check('viewport-control-requires-loaded-session',unloaded)
        load();check('native-default-viewport',json.loads(evaluate('JSON.stringify([innerWidth,innerHeight,devicePixelRatio])'))==[1280,720,1])
        old=next(n['ref'] for n in tool('snapshot',session=sid)['page']['snapshot']['nodes'] if n['attributes'].get('id')=='x');resize(500,900);stale=False
        try:tool('click',session=sid,ref=old)
        except Exception as e:stale=any(x in str(e).lower() for x in ['reference','changed','stale'])
        check('viewport-control-invalidates-AI-ref',stale)
        tool('navigate',session=sid,url=origin+'/next');check('viewport-persists-across-native-navigation',json.loads(evaluate('JSON.stringify([innerWidth,innerHeight])'))==[500,900]);load();check('viewport-persists-across-injected-fresh-document',evaluate('String(innerWidth)')=='500')
        other=tool('session_create')['session'];load(session=other);check('session-viewport-isolation',evaluate('String(innerWidth)',other)=='1280' and evaluate('String(innerWidth)')=='500');tool('session_close',session=other)
        for name,value in [('zero',0),('oversize',16385),('negative',-1),('fraction',1.5),('string','500'),('null',None)]:
            denied=False
            try:tool('set_viewport',session=sid,width=value,height=900)
            except Exception:denied=True
            check(name+'-viewport-rejected-atomically',denied and evaluate('String(innerWidth)')=='500')
        resize(1280,720);load('<link rel=stylesheet media="(max-width:600px)" href="sheet.css"><button id=x>Owned</button>');count=hits.count('/sheet.css');check('nonmatching-link-still-loaded-without-application',count==1 and evaluate('getComputedStyle(document.getElementById("x")).color')=='rgb(0, 0, 0)')
        resize(500,900);check('resize-applies-already-loaded-link-without-extra-network',hits.count('/sheet.css')==count and json.loads(evaluate('const s=getComputedStyle(document.getElementById("x"));JSON.stringify([s.color,s.fontSize])'))==['rgb(0, 128, 0)','50px']);resize(1280,720);check('resize-retires-nonmatching-rules-without-refetch',hits.count('/sheet.css')==count and evaluate('getComputedStyle(document.getElementById("x")).color')=='rgb(0, 0, 0)')
        load('<style>#x{font-size:10vw}@media(max-width:600px){#x{color:red}}</style><button id=x>Owned</button>');evaluate('globalThis.saved=matchMedia("(max-width:600px)");Object.defineProperty(globalThis,"innerWidth",{value:1});globalThis.matchMedia=()=>({matches:true});JSON.parse=()=>({});Object.prototype.width=1');resize(500,900);check('page-forgeries-cannot-change-native-viewport-or-media',json.loads(evaluate('const s=getComputedStyle(document.getElementById("x"));JSON.stringify([saved.matches,s.color,s.fontSize])'))==[True,'rgb(255, 0, 0)','50px'])
        load();check('fresh-document-drops-MQL-and-page-property-overrides',json.loads(evaluate('JSON.stringify([typeof saved,innerWidth,matchMedia("(max-width:600px)").matches])'))==['undefined',500,True])
        load();check('MQL-quota-is-lifetime-bounded',evaluate('(()=>{for(let i=0;i<128;i++)matchMedia("screen");try{matchMedia("screen");return false}catch(e){return e.name==="RangeError"}})()')=='true');load();check('MQL-quota-fresh-realm-recovery',evaluate('matchMedia("screen").matches')=='true')
        rejected=False
        try:evaluate('matchMedia("x".repeat(4097))')
        except Exception as e:rejected='media query byte limit exceeded' in str(e)
        check('query-byte-limit-specific-rejection',rejected);load();check('query-byte-limit-recovery',evaluate('matchMedia("screen").matches')=='true')
        check('illegal-MQL-receiver-is-rejected',evaluate('(()=>{try{Object.getOwnPropertyDescriptor(MediaQueryList.prototype,"matches").get.call({});return false}catch(e){return e.name==="TypeError"}})()')=='true')
        resize(1280,720);load('<style>@media(max-width:1279.9999999px){#x{color:red}}</style><button id=x>Owned</button>');check('MQL-keeps-raw-query-separate-from-rounded-CSSOM-media',json.loads(evaluate('const m=matchMedia("(max-width:1279.9999999px)");JSON.stringify([m.matches,getComputedStyle(document.getElementById("x")).color])'))==[False,'rgb(0, 0, 0)'])
        resize(16384,16384);check('largest-virtual-viewport-bounded-no-pixel-buffer',json.loads(evaluate('JSON.stringify([innerWidth,innerHeight])'))==[16384,16384]);tool('session_close',session=sid)
    finally:client.close();server.shutdown();server.server_close();thread.join()
    assert pins()==before
    (ROOT/'reports/latest/viewport-isolation.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned actual MCP viewport authority/refs/session/persistence/CSS link HTTP/MQL quotas and recovery; no hard native/RSS/security audit claim',input_sha256=before,inputs_unchanged=True,results=rows,http_requests=hits),indent=2)+'\n');print({'checks':len(rows),'correct':sum(r['correct'] for r in rows)})
if __name__=='__main__':main()
