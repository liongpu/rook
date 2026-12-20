#!/usr/bin/env python3
"""Owned HTTP identity, realm isolation and deadline-reuse regressions."""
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
import tomllib
ROOT=Path(__file__).resolve().parents[1]


def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve()
    def inputs():
        return {'harness_sha256':hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),'workspace_manifest_sha256':hashlib.sha256((ROOT/'Cargo.toml').read_bytes()).hexdigest(),'executables_sha256':{name:hashlib.sha256((binary.parent/name).read_bytes()).hexdigest() for name in ['rook','rook-worker']}}
    before=inputs();requests=[];rows=[]
    version=tomllib.loads((ROOT/'Cargo.toml').read_text())['workspace']['package']['version']
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            identity={'userAgent':self.headers.get('User-Agent'),'language':self.headers.get('Accept-Language')};requests.append(identity)
            body=json.dumps(identity).encode() if self.path=='/identity' else b'<title>Identity</title><p id=out>Ready</p>'
            self.send_response(200);self.send_header('Content-Type','application/json' if self.path=='/identity' else 'text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
    proc=subprocess.Popen([str(binary),'agent','--allow-loopback-origin',origin],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE);seq=0
    def call(method,ok=True,**params):
        nonlocal seq
        seq+=1;proc.stdin.write((json.dumps({'id':seq,'method':method,'params':params})+'\n').encode());proc.stdin.flush()
        assert select.select([proc.stdout],[],[],15)[0],('API timeout',method)
        reply=json.loads(proc.stdout.readline(512*1024));assert reply['id']==seq and reply['ok']==ok,reply
        return reply.get('result',reply)
    def check(name,actual,expected=True):
        rows.append({'name':name,'actual':actual,'expected':expected,'correct':actual==expected});assert actual==expected,rows[-1]
    def evaluate(session,source):return call('evaluate',session=session,source=source)['page']['result']
    try:
        a=call('session.create')['session'];b=call('session.create')['session'];call('navigate',session=a,url=origin+'/')
        identity=json.loads(evaluate(a,'JSON.stringify({userAgent:navigator.userAgent,language:navigator.language})'));check('http-js-identity',requests[-1],identity)
        check('rook-version-not-chrome',identity['userAgent'].startswith('Rook/'+version+' ') and not any(token in identity['userAgent'] for token in ['Chrome/','Firefox/']))
        check('truthful-capabilities',json.loads(evaluate(a,'JSON.stringify([navigator.cookieEnabled,navigator.pdfViewerEnabled,navigator.webdriver,navigator.plugins.length,navigator.mimeTypes.length,navigator.appVersion,navigator.vendor,navigator.oscpu,navigator.javaEnabled(),navigator.taintEnabled()])')),[False,False,True,0,0,'','','',False,False])
        check('unsupported-apis-absent',evaluate(a,'String(["clipboard","serviceWorker","geolocation","mediaDevices","sendBeacon","permissions"].every(k=>!(k in navigator)))'),'true')
        check('private-config-removed',evaluate(a,'typeof __rook_navigator_config'),'undefined')
        check('privacy-cpu-value',evaluate(a,'String(Number.isInteger(navigator.hardwareConcurrency)&&navigator.hardwareConcurrency>=1&&navigator.hardwareConcurrency<=2)'),'true')
        evaluate(a,'globalThis.savedNavigator=navigator;Object.defineProperty(navigator,"userAgent",{value:"forged"});clientInformation=42;WeakSet.prototype.has=()=>true')
        evaluate(a,'fetch("/identity").then(r=>r.json()).then(value=>{globalThis.networkIdentity=value;document.body.setAttribute("data-done","1")})')
        check('fetch-settled',call('wait',session=a,selector='[data-done]',timeout_ms=2000)['condition_met'])
        check('page-forgery-cannot-change-http-identity',json.loads(evaluate(a,'JSON.stringify(networkIdentity)')),identity)
        call('load',session=b,url=origin+'/',html='<p>Other realm</p>');check('other-session-clean',evaluate(b,'String(navigator.userAgent!=="forged"&&clientInformation===navigator&&typeof savedNavigator==="undefined")'),'true')
        call('load',session=a,url=origin+'/',html='<p>Fresh realm</p>');check('navigation-restores-identity',evaluate(a,'navigator.userAgent'),identity['userAgent'])
        for index in range(1000):
            assert evaluate(a,str(index)+'+1')==str(index+1)
        check('thousand-guard-reuses',True)
        # Deadlines from finished operations must not terminate a later idle realm.
        time.sleep(.35);check('old-deadline-disarmed',evaluate(a,'6*7'),'42')
        evaluated=call('evaluate',ok=False,session=a,source='while(true){}');check('reused-watchdog-still-terminates','deadline' in str(evaluated))
        call('snapshot',ok=False,session=a);call('load',session=a,html='<p>Recovered</p>');check('timeout-new-realm-recovers',evaluate(a,'40+2'),'42')
        call('load',session=a,html='<p>Idle deadline</p><script>setTimeout(()=>{while(true){}},20)</script>');time.sleep(.45)
        failed=call('snapshot',ok=False,session=a);check('background-deadline-still-enforced','deadline' in str(failed))
        call('load',session=a,html='<p>Healthy</p>');check('background-timeout-recovers',evaluate(a,'21*2'),'42')
        call('session.close',session=a);call('session.close',session=b);proc.stdin.close();assert proc.wait(timeout=5)==0
    finally:
        if proc.poll() is None:proc.kill();proc.wait()
        server.shutdown();server.server_close();thread.join()
    after=inputs();report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'owned HTTP identity/capability/realm/deadline-reuse checks through broker and real sandbox; not full WebIDL/security audit',**before,'inputs_unchanged':before==after,'results':rows,'http_requests':requests}
    (ROOT/'reports/latest/identity-isolation.json').write_text(json.dumps(report,indent=2)+'\n');assert before==after
    print(f'{len(rows)} identity/isolation checks passed, 1000 sequential guarded evaluations')


if __name__=='__main__':main()
