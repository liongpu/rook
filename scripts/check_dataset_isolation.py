#!/usr/bin/env python3
"""Actual native view/authority/quota/recovery and deterministic name fuzz gates."""
import argparse
import datetime
import hashlib
import json
from pathlib import Path
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs

sys.dont_write_bytecode = True
from mcp_client import McpClient, McpToolError

ROOT = Path(__file__).resolve().parents[1]
FORM = b'''<!doctype html><html data-authority=owned><form id=f data-marker=dataset-form method=post action=/receipt>
<input id=q name=q><input id=tag name=tag type=hidden><button id=go>Send</button></form>
<script>document.getElementById('f').addEventListener('submit',()=>{document.getElementById('tag').value=document.documentElement.dataset.authority+':'+document.getElementById('f').dataset.marker+':'+document.getElementById('q').value;});</script>'''


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def main():
    p = argparse.ArgumentParser()
    p.add_argument('rook')
    p.add_argument('--output',default='reports/latest/dataset-isolation.json')
    args = p.parse_args()
    binary = Path(args.rook).resolve()
    paths = [Path(__file__),ROOT/'scripts/mcp_client.py',binary,binary.parent/'rook-worker']
    pins = lambda: {str(f):hashlib.sha256(f.read_bytes()).hexdigest() for f in paths}
    before = pins()
    rows, hits, receipts = [], [], []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            hits.append(self.path)
            data = FORM if self.path=='/form' else (b'<!doctype html><script id=s></script><img id=i><a id=a>Data</a>' if self.path=='/data' else b'<!doctype html><button id=out>Owned</button>')
            self.send_response(200)
            self.send_header('Content-Type','text/html;charset=utf-8')
            self.send_header('Content-Length',str(len(data)))
            self.send_header('Cache-Control','no-store')
            self.end_headers()
            self.wfile.write(data)

        def do_POST(self):
            size = int(self.headers.get('Content-Length','0'))
            require(size<=1024,'Owned receipt body bound')
            receipts.append(dict(path=self.path,body=self.rfile.read(size).decode(),origin=self.headers.get('Origin')))
            data = b'<!doctype html><p id=out>Received</p>'
            self.send_response(200)
            self.send_header('Content-Type','text/html;charset=utf-8')
            self.send_header('Content-Length',str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    server = ThreadingHTTPServer(('127.0.0.1',0),Handler)
    thread = threading.Thread(target=server.serve_forever)
    thread.start()
    origin = 'http://127.0.0.1:'+str(server.server_port)
    c = McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
    report = dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  scope='Owned actual MCP native dataset-backed fill/click/POST, idle stale refs, poisoning, data-only URLs, fatal independent quotas/fresh recovery, session isolation and2048 deterministic malformed/canonical names. Not independent audit, full UTF16/custom-elements/DOM conformance, hard kernel/global quotas or production isolation.',
                  input_sha256=before,results=rows,HTTP_requests=hits,receipts=receipts,
                  fatal_error=None,cleanup=dict(clean_exit=False))

    def tool(name,**kw):
        return json.loads(c.tool('rook_'+name,kw))

    def ev(source,session=None):
        return tool('evaluate',session=session or sid,source=source)['page']['result']

    def load(html='<!doctype html><button id=out>Fresh</button>',session=None):
        return tool('load',session=session or sid,url=origin+'/owned',html=html)

    def check(name,actual,expected=True):
        row = dict(name=name,actual=actual,expected=expected,correct=actual==expected)
        rows.append(row)
        require(row['correct'],row)
        print(name,'correct',flush=True)

    def ref(result,id):
        return next(n['ref'] for n in result['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)

    def fail_call(name,**kw):
        try:
            tool(name,**kw)
        except McpToolError as error:
            return str(error)
        raise RuntimeError('Native call unexpectedly succeeded: '+name)

    def recover(label):
        load()
        check(label+'-fresh-realm-recovery',ev('JSON.stringify([typeof DOMStringMap,document.getElementById("out").dataset.missing===undefined,6*7])'),'["function",true,42]')

    try:
        c.initialize()
        sid = tool('session_create')['session']
        other = tool('session_create')['session']
        tool('navigate',session=other,url=origin+'/owned')
        ev('globalThis.kept=42;document.documentElement.dataset.owner="other";sessionStorage.setItem("kept","B")',other)
        page = tool('navigate',session=sid,url=origin+'/form')
        tool('fill',session=sid,ref=ref(page,'q'),value='Hello Rook')
        page = tool('snapshot',session=sid)
        tool('click',session=sid,ref=ref(page,'go'))
        check('AI-native-fill-click-dataset-dependent-POST',parse_qs(receipts[-1]['body']),{'q':['Hello Rook'],'tag':['owned:dataset-form:Hello Rook']})
        check('same-origin-receipt-authority',[receipts[-1]['path'],receipts[-1]['origin']],['/receipt',origin])

        page = load('<!doctype html><button id=out onclick="globalThis.clicked=(globalThis.clicked||0)+1">Ready</button><script>setTimeout(()=>document.getElementById("out").dataset.phase="changed",40)</script>')
        old = ref(page,'out')
        time.sleep(.2)  # No intervening page operation may expire the ref for us.
        error = fail_call('click',session=sid,ref=old)
        check('idle-dataset-mutation-rejects-stale-ref',('stale' in error or 'changed' in error) and ev('String(globalThis.clicked||0)')=='0')
        fresh = tool('snapshot',session=sid)
        tool('click',session=sid,ref=ref(fresh,'out'))
        check('fresh-ref-after-idle-data-change-works',ev('String(clicked)'),'1')

        load()
        poisoned = ev('''const n=document.createElement('div');
Object.prototype.get=()=>{throw Error('poisoned inherited Proxy trap')};
Object.prototype.defineProperty=()=>{throw Error('poisoned inherited Proxy trap')};
n.getAttribute=n.setAttribute=n.removeAttribute=()=>{throw Error('poisoned DOM method')};
const d=n.dataset;d.x='owned';JSON.stringify([d.x,Object.keys(d),Object.getOwnPropertyDescriptor(d,'x').value]);''')
        check('private-null-prototype-traps-and-native-target',json.loads(poisoned),['owned',['x'],'owned'])
        tool('navigate',session=sid,url=origin+'/data')
        data = json.loads(ev('''JSON.stringify(['s','i','a'].map(id=>{const n=document.getElementById(id);n.dataset.src='''+json.dumps(origin+'/must-not-request')+''';n.dataset.href='''+json.dumps(origin+'/must-not-request')+''';return [n.getAttribute('src'),n.getAttribute('href'),n.getAttribute('data-src')];}))'''))
        time.sleep(.05)
        check('dataset-URLs-are-data-not-resource-grants',data,[[None,None,origin+'/must-not-request']]*3)
        check('no-data-URL-HTTP-receipt','/must-not-request' not in hits)

        # Every character case uses the same independent ASCII mapping model.
        load()
        ev('globalThis.fuzzNode=document.createElement("div");globalThis.fuzzSeed=2463534242;globalThis.fuzzDone=0')
        source=r'''(()=>{const chars='abAB09-_.:éÄ /=\u0000\t>',d=fuzzNode.dataset;
const next=()=>{fuzzSeed=(Math.imul(fuzzSeed,1664525)+1013904223)>>>0;return fuzzSeed;};
for(let i=0;i<128;i++){let key='f';for(let j=0,n=next()%9;j<n;j++)key+=chars[next()%chars.length];
const badDash=/-[a-z]/.test(key),name='data-'+key.replace(/[A-Z]/g,c=>'-'+c.toLowerCase());
const invalid=/[\u0000\t\n\f\r />=]/.test(name),value='v'+fuzzDone,before=fuzzNode.outerHTML;
let error=null;try{d[key]=value;}catch(e){error=e.name;}
if(badDash||invalid){if(error!==(badDash?'SyntaxError':'InvalidCharacterError')||fuzzNode.outerHTML!==before)throw Error('name/error atomicity');}
else{if(error!==null||d[key]!==value||fuzzNode.getAttribute(name)!==value)throw Error('name roundtrip');delete d[key];if(fuzzNode.hasAttribute(name))throw Error('name delete');}
fuzzDone++;}return String(fuzzDone);})()'''
        for _ in range(16):
            ev(source)
        check('2048-deterministic-name-roundtrip-error-atomicity',ev('String(fuzzDone)'),'2048')

        def quota(label,setup,work,needle,max_batches):
            load()
            ev(setup)
            failure = None
            for index in range(max_batches):
                try:
                    ev(work)
                except McpToolError as error:
                    failure = str(error)
                    break
            check(label+'-fatal-native-budget',failure is not None and needle in failure)
            stale = fail_call('snapshot',session=sid)
            check(label+'-realm-remains-invalid',bool(stale))
            report.setdefault('quota_failures',[]).append(dict(name=label,batches_attempted=index+1,error=failure))
            recover(label)

        quota('attribute-count','globalThis.n=document.createElement("div");globalThis.d=n.dataset;for(let i=0;i<128;i++)d["field"+i]="v";"prepared"','try{d.overflow="x"}catch{};globalThis.afterQuota=true','attribute count limit exceeded',1)
        quota('dataset-output','globalThis.n=document.createElement("div");globalThis.d=n.dataset;d.payload="x".repeat(32768);"prepared"','for(let i=0;i<16;i++)void d.payload;"read"','dataset output budget exceeded',20)
        quota('dataset-key-bytes','globalThis.d=document.createElement("div").dataset;globalThis.longKey="x".repeat(32768);"prepared"','for(let i=0;i<8;i++)void d[longKey];"read"','dataset operation/traversal/key budget exceeded',24)
        quota('dataset-operations','globalThis.d=document.createElement("div").dataset;"prepared"','for(let i=0;i<2048;i++)void d.missing;"read"','dataset operation/traversal/key budget exceeded',40)
        quota('dataset-attribute-visits','globalThis.d=document.createElement("div").dataset;for(let i=0;i<128;i++)d["field"+i]="v";"prepared"','for(let i=0;i<1024;i++)void d.field0;"read"','dataset operation/traversal/key budget exceeded',40)
        quota('dataset-value-argument','globalThis.d=document.createElement("div").dataset;"prepared"','try{d.value="x".repeat(65537)}catch{};globalThis.afterQuota=true','dataset argument limit exceeded',1)
        check('other-session-survives-native-quota-retirement',json.loads(ev('JSON.stringify([kept,document.documentElement.dataset.owner,sessionStorage.getItem("kept")])',other)),[42,'other','B'])
        tool('session_close',session=sid)
        tool('session_close',session=other)
    except Exception as error:
        report['fatal_error'] = str(error)
        raise
    finally:
        try:
            c.close()
            report['cleanup']['clean_exit'] = c.proc.returncode==0
        finally:
            server.shutdown()
            server.server_close()
            thread.join()
            report['inputs_unchanged'] = pins()==before
            out = ROOT/args.output
            out.parent.mkdir(parents=True,exist_ok=True)
            out.write_text(json.dumps(report,indent=2)+'\n')
    require(report['inputs_unchanged'] and report['cleanup']['clean_exit'],'Dataset input/cleanup gate')
    require(len(rows)==27,'Dataset authority inventory changed')
    print(dict(checks=len(rows),fuzz_samples=2048),flush=True)


if __name__ == '__main__':
    main()
