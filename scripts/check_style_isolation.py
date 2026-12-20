#!/usr/bin/env python3
"""Owned native CSS state/ref/quota/URL probes, not render/WPT/audit evidence."""
import datetime,hashlib,json,sys,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();paths=[Path(__file__),ROOT/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];before={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};rows=[];requests=[]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):requests.append(self.path);self.send_response(200);self.end_headers();self.wfile.write(b'owned')
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
    def tool(method,**params):return json.loads(client.tool('rook_'+method,params))
    def check(name,condition,actual=None):rows.append(dict(name=name,correct=bool(condition),actual=actual));assert condition,rows[-1]
    def load(html='<div id=x>Owned</div>',session=None):return tool('load',session=session or session_id,url=origin+'/',html=html)
    def evaluate(source,session=None):return tool('evaluate',session=session or session_id,source=source)['page']['result']
    def json_value(source,session=None):return json.loads(evaluate('JSON.stringify('+source+')',session))
    try:
        client.initialize();session_id=tool('session_create')['session'];load('<style>:root{--brand:red}</style><div id=x style="color:var(--brand)">Owned</div>');check('native-computed-CSS-and-custom-property',json_value('[getComputedStyle(document.getElementById("x")).color,getComputedStyle(document.documentElement).getPropertyValue("--brand")]')==['rgb(255, 0, 0)','red'])
        before_page=tool('snapshot',session=session_id)['page'];old=next(n['ref'] for n in before_page['snapshot']['nodes'] if n['attributes'].get('id')=='x');after_page=tool('evaluate',session=session_id,source='document.getElementById("x").style.color="blue"')['page'];check('CSSOM-write-advances-native-DOM-revision',after_page['dom_revision']>before_page['dom_revision']);stale=False
        try:tool('click',session=session_id,ref=old)
        except Exception as e:stale=any(w in str(e).lower() for w in ['stale','changed','reference'])
        check('CSSOM-native-attribute-write-invalidates-AI-ref',stale)
        load();check('document-navigation-resets-native-CSS-state',json_value('[getComputedStyle(document.getElementById("x")).color,getComputedStyle(document.documentElement).getPropertyValue("--brand")]')==['rgb(0, 0, 0)',''])
        other=tool('session_create')['session'];load('<style>#x{color:green}</style><div id=x>',other);check('separate-session-CSS-cache-isolation',json_value('getComputedStyle(document.getElementById("x")).color',other)=='rgb(0, 128, 0)' and json_value('getComputedStyle(document.getElementById("x")).color')=='rgb(0, 0, 0)');tool('session_close',session=other)
        evaluate('const s=document.createElement("style");s.textContent="@font-face{font-family:owned;src:url('+origin+'/font)} #x{--url:url('+origin+'/image);background-image:var(--url);cursor:url('+origin+'/cursor),auto;color:red}";document.head.appendChild(s);getComputedStyle(document.getElementById("x")).color');check('unsupported-font-image-cursor-resources-grant-no-IO',not requests,requests[:])
        load('<div id=x>Owned</div>');check('CSS-backend-survives-page-JSON-and-object-prototype-poisoning',json_value('(()=>{JSON.parse=()=>({});Object.prototype.color="forged";const x=document.getElementById("x");x.style.color="red";return getComputedStyle(x).color})()')=='rgb(255, 0, 0)')
        load();check('illegal-CSSStyleDeclaration-receiver-rejected',json_value('(()=>{try{CSSStyleDeclaration.prototype.setProperty.call({},"color","red");return false}catch(e){return e.name==="TypeError"}})()'))
        sheet = 'const s=document.createElement("style");s.textContent=SOURCE;document.head.appendChild(s);getComputedStyle(document.getElementById("x")).color'
        tests = [
            ('custom-property-count', 'CSS custom property count limit', sheet.replace('SOURCE',
                '":root{"+Array.from({length:1025},(_,i)=>"--p"+i+":red").join(";")+"}"')),
            ('custom-property-expanded-bytes', 'CSS variable byte expansion limit', sheet.replace('SOURCE',
                "':root{--p:'+JSON.stringify('x'.repeat(5000))+';--q:'+'var(--p) '.repeat(60)+'}'")),
            ('stylesheet-rule-count', 'CSS rule count limit', sheet.replace('SOURCE', '"div{color:red}".repeat(1025)')),
            ('nested-block-depth', 'CSS block depth limit',
                'document.getElementById("x").style.setProperty("--p","f(".repeat(80)+"x"+")".repeat(80))'),
            ('pending-CSSOM-state-count', 'CSSOM retained state budget',
                'for(let i=0;i<129;i++){const x=document.createElement("div");document.body.appendChild(x);x.style.margin="var(--m)";x.style.marginTop="1px"}'),
        ]
        for name,expected,source in tests:
            load();rejected=False;diagnostic=''
            try:evaluate(source)
            except Exception as e:
                diagnostic=str(e);rejected=expected in diagnostic
            check(name+'-bounded-rejection',rejected,diagnostic);load();check(name+'-fresh-realm-recovery',evaluate('getComputedStyle(document.getElementById("x")).color')=='rgb(0, 0, 0)')
        check('owned-URL-server-saw-no-CSS-requests',not requests,requests[:]);tool('session_close',session=session_id)
    finally:client.close();server.shutdown();server.server_close();thread.join()
    after={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};assert before==after
    report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned native CSSOM/cascade state, quota/recovery and no-IO probes; no render/WPT/sustained fuzz/audit claim',input_sha256=before,inputs_unchanged=True,results=rows)
    (ROOT/'reports/latest/style-isolation.json').write_text(json.dumps(report,indent=2)+'\n');print({'checks':len(rows),'correct':sum(r['correct'] for r in rows)})
if __name__=='__main__':main()
