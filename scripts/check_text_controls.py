#!/usr/bin/env python3
"""Real MCP text-control authority, Unicode transport, quota and recovery checks."""
import datetime
import hashlib
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
import json
from pathlib import Path
import sys
import threading
import time
sys.dont_write_bytecode=True
from mcp_client import McpClient,McpToolError
ROOT=Path(__file__).resolve().parents[1]


def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve()
    def inputs():return {'harness_sha256':{str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest() for p in [Path(__file__),ROOT/'scripts/mcp_client.py']},'executables_sha256':{n:hashlib.sha256((binary.parent/n).read_bytes()).hexdigest() for n in ['rook','rook-worker']}}
    before=inputs();rows=[];hits=[]
    def check(name,actual,expected=True):
        rows.append({'name':name,'actual':actual,'expected':expected,'correct':actual==expected});assert actual==expected,rows[-1]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            hits.append(self.path);body=b'<title>Next</title><p>Arrived</p>'
            self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
    client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
    def tool(n,s=None,**p):return json.loads(client.tool('rook_'+n,{'session':s,**p} if s else p))
    def node(p,name='x'):return next(n for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')==name)
    def evaluate(source,s):return tool('evaluate',s,source=source)['page']['result']
    def reject(name,method,s,fragment,**p):
        try:tool(method,s,**p)
        except McpToolError as error:check(name,fragment in str(error));return
        raise AssertionError('Expected native rejection: '+name)
    base='<input id=x value=initial><input id=other>'
    try:
        catalog=client.initialize()['tools'];check('native-text-tools',bool({'rook_select_text','rook_type_text'} <= {tool['name'] for tool in catalog}),True)
        schema=next(t for t in catalog if t['name']=='rook_select_text')['inputSchema']
        check('selection-offset-bounds',schema['properties']['end']['maximum'],4294967295)
        a=tool('session_create')['session'];b=tool('session_create')['session']
        p=tool('load',a,html=base,url=origin+'/');tool('load',b,html=base)
        reject('foreign-selection-ref','select_text',b,'foreign',ref=node(p)['ref'],start=0,end=1)
        p=tool('select_text',a,ref=node(p)['ref'],start=0,end=7,direction='backward')
        check('native-snapshot-selection',node(p)['selection'],{'start':0,'end':7,'direction':'backward'})
        check('native-snapshot-focused',node(p)['focused'])
        old=node(p)['ref'];p=tool('type_text',a,ref=old,text='Phúc😀')
        check('native-typed-value',node(p)['value'],'Phúc😀')
        check('native-UTF16-caret',node(p)['selection']['start'],6)
        reject('typing-invalidates-ref','press_key',a,'stale',ref=old,key='Backspace')
        p=tool('snapshot',a);p=tool('press_key',a,ref=node(p)['ref'],key='Backspace');check('native-emoji-deletion',node(p)['value'],'Phúc')
        for text in ['x'*1025,'😀'*1025,'tab\t','null\0']:
            p=tool('snapshot',a);reject('typing-input-policy-'+repr(text[:8]),'type_text',a,'type_text',ref=node(p)['ref'],text=text)
        check('invalid-typing-preserves-realm',evaluate('6*7',a),'42')
        p=tool('snapshot',a);reject('invalid-direction','select_text',a,'direction',ref=node(p)['ref'],start=0,end=1,direction='sideways')
        p=tool('snapshot',a);reject('negative-range-serde','select_text',a,'invalid parameters',ref=node(p)['ref'],start=-1,end=1)
        p=tool('snapshot',a);p=tool('select_text',a,ref=node(p)['ref'],start=4294967295,end=1)
        check('range-collapses-to-end',node(p)['selection'],{'start':1,'end':1,'direction':'none'})
        # Explicit script strings travel to/from V8 as UTF-16, including lone
        # surrogates; transport snapshots remain valid UTF-8 and redact passwords.
        check('lossless-UTF16-value-bridge',json.loads(evaluate('const x=document.getElementById("x");x.value="A\\ud800B";x.setRangeText("\\udfff",1,2,"end");JSON.stringify([x.value.length,x.value.charCodeAt(1),x.selectionStart])',a)),[3,57343,2])
        p=tool('load',a,html=base+'<script>const x=document.getElementById("x");x.focus();Object.defineProperty(x,"value",{get(){return "forged"},set(){throw Error("forged setter")}});x.focus=()=>{throw Error("forged focus")};x.setSelectionRange=()=>{throw Error("forged selection")};InputEvent=()=>{throw Error("forged event")};JSON.parse=()=>{throw Error("forged parser")};String.prototype[Symbol.iterator]=function*(){yield "forged"};</script>')
        p=tool('select_text',a,ref=node(p)['ref'],start=0,end=7);p=tool('type_text',a,ref=node(p)['ref'],text='Hi😀')
        check('page-overrides-cannot-replace-native-editor',node(p)['value'],'Hi😀')
        check('page-overrides-cannot-replace-native-range',node(p)['selection']['start'],4)
        p=tool('load',a,html='<p>Private</p><script>const x=document.createElement("input");x.id="x";x.setAttributeNS("urn:page","type","text");x.type="password";x.value="secret-value";document.body.appendChild(x);x.focus();</script>')
        check('password-native-value-redacted',node(p)['value'],'<redacted>')
        check('password-selection-redacted','selection' not in node(p))
        check('snapshot-attribute-namespace-authority',node(p)['attributes']['type'],'password')
        for html,fragment in [('<input id=x readonly>','editable'),('<input id=x type=email>','editable'),('<div id=x tabindex=0></div>','editable'),('<p>Foreign</p><script>const x=document.createElementNS("http://www.w3.org/2000/svg","input");x.id="x";x.setAttribute("tabindex","0");document.body.appendChild(x);</script>','focus')]:
            p=tool('load',a,html=html);reject('native-edit-target-'+html,'type_text',a,fragment,ref=node(p)['ref'],text='x')
        for mutation in ['this.readOnly=true','this.disabled=true','this.remove()','this.setAttribute("inert","")','document.getElementById("other").focus()']:
            p=tool('load',a,html=base+'<script>document.getElementById("x").onbeforeinput=function(){'+mutation+'}</script>')
            p=tool('type_text',a,ref=node(p)['ref'],text='ABC')
            check('beforeinput-revalidation-'+mutation,evaluate('document.getElementById("x")?.value??"removed"',a),'removed' if 'remove()' in mutation else 'initial')
        p=tool('load',a,html=base+'<script>globalThis.events=[];const x=document.getElementById("x");for(const type of ["change","blur"])x.addEventListener(type,()=>events.push([type,document.activeElement.id]));</script>')
        p=tool('type_text',a,ref=node(p)['ref'],text='X');tool('focus',a,ref=node(p,'other')['ref'])
        check('user-change-before-blur',json.loads(evaluate('JSON.stringify(events)',a)),[['change',''],['blur','']])
        p=tool('load',a,html=base+'<script>globalThis.changed=0;document.getElementById("x").onchange=()=>changed++;</script>')
        p=tool('type_text',a,ref=node(p)['ref'],text='X');p=tool('press_key',a,ref=node(p)['ref'],key='Backspace');tool('focus',a,ref=node(p,'other')['ref'])
        check('restored-value-no-change',evaluate('String(changed)',a),'0')
        for event in ['keydown','beforeinput']:
            p=tool('load',a,html=base+'<script>globalThis.count=0;document.getElementById("x").on'+event+'=()=>{count++;location.href="/done?keys="+count};</script>',url=origin+'/')
            navigated=tool('type_text',a,ref=node(p)['ref'],text='ABC');check('navigation-aborts-remaining-text-'+event,navigated['page']['url'],origin+'/done?keys=1')
        check('only-requested-navigation',hits,['/done?keys=1','/done?keys=1'])
        p=tool('load',a,html=base+'<script>document.getElementById("x").onbeforeinput=()=>location.href="http://169.254.169.254/latest/meta-data/"</script>')
        reject('beforeinput-SSRF-policy','type_text',a,'non-public address',ref=node(p)['ref'],text='ABC')
        reject('failed-navigation-unloaded','snapshot',a,'before page actions')
        p=tool('load',a,html=base+'<script>setTimeout(()=>document.getElementById("x").setSelectionRange(1,2),50)</script>');time.sleep(.15)
        reject('idle-selection-stale-ref','type_text',a,'stale',ref=node(p)['ref'],text='A')
        p=tool('snapshot',a);p=tool('type_text',a,ref=node(p)['ref'],text='X');check('idle-range-fresh-ref-recovers',node(p)['value'],'iXitial')
        p=tool('load',a,html=base+'<script>document.getElementById("x").onbeforeinput=()=>{while(true){}};</script>')
        reject('beforeinput-deadline','type_text',a,'deadline',ref=node(p)['ref'],text='A')
        tool('load',a,html=base);check('deadline-fresh-realm-recovers',evaluate('21*2',a),'42')
        p=tool('load',a,html=base)
        reject('native-UTF16-value-limit','evaluate',a,'limit exceeded',source='document.getElementById("x").value="a".repeat(65537)')
        tool('load',a,html=base);check('quota-fresh-realm-recovers',evaluate('6*7',a),'42')
        check('separate-session-value',evaluate('document.getElementById("x").value',b),'initial')
        tool('session_close',a);tool('session_close',b);client.close()
    finally:
        if client.proc.poll() is None:client.abort()
        server.shutdown();server.server_close();thread.join()
    assert before==inputs(),'Text-control inputs changed'
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'owned native MCP text/selection/UTF16/namespace/password/ref/deadline/quota/navigation checks, not sustained fuzz/full editing conformance/security audit',**before,'inputs_unchanged':True,'checks':len(rows),'http_requests':hits,'results':rows}
    (ROOT/'reports/latest/text-controls-isolation.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n');print({'checks':len(rows),'correct':sum(r['correct'] for r in rows)})


if __name__=='__main__':main()
