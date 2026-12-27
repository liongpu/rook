#!/usr/bin/env python3
"""Owned, bounded idle/event/network checks through real OS-sandboxed workers."""
import json
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from urllib.parse import parse_qs,urlsplit

ROOT=Path(__file__).resolve().parents[1]


def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve()
    old_seen=threading.Event();requests=[];lock=threading.Lock();pool_active=0;pool_peak=0;early_times=[]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            nonlocal pool_active,pool_peak
            parsed=urlsplit(self.path);query=parse_qs(parsed.query);path=parsed.path
            with lock:
                requests.append((path,time.monotonic()))
                if path=='/pool.js':pool_active+=1;pool_peak=max(pool_peak,pool_active)
            if path=='/early.js':early_times.append(time.time()*1000)
            if path=='/old.js':old_seen.set()
            delay=float(query.get('delay',['0'])[0]);time.sleep(min(delay,.5))
            name=json.dumps(query.get('name',['script'])[0]);body=f"globalThis.order.push({name});".encode()
            if path=='/blocking.js':body=b'globalThis.seenTimer=!!globalThis.timerFired;globalThis.futureHidden=document.getElementById("later")===null;'
            elif path=='/async.js':body=b'globalThis.order.push("async:"+document.readyState+":"+!!document.getElementById("later"));'
            elif path=='/early.js':body=b'globalThis.earlyDone=true;'
            elif path=='/later.js':body=b'globalThis.networkAt=Date.now()-start;const p=document.createElement("p");p.id="network-ready";document.body.appendChild(p);'
            elif path=='/old.js':body=b'globalThis.leakedOld=true;document.title="OLD LEAK";'
            elif path=='/pool.js':body=b'globalThis.loaded=(globalThis.loaded||0)+1;'
            elif path=='/budget.js':
                code=b'globalThis.loaded=(globalThis.loaded||0)+1;/*';body=code+b'x'*(2*1024*1024-len(code)-2)+b'*/'
            mime='text/javascript'
            if path=='/destination.html':mime='text/html';body=b'<title>Destination</title><p>Arrived</p>'
            self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(body)));self.end_headers()
            try:self.wfile.write(body)
            except (BrokenPipeError,ConnectionResetError):pass
            finally:
                if path=='/pool.js':
                    with lock:pool_active-=1
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
    thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
    origin=f'http://127.0.0.1:{server.server_port}';capabilities=['--allow-loopback-origin',origin];count=0
    try:
        with tempfile.TemporaryDirectory(prefix='rook-loop-') as temp:
            path=Path(temp)/'page.json'
            def page(html,source,ok=True,**extra):
                nonlocal count
                path.write_text(json.dumps({'html':html,'url':origin+'/','source':source,**extra}))
                result=subprocess.run([str(binary),'page',str(path),*capabilities,'--json'],capture_output=True,text=True,timeout=20)
                response=json.loads(result.stdout);assert response['ok'] is ok,(response,result.stderr)
                count+=1;return response
            result=page('<script>globalThis.order=["inline"];document.addEventListener("DOMContentLoaded",()=>order.push("dom"));window.addEventListener("load",()=>order.push("load"))</script><script async src="/async.js?delay=.15"></script><p id=later>Later</p><script>order.push("body")</script>','JSON.stringify(order)')
            assert json.loads(result['result'])==['inline','body','dom','async:interactive:true','load'],result
            assert result['document_complete'] and not result.get('resource_request')
            result=page('<script async src="/early.js"></script><script>const until=Date.now()+150;while(Date.now()<until){};globalThis.busyEnded=Date.now()</script>','JSON.stringify({busyEnded,earlyDone})')
            observed=json.loads(result['result']);assert observed['earlyDone'] and early_times[-1]<observed['busyEnded']-40,(early_times,observed)
            result=page('<script>globalThis.n=0;for(let i=0;i<128;i++)setTimeout(()=>n++,0)</script>','String(n)')
            assert result['result']=='128',result
            result=page('<script>for(let i=0;i<16;i++){const s=document.createElement("script");s.src="/pool.js?delay=.01";document.head.appendChild(s)}</script>','String(loaded)')
            assert result['result']=='16',result
            result=page('<script>setTimeout(()=>globalThis.timerFired=true,30)</script><script src="/blocking.js?delay=.15"></script><p id=later>Later</p>','JSON.stringify({seenTimer,futureHidden})')
            assert json.loads(result['result'])=={'seenTimer':True,'futureHidden':True},result
            result=page('<script>throw new Error("timer allocation budget exceeded")</script><p id=after>Continued</p><script>globalThis.afterError=true</script>','String(afterError)')
            assert result['result']=='true' and 'timer allocation budget exceeded' in str(result['warnings']),result
            html='''<p id=out>old</p><script id=outer>globalThis.order=['before'];globalThis.runs=0;const s=document.createElement('script');s.id='inner';s.text="runs++;order.push('inner:'+document.currentScript.id);queueMicrotask(()=>order.push('micro:'+document.currentScript.id));document.getElementById('out').textContent='new';";document.head.appendChild(s);order.push('after:'+document.currentScript.id);s.remove();document.head.appendChild(s);s.text='runs=99';</script>'''
            result=page(html,'JSON.stringify({order,runs,text:document.getElementById("out").textContent})')
            assert json.loads(result['result'])=={'order':['before','inner:inner','after:outer','micro:outer'],'runs':1,'text':'new'},result
            result=page('<script>globalThis.order=[];for(const [name,delay] of [["one",.2],["two",.02]]){const s=document.createElement("script");s.async=false;s.src="/order.js?name="+name+"&delay="+delay;s.onload=()=>order.push("load-"+name);document.head.appendChild(s)}</script>','JSON.stringify(order)')
            assert json.loads(result['result'])==['one','load-one','two','load-two'],result
            result=page('<script>globalThis.order=[];for(const [name,delay] of [["slow",.2],["fast",.02]]){const s=document.createElement("script");if(!s.async)throw new Error("force async missing");s.src="/order.js?name="+name+"&delay="+delay;document.head.appendChild(s)}</script>','JSON.stringify(order)')
            assert json.loads(result['result'])==['fast','slow'],result
            result=page('<script>const s=document.createElement("script");s.setAttribute=()=>{};s.integrity="sha256-bm8=";s.src="/pool.js";s.onerror=()=>globalThis.failed=true;document.head.appendChild(s)</script>','JSON.stringify({failed,loaded:globalThis.loaded||0})')
            assert json.loads(result['result'])=={'failed':True,'loaded':0},result
            result=page('<script>setTimeout(()=>{const s=document.createElement("script");s.text="globalThis.escaped=true";document.head.appendChild(s)},0)</script><meta http-equiv=Content-Security-Policy content="script-src none">','typeof escaped')
            assert result['result']=='undefined',result
        process=subprocess.Popen([str(binary),'agent',*capabilities],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
        sequence=0
        def call(method,params=None,ok=True):
            nonlocal count,sequence
            sequence+=1;process.stdin.write((json.dumps({'id':sequence,'method':method,'params':params or {}})+'\n').encode());process.stdin.flush()
            assert select.select([process.stdout],[],[],15)[0],method
            response=json.loads(process.stdout.readline(512*1024));assert response['id']==sequence and response['ok'] is ok,(method,response)
            count+=1;return response.get('result',response)
        def load(session,html,ok=True):return call('load',{'session':session,'url':origin+'/','html':html},ok=ok)
        try:
            session=call('session.create')['session']
            load(session,'<script>globalThis.start=Date.now();setTimeout(()=>{globalThis.firedAt=Date.now()-start;console.log("idle log")},70)</script>')
            time.sleep(.4);assert not select.select([process.stdout],[],[],0)[0],'unsolicited public API response'
            result=call('evaluate',{'session':session,'source':'String(firedAt)'})
            assert 30<int(result['page']['result'])<300 and result['page']['console']==['idle log'],result
            assert call('snapshot',{'session':session})['page']['console']==[]
            load(session,f'<script>globalThis.start=Date.now();setTimeout(()=>{{const s=document.createElement("script");s.src="{origin}/later.js?delay=.03";document.head.appendChild(s)}},60)</script>')
            time.sleep(.4)
            result=call('evaluate',{'session':session,'source':'String(networkAt)'})
            assert 30<int(result['page']['result'])<300,result
            assert any(n['attributes'].get('id')=='network-ready' for n in result['page']['snapshot']['nodes'])
            load(session,'<script>setTimeout(()=>{while(true){}},20)</script>');time.sleep(.4)
            failed=call('snapshot',{'session':session},ok=False);assert 'deadline' in str(failed),failed
            load(session,'<title>Fresh</title>')
            call('evaluate',{'session':session,'source':'const s=document.createElement("script");s.src="/old.js?delay=.3";document.head.appendChild(s);"started"'})
            assert old_seen.wait(1),'old fetch never started'
            load(session,'<title>New document</title>');time.sleep(.4)
            result=call('evaluate',{'session':session,'source':'typeof leakedOld'})
            assert result['page']['result']=='undefined' and result['page']['snapshot']['title']=='New document',result
            load(session,'<button id=go>Go</button><script>setTimeout(()=>{location.href="/destination"},200)</script>')
            latest=call('snapshot',{'session':session});ref=latest['page']['snapshot']['nodes'][0]['ref'];time.sleep(.25)
            # Destination is JS MIME, so top navigation must fail safely and not
            # execute the requested action on the old document.
            call('click',{'session':session,'ref':ref},ok=False)
            loaded=load(session,'<button id=go onclick="location.href=\'/wrong.html\'">Go</button><script>setTimeout(()=>location.href="/destination.html",200)</script>')
            ref=loaded['page']['snapshot']['nodes'][0]['ref'];time.sleep(.25)
            navigated=call('click',{'session':session,'ref':ref})
            assert navigated['page']['snapshot']['title']=='Destination' and navigated['page']['interrupted_by_navigation'],navigated
            assert all(path!='/wrong.html' for path,_ in requests),'action executed in the old document'
            load(session,'<script>setTimeout(()=>console.log("x".repeat(40000)),20);setTimeout(()=>console.log("y".repeat(40000)),30)</script>');time.sleep(.15)
            failed=call('snapshot',{'session':session},ok=False);assert 'console output limit' in str(failed)
            load(session,'<script>setTimeout(()=>{const s=document.createElement("script");s.src="http://169.254.169.254/latest/meta-data/";s.onerror=()=>{const p=document.createElement("p");p.id="failed";document.body.appendChild(p)};document.head.appendChild(s)},20)</script>')
            result=call('wait',{'session':session,'selector':'#failed','timeout_ms':1000});assert result['condition_met'],result
            failed=load(session,'<script>for(let i=0;i<4;i++){const s=document.createElement("script");s.src="/budget.js";document.head.appendChild(s)}</script>',ok=False)
            assert 'script budget' in str(failed),failed
            # Global pool is shared by four live sessions, not two threads/session.
            others=[call('session.create')['session'] for _ in range(3)]
            for name in [session]+others:
                load(name,'<p>pool</p>')
                call('evaluate',{'session':name,'source':'for(let i=0;i<2;i++){const s=document.createElement("script");s.src="/pool.js?delay=.1";document.head.appendChild(s)};"queued"'})
            time.sleep(.7)
            for name in [session]+others:
                result=call('evaluate',{'session':name,'source':'String(loaded)'})
                assert result['page']['result']=='2',result
            assert pool_peak<=2,pool_peak
            for name in others:call('session.close',{'session':name})
            call('evaluate',{'session':session,'source':'const closeScript=document.createElement("script");closeScript.src="/old.js?delay=.4";document.head.appendChild(closeScript);"queued"'})
            started=time.monotonic();call('session.close',{'session':session});assert time.monotonic()-started<1,'close waited for network job'
            process.stdin.close();assert process.wait(timeout=5)==0,process.stderr.read().decode()
        finally:
            if process.poll() is None:process.kill();process.wait()
    finally:server.shutdown();server.server_close();thread.join()
    print(f'{count} idle/async/dynamic/wait/generation/global-network-pool checks passed; peak async fetch concurrency {pool_peak}.')


if __name__=='__main__':main()
