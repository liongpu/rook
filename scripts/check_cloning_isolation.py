#!/usr/bin/env python3
"""Owned MCP clone/adoption/native authority, state and resource recovery gates."""
import argparse
import datetime
import hashlib
import json
from pathlib import Path
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit
sys.dont_write_bytecode = True
from mcp_client import McpClient, McpToolError
from check_dom_capacity import CAPACITY_MANIFEST, body as capacity_body
ROOT = Path(__file__).resolve().parents[1]
FORM = b'<!doctype html><title>Owned cloning</title><form id=f method=post action=/receipt data-owner=owned><input id=q name=q><input id=tag name=tag type=hidden><button id=go>Send</button></form><p id=out>Fresh</p>'


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('rook')
    parser.add_argument('--output',default='reports/latest/cloning-isolation.json')
    args = parser.parse_args()
    binary = Path(args.rook).resolve()
    limit = json.loads(CAPACITY_MANIFEST.read_text())['node_limit']
    paths = [Path(__file__),ROOT/'scripts/mcp_client.py',ROOT/'scripts/check_dom_capacity.py',CAPACITY_MANIFEST,ROOT/'benchmarks/fixtures/images/checker.png',binary,binary.parent/'rook-worker']
    pins = lambda: {str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    before = pins()
    rows, hits, receipts, quota_failures = [], [], [], []
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*_):
            pass
        def reply(self,data,mime='text/html;charset=utf-8'):
            self.send_response(200)
            self.send_header('Content-Type',mime)
            self.send_header('Content-Length',str(len(data)))
            self.send_header('Cache-Control','no-store')
            self.end_headers()
            try:
                self.wfile.write(data)
            except (BrokenPipeError,ConnectionResetError):
                pass
        def do_GET(self):
            path = urlsplit(self.path).path
            hits.append(self.path)
            if path=='/capacity':
                self.reply(capacity_body(limit, limit))
            elif path=='/active-detached.png':
                self.reply((ROOT/'benchmarks/fixtures/images/checker.png').read_bytes(),'image/png')
            elif path in ['/slow-classic.js','/slow-module.mjs']:
                time.sleep(.18)
                self.reply(b'globalThis.movedRan=true;fetch("/forbidden-after-move");','text/javascript;charset=utf-8')
            elif path=='/tla-module.mjs':
                self.reply(b'document.getElementById("out").dataset.started="yes";await new Promise(r=>globalThis.releaseStartedModule=r);await fetch("/started-module-completed");document.getElementById("out").dataset.finished="yes";','text/javascript;charset=utf-8')
            elif path=='/started-module-completed':
                self.reply(b'{}','application/json')
            else:
                self.reply(FORM)
        def do_POST(self):
            size = int(self.headers.get('Content-Length','0'))
            require(0<=size<=2048,'Owned receipt body bound')
            receipts.append(dict(path=self.path,body=self.rfile.read(size).decode(),origin=self.headers.get('Origin')))
            self.reply(b'<!doctype html><p id=out>Received</p>')
    server = ThreadingHTTPServer(('127.0.0.1',0),Handler)
    thread = threading.Thread(target=server.serve_forever)
    thread.start()
    origin = 'http://127.0.0.1:'+str(server.server_port)
    c = McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
    report = dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Owned actual native clone-backed AI fill/click/POST, idle refs, getter poisoning, inactive Document cookie/form/resource/CSP boundaries, late classic/module adoption and already-started TLA continuation, independent fatal clone/adoption budgets, session isolation and fresh recovery. No complete origin/windows/DOM/WebIDL, atomic RSS, sustained fuzz/audit or production proof.',input_sha256=before,results=rows,HTTP_requests=hits,receipts=receipts,quota_failures=quota_failures,fatal_error=None,cleanup=dict(clean_exit=False))
    def tool(name,**kw):
        return json.loads(c.tool('rook_'+name,kw))
    def ev(source,session=None):
        return tool('evaluate',session=session or sid,source=source)['page']['result']
    def nav(path='/owned',session=None):
        return tool('navigate',session=session or sid,url=origin+path)
    def data(source):
        return json.loads(ev('JSON.stringify((()=>{'+source+'})())'))
    def check(name,actual,expected=True):
        row = dict(name=name,actual=actual,expected=expected,correct=actual==expected)
        rows.append(row)
        require(row['correct'],row)
        print(name,'correct',flush=True)
    def ref(page,id):
        return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
    def failure(name,**kw):
        try:
            tool(name,**kw)
        except McpToolError as e:
            return str(e)
        raise RuntimeError('Expected native failure: '+name)
    def settle(ms=300):
        return tool('wait',session=sid,selector='[data-never-present]',timeout_ms=ms)
    def quota(label,setup,work,needle,batches=1,path='/owned'):
        nav(path)
        if setup:
            for source in ([setup] if isinstance(setup,str) else setup):
                ev(source)
        caught = None
        for index in range(batches):
            try:
                ev(work)
            except McpToolError as e:
                caught = str(e)
                break
        check(label+'-fatal-native-budget',caught is not None and needle in caught)
        check(label+'-retired-realm-cannot-snapshot',bool(failure('snapshot',session=sid)))
        quota_failures.append(dict(name=label,batches=index+1,error=caught))
        nav()
        check(label+'-fresh-navigation-recovers',ev('String(document.getElementById("out").textContent)'),'Fresh')
    try:
        c.initialize()
        sid = tool('session_create')['session']
        other = tool('session_create')['session']
        nav(session=other)
        ev('globalThis.kept=42;sessionStorage.setItem("kept","B");document.cookie="clone_kept=B;path=/"',other)
        page = nav('/form')
        ev('''globalThis.originalHits=0;globalThis.cloneHits=0;const source=document.getElementById('f');source.addEventListener('submit',()=>originalHits++);const copy=source.cloneNode(true);copy.id='copy';copy.querySelector('#q').id='copy-q';copy.querySelector('#tag').id='copy-tag';copy.querySelector('#go').id='copy-go';copy.addEventListener('submit',()=>{cloneHits++;copy.querySelector('#copy-tag').value=copy.dataset.owner+':'+originalHits+':'+cloneHits;});document.body.append(copy);''')
        page = tool('snapshot',session=sid)
        tool('fill',session=sid,ref=ref(page,'copy-q'),value='Hello Rook')
        page = tool('snapshot',session=sid)
        tool('click',session=sid,ref=ref(page,'copy-go'))
        check('native-AI-cloned-form-fill-click-POST',parse_qs(receipts[-1]['body']),{'q':['Hello Rook'],'tag':['owned:0:1']})
        check('cloned-form-retains-origin-authority',[receipts[-1]['path'],receipts[-1]['origin']],['/receipt',origin])
        page = tool('load',session=sid,html='<!doctype html><button id=out>Original</button><script>globalThis.clicked=0;document.getElementById("out").onclick=()=>clicked++;setTimeout(()=>{const c=document.getElementById("out").cloneNode(true);c.id="copy";document.body.append(c)},40)</script>')
        old = ref(page,'out')
        time.sleep(.2)
        error = failure('click',session=sid,ref=old)
        check('idle-clone-insertion-revokes-old-ref',('stale' in error or 'changed' in error) and ev('String(clicked)')=='0')
        page = tool('snapshot',session=sid)
        tool('click',session=sid,ref=ref(page,'out'))
        check('fresh-native-ref-after-clone-is-usable',ev('String(clicked)'),'1')
        tool('click',session=sid,ref=ref(tool('snapshot',session=sid),'copy'))
        check('cloned-button-does-not-inherit-handler',ev('String(clicked)'),'1')
        nav()
        check('clone-reads-native-data-not-poisoned-getters',data('''const n=document.createElement('button');n.dataset.owner='owned';n.textContent='Native';let called=0;const clone=Node.prototype.cloneNode;Object.defineProperty(n,'childNodes',{get(){called++;throw 1}});Object.defineProperty(n,'attributes',{get(){called++;throw 2}});Object.defineProperty(n,'nodeType',{get(){called++;throw 3}});Object.defineProperty(n,'ownerDocument',{get(){called++;throw 4}});n.getAttribute=()=>{called++;throw 5};const c=Reflect.apply(clone,n,[true]);return [called,c.dataset.owner,c.textContent,c.ownerDocument===document];'''),[0,'owned','Native',True])
        nav()
        check('inactive-document-cannot-write-active-cookie-or-title',data('''document.cookie='clone_owner=A;path=/';const d=document.cloneNode(true);d.cookie='clone_owner=forged;path=/';d.title='Inactive';Object.defineProperty(d,'URL',{value:'https://forged.invalid/'});const n=d.createElement('input');return [document.cookie.includes('clone_owner=A'),d.cookie,d.defaultView,document.title,d.title,n.ownerDocument===d];'''),[True,'',None,'Owned cloning','Inactive',True])
        nav()
        outcome = data('''const d=document.cloneNode(true),base='''+json.dumps(origin)+''';const s=d.createElement('script');s.src=base+'/forbidden-script';d.body.append(s);const i=d.createElement('img');i.src=base+'/forbidden-image';d.body.append(i);const l=d.createElement('link');l.rel='stylesheet';l.href=base+'/forbidden-style';d.head.append(l);const f=d.getElementById('f');f.action=base+'/forbidden-form';f.requestSubmit();return [d.isConnected,s.isConnected,s.ownerDocument===d,i.complete,typeof d.defaultView];''')
        settle(120)
        check('inactive-connected-document-creates-no-resource-or-form-IO',not any('/forbidden-' in x for x in hits) and not any('/forbidden-' in r['path']for r in receipts))
        check('inactive-tree-is-connected-but-has-no-active-document',outcome[:3],[True,True,True])
        report['inactive_resource_observation'] = outcome
        nav()
        ev('globalThis.activeImage=new Image();activeImage.onload=()=>document.getElementById("out").dataset.image="ready";activeImage.src='+json.dumps(origin+'/active-detached.png'))
        check('detached-image-in-active-document-still-loads',tool('wait',session=sid,selector='#out[data-image=ready]',timeout_ms=1000)['condition_met'])
        check('active-detached-image-retains-decode-and-owner',data('return [activeImage.isConnected,activeImage.ownerDocument===document,activeImage.complete,activeImage.naturalWidth>0,activeImage.naturalHeight>0];'),[False,True,True,True,True])
        check('active-detached-image-actual-HTTP-receipt',hits.count('/active-detached.png'),1)
        nav()
        check('inactive-CSP-does-not-disable-active-document',data('''const d=document.cloneNode(true),m=d.createElement('meta');m.setAttribute('http-equiv','content-security-policy');m.setAttribute('content',"script-src 'none'");d.head.append(m);const s=document.createElement('script');s.textContent='globalThis.activeStillRuns=1';document.body.append(s);return [globalThis.activeStillRuns,m.getAttribute('http-equiv')];'''),[1,'content-security-policy'])
        nav()
        check('adopted-CSP-still-enforces-active-policy',data('''const d=document.cloneNode(true),m=d.createElement('meta');m.setAttribute('http-equiv','content-security-policy');m.setAttribute('content',"script-src 'none'");d.head.append(m);document.head.append(m.cloneNode());const s=document.createElement('script');s.textContent='globalThis.policyEscaped=1';document.body.append(s);return typeof policyEscaped;'''),'undefined')
        for kind,path,ordered in [('classic','/slow-classic.js',False),('ordered-classic','/slow-classic.js',True),('module','/slow-module.mjs',False),('ordered-module','/slow-module.mjs',True)]:
            nav()
            source='''globalThis.inactive=document.cloneNode(true);globalThis.loads=0;globalThis.errors=0;globalThis.moving=document.createElement('script');moving.onload=()=>loads++;moving.onerror=()=>errors++;'''
            if 'module' in kind:
                source += "moving.type='module';"
            if ordered:
                source += 'moving.async=false;'
            source += 'moving.src='+json.dumps(origin+path+'?case='+kind)+';document.body.append(moving);inactive.body.append(moving);"moved"'
            ev(source)
            settle(350)
            check(kind+'-late-reply-cannot-execute-after-document-change',data('return [typeof movedRan,loads,errors,moving.ownerDocument===inactive];'),['undefined',0,0,True])
        check('late-script-code-cannot-initiate-followup-fetch','/forbidden-after-move' not in hits)
        nav()
        ev('globalThis.inactive=document.cloneNode(true);globalThis.startedModule=document.createElement("script");startedModule.type="module";startedModule.src='+json.dumps(origin+'/tla-module.mjs')+';document.body.append(startedModule)')
        check('module-execution-has-started-before-adoption',tool('wait',session=sid,selector='#out[data-started=yes]',timeout_ms=1000)['condition_met'])
        ev('inactive.body.append(startedModule);releaseStartedModule();"released"')
        check('already-started-TLA-continues-with-original-realm',tool('wait',session=sid,selector='#out[data-finished=yes]',timeout_ms=1000)['condition_met'])
        check('already-started-TLA-keeps-its-original-Fetch-authority',hits.count('/started-module-completed'),1)
        quota('clone-node-capacity',None,'try{document.getElementById("tail").cloneNode()}catch{};globalThis.afterQuota=true','DOM node limit exceeded',path='/capacity')
        quota('clone-native-string-accounting','globalThis.subject=document.createElement("div");subject.textContent="X".repeat(60000);"ready"','for(let i=0;i<8;i++)try{subject.cloneNode(true)}catch{};"copied"','DOM allocation limit exceeded',16)
        quota('clone-form-state-work','globalThis.subject=document.createElement("input");for(let i=0;i<4096;i++)document.createElement("i");"ready"','for(let i=0;i<64;i++)try{subject.cloneNode()}catch{};"copied"','DOM clone/adoption work budget exceeded',24)
        quota('adoption-traversal-work',['globalThis.inactive=document.cloneNode(true);globalThis.destination=inactive.body;globalThis.subject=document.createElement("div");"ready"']+['for(let i=0;i<128;i++)subject.append(document.createElement("i"));"ready"']*32,'for(let i=0;i<8;i++){destination.append(subject);document.body.append(subject)};"moved"','DOM clone/adoption work budget exceeded',128)
        check('other-session-survives-all-clone-retirements',json.loads(ev('JSON.stringify([kept,sessionStorage.getItem("kept"),document.cookie.includes("clone_kept=B")])',other)),[42,'B',True])
        check('owned-only-HTTP-no-forbidden-script-followups',not any('/forbidden-' in x for x in hits))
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
            report['inputs_unchanged'] = before==pins()
            out = ROOT/args.output
            out.parent.mkdir(parents=True,exist_ok=True)
            out.write_text(json.dumps(report,indent=2)+'\n')
    require(report['inputs_unchanged'] and report['cleanup']['clean_exit'],'Cloning input/cleanup gate')
    require(len(quota_failures)==4,'Four distinct native quota gates required')
    print(dict(checks=len(rows),fatal_quota_cases=len(quota_failures)),flush=True)


if __name__=='__main__':
    main()
