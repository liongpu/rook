#!/usr/bin/env python3
"""Namespace authority stays native across forged properties/prototypes and IO."""
import datetime
import hashlib
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
import json
from pathlib import Path
import select
import subprocess
import sys
import threading
import time
ROOT=Path(__file__).resolve().parents[1]


def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve();hits=[];rows=[]
    def inputs():return {'harness_sha256':hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),'executables_sha256':{n:hashlib.sha256((binary.parent/n).read_bytes()).hexdigest() for n in ['rook','rook-worker']}}
    before=inputs()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            hits.append(self.path)
            body=b'{"safe":true}' if self.path=='/safe.json' else b'globalThis.allowedNamespaceScript=1;document.body.setAttribute("data-ns-allowed","1")'
            self.send_response(200);self.send_header('Content-Type','application/json' if self.path=='/safe.json' else 'text/javascript');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
    proc=subprocess.Popen([str(binary),'agent','--allow-loopback-origin',origin],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE);seq=0
    def call(method,ok=True,**params):
        nonlocal seq
        seq+=1;proc.stdin.write((json.dumps({'id':seq,'method':method,'params':params})+'\n').encode());proc.stdin.flush();assert select.select([proc.stdout],[],[],15)[0],('timeout',method)
        reply=json.loads(proc.stdout.readline(512*1024));assert reply['id']==seq and reply['ok']==ok,reply;return reply.get('result',reply)
    def check(name,actual,expected=True):rows.append({'name':name,'actual':actual,'expected':expected,'correct':actual==expected});assert actual==expected,rows[-1]
    def ev(source):return call('evaluate',session=session,source=source)
    def result(source):return ev(source)['page']['result']
    def load(html='<p>Namespace authority</p>'):return call('load',session=session,url=origin+'/doc',html=html)
    def ref(page,name):return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==name)
    try:
        session=call('session.create')['session'];load()
        page=ev('const s=document.createElementNS("http://www.w3.org/2000/svg","script");s.setAttribute("href","/blocked-svg.js");s.setAttribute("src","/blocked-svg-src.js");s.textContent="globalThis.foreignExecuted=1";Object.setPrototypeOf(s,HTMLElement.prototype);Object.defineProperty(s,"namespaceURI",{value:"http://www.w3.org/1999/xhtml"});document.head.append(s);String(typeof foreignExecuted)')
        check('forged-svg-script-not-executed',page['page']['result'],'undefined');check('foreign-script-warning',any('Foreign script' in w for w in page['page']['warnings']));time.sleep(.15);check('forged-svg-script-no-network',hits,[])
        load();check('unknown-namespace-script-blocked',result('const s=document.createElementNS("urn:test","script");s.textContent="globalThis.foreignExecuted=1";document.head.append(s);typeof foreignExecuted'),'undefined')
        load();check('namespaced-script-src-does-not-load',result('const s=document.createElement("script");s.setAttributeNS("urn:spoof","src","/blocked-ns.js");s.textContent="globalThis.safeInline=1";document.head.append(s);String(safeInline)'),'1');check('namespaced-src-no-network',hits,[])
        load();ev('const s=document.createElement("script");s.setAttributeNS("urn:spoof","src","/blocked-ns.js");s.src="/allowed.js";document.head.append(s)');check('null-namespace-src-reflection-works',call('wait',session=session,selector='[data-ns-allowed]',timeout_ms=2000)['condition_met']);check('only-authorized-html-script-loaded',hits,['/allowed.js'])
        load();check('foreign-base-cannot-rebase-document',result('const b=document.createElementNS("http://www.w3.org/2000/svg","base");b.setAttribute("href","http://169.254.169.254/");document.head.prepend(b);document.baseURI'),origin+'/doc')
        ev('fetch("/safe.json").then(r=>r.json()).then(value=>{globalThis.safeFetch=value;document.body.setAttribute("data-safe-fetch","1")})');check('safe-fetch-settled',call('wait',session=session,selector='[data-safe-fetch]',timeout_ms=2000)['condition_met']);check('safe-fetch-result',result('JSON.stringify(safeFetch)'),'{"safe":true}');check('foreign-base-did-not-change-request-origin',hits,['/allowed.js','/safe.json'])
        load();check('foreign-or-namespaced-meta-does-not-set-html-CSP',result('const a=document.createElementNS("http://www.w3.org/2000/svg","meta"),b=document.createElement("meta");a.setAttribute("http-equiv","content-security-policy");a.setAttribute("content","script-src none");b.setAttributeNS("urn:spoof","http-equiv","content-security-policy");b.setAttribute("content","script-src none");document.head.append(a,b);String(eval("42"))'),'42')
        load();page=ev('const x=document.createElementNS("http://www.w3.org/2000/svg","input");x.id="foreign-input";Object.setPrototypeOf(x,HTMLElement.prototype);Object.defineProperty(x,"namespaceURI",{value:"http://www.w3.org/1999/xhtml"});document.body.append(x)');node=next(n for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')=='foreign-input');check('snapshot-namespace-is-native',node['namespace'],'http://www.w3.org/2000/svg');rejected=call('fill',ok=False,session=session,ref=node['ref'],value='forged');check('native-fill-rejects-foreign-control','invalid fill target' in str(rejected))
        load('<a id=link>Link</a>');page=ev('document.getElementById("link").setAttributeNS("urn:spoof","href","/blocked-link")');clicked=call('click',session=session,ref=ref(page,'link'));check('namespaced-href-does-not-navigate',clicked['navigations'],[])
        load('<svg><script href="/blocked-parser.js">globalThis.parserForeign=1</script></svg><script>globalThis.parserHtml=1</script>');check('parser-namespace-transition-keeps-html-execution',result('JSON.stringify([typeof parserForeign,parserHtml])'),'["undefined",1]')
        load();failed=call('evaluate',ok=False,session=session,source='try{document.createElementNS("u".repeat(4097),"x")}catch{}')
        check('namespace-size-quota-is-fatal','namespace/name limit exceeded' in str(failed));call('snapshot',ok=False,session=session);load();check('quota-realm-recovers',result('6*7'),'42')
        page=load('<button id=idle>Go</button><script>setTimeout(()=>document.getElementById("idle").setAttributeNS("urn:extra","id","shadow"),100)</script>');old=ref(page,'idle');time.sleep(.25);rejected=call('click',ok=False,session=session,ref=old);check('idle-namespaced-mutation-invalidates-ref','stale' in str(rejected) or 'changed' in str(rejected));fresh=call('snapshot',session=session);check('namespaced-id-did-not-change-native-id',any(n['attributes'].get('id')=='idle' for n in fresh['page']['snapshot']['nodes']))
        check('no-forbidden-probe-request',hits,['/allowed.js','/safe.json']);call('session.close',session=session);proc.stdin.close();assert proc.wait(timeout=5)==0
    finally:
        if proc.poll() is None:proc.kill();proc.wait()
        server.shutdown();server.server_close();thread.join()
    after=inputs();assert before==after;report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'owned real broker/sandbox namespace identity, script/base/CSP/form authority, quota and idle-ref checks; foreign scripts blocked explicitly, not SVG execution conformance',**before,'inputs_unchanged':True,'http_requests':hits,'results':rows};(ROOT/'reports/latest/namespaces-isolation.json').write_text(json.dumps(report,indent=2)+'\n');print(f'{len(rows)} namespace authority checks passed')


if __name__=='__main__':main()
