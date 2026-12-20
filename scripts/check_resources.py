#!/usr/bin/env python3
"""Owned HTTP script-order/CORS/SRI/resource bounds and real timer/AI checks."""
import base64
import gzip
import hashlib
import json
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer

ROOT=Path(__file__).resolve().parents[1]
CODE=b'globalThis.loaded=(globalThis.loaded||0)+1;'


def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve()
    requests=[]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            requests.append((self.server.server_port,self.path,self.headers.get('Origin'),self.headers.get('Cookie')))
            status=200;headers={'Content-Type':'text/javascript; charset=utf-8'};body=CODE
            if self.path=='/blocking.js':body=b"trace.push('blocking:'+!!document.getElementById('later'));trace.push('self:'+document.currentScript.id);queueMicrotask(()=>trace.push('micro:'+document.currentScript.id));console.log('external');"
            elif self.path=='/defer.js':body=b"trace.push('defer:'+!!document.getElementById('later')+':'+document.readyState);"
            elif self.path=='/wrong-mime':headers['Content-Type']='text/html'
            elif self.path=='/missing':status=404
            elif self.path=='/large':body=b'x'*(2*1024*1024+1)
            elif self.path=='/gzip-large':body=gzip.compress(b'x'*(2*1024*1024+1));headers['Content-Encoding']='gzip'
            elif self.path=='/budget':body=CODE+b'/*'+b'x'*(1700*1024)+b'*/'
            elif self.path=='/private-redirect':status=302;headers['Location']='http://169.254.169.254/latest/meta-data/'
            elif self.path=='/redirect':status=302;headers['Location']=primary+'/echo'
            if self.path in ['/wild','/corp-cors']:headers['Access-Control-Allow-Origin']='*'
            if self.path in ['/echo','/redirect']:
                headers['Access-Control-Allow-Origin']=self.headers.get('Origin','null');headers['Access-Control-Allow-Credentials']='true'
            if self.path in ['/corp','/corp-cors']:headers['Cross-Origin-Resource-Policy']='same-origin'
            self.send_response(status)
            for name,value in headers.items():self.send_header(name,value)
            self.send_header('Content-Length',str(len(body)));self.end_headers()
            try:self.wfile.write(body)
            except (BrokenPipeError,ConnectionResetError):pass
    servers=[ThreadingHTTPServer(('127.0.0.1',0),Handler) for _ in range(2)]
    threads=[threading.Thread(target=s.serve_forever,daemon=True) for s in servers]
    for thread in threads:thread.start()
    primary,other=[f'http://127.0.0.1:{s.server_port}' for s in servers]
    capabilities=['--allow-loopback-origin',primary,'--allow-loopback-origin',other]
    count=0
    try:
        with tempfile.TemporaryDirectory(prefix='rook-resources-') as temp:
            path=Path(temp)/'page.json'
            def page(html,source='',ok=True,wait=0,url=None,**extra):
                nonlocal count
                path.write_text(json.dumps({'html':html,'url':url or primary+'/','source':source,**extra}))
                args=[str(binary),'page',str(path),*capabilities]
                if wait:args+=['--wait-ms',str(wait)]
                process=subprocess.run([*args,'--json'],capture_output=True,text=True,timeout=25)
                response=json.loads(process.stdout)
                assert response['ok'] is ok and (process.returncode==0) is ok,(response,process.stderr)
                count+=1;return response
            html='''<head><script id=start>globalThis.trace=['inline:'+document.currentScript.id];document.addEventListener('DOMContentLoaded',()=>trace.push('ready:'+document.readyState));window.addEventListener('load',()=>trace.push('load:'+document.readyState));console.log('before');</script><script id=block src=/blocking.js onload="trace.push('external-load')"></script><script>trace.push('after-block')</script><script defer src=/defer.js></script></head><body><p id=later>Later</p><script>trace.push('body');console.log('after')</script>'''
            result=page(html,'JSON.stringify(trace)')
            assert json.loads(result['result'])==['inline:start','blocking:false','self:block','micro:block','external-load','after-block','body','defer:true:interactive','ready:interactive','load:complete'],result
            assert result['console']==['before','external','after']
            assert 'resource_request' not in result,'incomplete document published'
            result=page('<base href="/folder/"><script src="../code.js"></script>','JSON.stringify({loaded,base:document.baseURI})')
            assert json.loads(result['result'])=={'loaded':1,'base':primary+'/folder/'}
            def script(url,attributes='',expected=1):
                result=page(f'<script src="{url}" {attributes}></script>','String(globalThis.loaded||0)')
                assert result['result']==str(expected),result
                if expected==0:assert any('External script failed' in warning for warning in result['warnings']),result
                return result
            script(primary+'/code.js','type=application/ecmascript')
            script(other+'/code.js')
            script(other+'/code.js','crossorigin',0)
            script(other+'/wild','crossorigin')
            script(other+'/wild','crossorigin=use-credentials',0)
            script(other+'/echo','crossorigin=use-credentials')
            script(other+'/corp','',0)
            script(other+'/corp-cors','crossorigin')
            script(other+'/redirect','crossorigin')
            assert any(port==servers[0].server_port and target=='/echo' and origin=='null' for port,target,origin,_ in requests),'CORS redirect Origin was not tainted'
            good=base64.b64encode(hashlib.sha256(CODE).digest()).decode()
            strong=base64.b64encode(hashlib.sha512(CODE).digest()).decode()
            script(primary+'/code.js',f'integrity="sha256-{good}"')
            script(primary+'/code.js','integrity="sha256-bm8="',0)
            script(primary+'/code.js',f'integrity="sha256-{good} sha512-bm8="',0)
            script(primary+'/code.js',f'integrity="sha256-bm8= sha512-{strong}"')
            script(other+'/wild',f'integrity="sha256-{good}"',0)
            script(other+'/wild',f'crossorigin integrity="sha256-{good}"')
            for route in ['/wrong-mime','/missing','/large','/gzip-large','/private-redirect']:script(primary+route,'',0)
            before=len(requests)
            result=page(f'<script src="{primary}/code.js"></script>','String(globalThis.loaded||0)',url='https://127.0.0.1/')
            assert result['result']=='0' and 'mixed-content' in str(result['warnings']) and len(requests)==before
            before=len(requests)
            result=page('<meta http-equiv=Content-Security-Policy content="script-src none"><script src=/code.js></script>','String(globalThis.loaded||0)')
            assert result['result']=='0' and len(requests)==before
            result=page('<script src=/missing onerror="globalThis.failed=true"></script><p>Continued</p>','String(failed)')
            assert result['result']=='true' and result['snapshot']['text']=='Continued'
            page('<script src=/code.js></script>'*17,ok=False)
            result=page('<script src=/budget></script>'*5,'String(globalThis.loaded||0)')
            assert result['result']=='4' and any('budget' in w for w in result['warnings']),result
            page('<p>safe</p>',ok=False,resource_reply={'token':999,'source':'globalThis.pwned=true','error':None})
            result=page('''<script>globalThis.order=['script'];queueMicrotask(()=>order.push('micro'));setTimeout((a,b)=>order.push(a+b),0,'timer',7);document.addEventListener('DOMContentLoaded',()=>order.push('ready'));window.addEventListener('load',()=>order.push('load'));</script>''','JSON.stringify(order)')
            assert json.loads(result['result'])==['script','micro','ready','load','timer7'],result
            result=page('''<p id=out>Waiting</p><script>const canceled=setTimeout(()=>{throw new Error('not canceled')},0);clearInterval(canceled);globalThis.n=0;const id=setInterval(()=>{if(++n===3){clearTimeout(id);document.getElementById('out').textContent='Done'}},2);Date.now=()=>Number.MAX_VALUE;setTimeout('globalThis.fromString=11',5);</script>''','JSON.stringify({n,fromString,text:document.getElementById("out").textContent})',wait=50)
            assert json.loads(result['result'])=={'n':3,'fromString':11,'text':'Done'},result
            result=page('<button id=b>Go</button><script>queueMicrotask(()=>{throw new Error("micro-failed")});setTimeout(()=>{throw new Error("timer-failed")},0);document.getElementById("b").addEventListener("click",()=>{throw new Error("listener-failed")});document.getElementById("b").click();globalThis.after=true;</script>','String(after)')
            assert result['result']=='true' and all(name in str(result['warnings']) for name in ['micro-failed','timer-failed','listener-failed']),result
            result=page('<script>setTimeout("globalThis.escaped=true",0);setTimeout(()=>{try{new WebAssembly.Module(new Uint8Array([0,97,115,109,1,0,0,0]))}catch(e){globalThis.wasmBlocked=true}},0)</script><meta http-equiv=Content-Security-Policy content="script-src none">','JSON.stringify({escaped:typeof escaped,wasmBlocked})')
            assert json.loads(result['result'])=={'escaped':'undefined','wasmBlocked':True} and 'Uncaught task error' in str(result['warnings']),result
            page('<p>safe</p>','eval("globalThis.escaped=true")',scripts_allowed=False,ok=False)
            result=page('<p>safe</p>',"document.title='Trusted';document.title",scripts_allowed=False)
            assert result['result']=='Trusted'
            page('<script>for(let i=0;i<129;i++)setTimeout(()=>{},100000)</script>',ok=False)
            page('<script>setTimeout(()=>{while(true){}},0)</script>',ok=False)
            page('<script>queueMicrotask(()=>{while(true){}})</script>',ok=False)
        process=subprocess.Popen([str(binary),'agent',*capabilities],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
        def call(method,params=None,ok=True):
            nonlocal count
            count+=1;process.stdin.write((json.dumps({'id':count,'method':method,'params':params or {}})+'\n').encode());process.stdin.flush()
            assert select.select([process.stdout],[],[],15)[0],method
            response=json.loads(process.stdout.readline(512*1024));assert response['id']==count and response['ok'] is ok,(method,response)
            return response.get('result',response)
        try:
            session=call('session.create')['session']
            loaded=call('load',{'session':session,'url':primary+'/','html':'<button id=old>Go</button><script>setTimeout(()=>{document.getElementById("old").id="new";const p=document.createElement("p");p.id="ready";document.body.appendChild(p)},100)</script>'})
            ref=loaded['page']['snapshot']['nodes'][0]['ref'];time.sleep(.15)
            stale=call('click',{'session':session,'ref':ref},ok=False)
            assert stale['page']['realm_valid'] and 'stale DOM reference' in stale['page']['error']
            fresh=call('snapshot',{'session':session});assert any(n['attributes'].get('id')=='new' for n in fresh['page']['snapshot']['nodes'])
            call('load',{'session':session,'html':'<script>setTimeout(()=>{const p=document.createElement("p");p.id="ready";document.body.appendChild(p)},30)</script>'})
            waited=call('wait',{'session':session,'selector':'#ready','timeout_ms':1000});assert waited['condition_met']
            call('load',{'session':session,'html':'<script>setTimeout(()=>document.title="leaked",30)</script>'})
            call('load',{'session':session,'html':'<title>Fresh</title>'});time.sleep(.05)
            assert call('snapshot',{'session':session})['page']['snapshot']['title']=='Fresh'
            call('session.close',{'session':session})
            process.stdin.close();assert process.wait(timeout=5)==0,process.stderr.read().decode()
        finally:
            if process.poll() is None:process.kill();process.wait()
        assert all(cookie is None for _,_,_,cookie in requests),'ambient cookies sent'
    finally:
        for server in servers:server.shutdown();server.server_close()
        for thread in threads:thread.join()
    print(f'{count} external-script/order/CORS/SRI/timer/AI checks passed.')


if __name__=='__main__':main()
