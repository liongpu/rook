#!/usr/bin/env python3
"""Real sandbox/broker Fetch checks with two owned HTTP origins; no remote load."""
import argparse
import datetime
import hashlib
import gzip
import json
from pathlib import Path
import select
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from urllib.parse import urlsplit,parse_qs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', nargs='?', type=Path, default=Path('target/release/rook'))
    default_output = Path(__file__).resolve().parents[1] / 'reports/latest/fetch-correctness.json'
    parser.add_argument('--output', type=Path, default=default_output)
    args = parser.parse_args()
    binary = args.rook.resolve()
    rows=[];origins=[];seen=[];lock=threading.Lock();count=0
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_HEAD(self):self.do_GET()
        def do_POST(self):
            length=int(self.headers.get('Content-Length','0'));assert 0<=length<=65536
            self.rfile.read(length);self.do_GET()
        def do_GET(self):
            path=urlsplit(self.path).path;query=parse_qs(urlsplit(self.path).query)
            with lock:seen.append((self.server.server_port,path,self.headers.get('Origin')))
            if path=='/slow':time.sleep(.25)
            status=404 if path=='/missing' else 204 if path=='/empty' else 200
            body=json.dumps({'answer':42,'origin':self.headers.get('Origin'),'method':self.command}).encode();headers={}
            if path=='/invalid':body=b'{invalid'
            if path=='/bytes':body=b'\xef\xbb\xbfA\xffB'
            if path=='/large':body=b'x'*int(query.get('n',['65537'])[0])
            if path=='/gzip':body=gzip.compress(b'x'*70000);headers['Content-Encoding']='gzip'
            if path=='/redirect':status=302;headers['Location']=query.get('to',['/data'])[0]
            if path in ['/cors','/redirect']:
                headers.update({'Access-Control-Allow-Origin':'*','X-Private':'hidden','X-Public':'shown','Access-Control-Expose-Headers':'x-public','Set-Cookie':'secret=1'})
            if path=='/reflect':headers['Access-Control-Allow-Origin']=self.headers.get('Origin','')
            if path=='/corp':headers['Cross-Origin-Resource-Policy']='same-origin'
            if path=='/duplicate':headers['Access-Control-Allow-Origin']='*'
            if status==204:body=b''
            self.send_response(status)
            for key,value in headers.items():self.send_header(key,value)
            if path=='/duplicate':self.send_header('Access-Control-Allow-Origin','*')
            self.send_header('Content-Type','application/json');self.send_header('Content-Length',str(len(body)));self.end_headers()
            if self.command!='HEAD':
                try:self.wfile.write(body)
                except (BrokenPipeError,ConnectionResetError):pass
    servers=[ThreadingHTTPServer(('127.0.0.1',0),Handler) for _ in range(3)]
    threads=[threading.Thread(target=s.serve_forever,daemon=True) for s in servers]
    for t in threads:t.start()
    a,b,denied=[f'http://127.0.0.1:{s.server_port}' for s in servers]
    proc=subprocess.Popen([str(binary),'agent','--allow-loopback-origin',a,'--allow-loopback-origin',b],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    seq=0
    def call(method,params=None,ok=True):
        nonlocal seq
        seq+=1;proc.stdin.write((json.dumps({'id':seq,'method':method,'params':params or {}})+'\n').encode());proc.stdin.flush()
        assert select.select([proc.stdout],[],[],15)[0],method
        row=json.loads(proc.stdout.readline(512*1024));assert row['id']==seq and row['ok'] is ok,row
        return row.get('result',row)
    try:
        session=call('session.create')['session']
        def load(html='<p id=out>Waiting</p>'):
            return call('load',{'session':session,'url':a+'/page','html':html})
        def evaluate(source,ok=True):return call('evaluate',{'session':session,'source':source},ok)
        def run(source,expected,html='<p id=out>Waiting</p>'):
            nonlocal count
            load(html)
            evaluate("globalThis.testResult=undefined;Promise.resolve().then(async()=>{"+source+"}).then(value=>{globalThis.testResult=value;document.getElementById('out').setAttribute('data-ready','1')},error=>{globalThis.testResult={unexpected:String(error),stack:error.stack};document.getElementById('out').setAttribute('data-ready','1')})")
            waited=call('wait',{'session':session,'selector':'[data-ready]','timeout_ms':1500});assert waited['condition_met'],waited
            result=json.loads(evaluate('JSON.stringify(testResult)')['page']['result']);assert result==expected,(source,result,expected)
            rows.append({'source':source,'actual':result,'expected':expected,'correct':True});count+=1
        run("const r=await fetch('/data');const copy=r.clone();const data=await r.json();return {ok:r.ok,status:r.status,type:r.type,url:r.url,used:r.bodyUsed,answer:data.answer,copy:(await copy.json()).answer,immutable:(()=>{try{r.headers.set('x','y');return false}catch{return true}})()}",{'ok':True,'status':200,'type':'basic','url':a+'/data','used':True,'answer':42,'copy':42,'immutable':True})
        run("const r=await fetch('/missing');return {ok:r.ok,status:r.status,body:!!(await r.text())}",{'ok':False,'status':404,'body':True})
        run("const r=await fetch('/data',{method:'HEAD'});return {body:r.body,text:await r.text(),used:r.bodyUsed}",{'body':None,'text':'','used':False})
        run("const r=await fetch('/empty');return {status:r.status,body:r.body,text:await r.text(),used:r.bodyUsed}",{'status':204,'body':None,'text':'','used':False})
        run("const r=await fetch('/invalid');try{await r.json()}catch(e){return {error:e.name,used:r.bodyUsed}}",{'error':'SyntaxError','used':True})
        run("const r=await fetch('/data');await r.text();try{await r.arrayBuffer()}catch(e){return e.name}",'TypeError')
        run("const r=await fetch('/bytes');const c=r.clone();return {text:await r.text(),bytes:Array.from(new Uint8Array(await c.arrayBuffer()))}",{'text':'A\ufffdB','bytes':[239,187,191,65,255,66]})
        run("const r=Response.json({hello:'Việt Nam'});return {status:r.status,type:r.type,header:r.headers.get('content-type'),json:await r.json(),error:Response.error().type}",{'status':200,'type':'default','header':'application/json','json':{'hello':'Việt Nam'},'error':'error'})
        run("const r=new Response(new Uint8Array([0,1,255]));return Array.from(await r.bytes())",[0,1,255])
        run("const h=new Headers([['X-Test',' a '],['x-test','b']]);return {value:h.get('X-Test'),keys:Array.from(h.keys())}",{'value':'a, b','keys':['x-test']})
        run(f"const r=await fetch('{b}/cors');return {{type:r.type,answer:(await r.json()).answer,secret:r.headers.get('x-private'),cookie:r.headers.get('set-cookie'),public:r.headers.get('x-public')}}",{'type':'cors','answer':42,'secret':None,'cookie':None,'public':'shown'})
        run(f"const r=await fetch('{b}/reflect');return (await r.json()).origin",a)
        for url,options in [(b+'/data','{}'),(b+'/corp',"{mode:'no-cors'}"),(b+'/duplicate','{}'),(b+'/cors',"{mode:'same-origin'}"),(denied+'/denied','{}'),('file:///rook-fixture/non-http','{}'),('/large','{}'),('/gzip','{}'),('/data',"{body:'x'}"),('/data',"{integrity:'sha256-no'}")]:
            run(f"try{{await fetch({json.dumps(url)},{options});return 'allowed'}}catch(e){{return e.name}}",'TypeError')
        run("const r=await fetch('/data',{method:'POST',body:'hello',headers:{'X-Owned':'yes'}});const d=await r.json();return {method:d.method,origin:d.origin}",{'method':'POST','origin':a})
        run("const r=await fetch('/data',{credentials:'include'});return (await r.json()).answer",42)
        run("const r=await fetch('/data',{headers:{Authorization:'owned-fixture'}});return (await r.json()).answer",42)
        run(f"const r=await fetch('{b}/data',{{mode:'no-cors'}});return {{type:r.type,status:r.status,url:r.url,headers:Array.from(r.headers.keys()),body:r.body,text:await r.text(),used:r.bodyUsed}}",{'type':'opaque','status':0,'url':'','headers':[],'body':None,'text':'','used':False})
        run("const r=await fetch('/redirect?to=/data');return {redirected:r.redirected,url:r.url,answer:(await r.json()).answer}",{'redirected':True,'url':a+'/data','answer':42})
        run("const r=await fetch('/redirect?to=/data',{redirect:'manual'});return {type:r.type,status:r.status,url:r.url,body:r.body}",{'type':'opaqueredirect','status':0,'url':'','body':None})
        run("try{await fetch('/redirect?to=/data',{redirect:'error'});return 'allowed'}catch(e){return e.name}",'TypeError')
        run(f"try{{await fetch('/redirect?to={b}/cors',{{mode:'same-origin'}});return 'allowed'}}catch(e){{return e.name}}",'TypeError')
        run(f"try{{await fetch('/redirect?to={denied}/denied');return 'allowed'}}catch(e){{return e.name}}",'TypeError')
        run(f"const r=await fetch('{b}/redirect?to={a}/reflect');return {{type:r.type,origin:(await r.json()).origin}}",{'type':'cors','origin':'null'})
        run("const c=new AbortController();const p=fetch('/slow',{signal:c.signal});setTimeout(()=>c.abort(),10);try{await p;return 'allowed'}catch(e){return {name:e.name,aborted:c.signal.aborted}}",{'name':'AbortError','aborted':True})
        run("try{await fetch('/data',{signal:AbortSignal.abort('reason')});return 'allowed'}catch(e){return e}",'reason')
        run("const c=new AbortController();const r=await fetch('/data',{signal:c.signal});c.abort('stop');try{await r.text();return 'allowed'}catch(e){return e}",'stop')
        run("const c=new AbortController();try{await fetch({toString(){c.abort('during coercion');return '/data'}},{signal:c.signal});return 'allowed'}catch(e){return e}",'during coercion')
        run("const all=await Promise.all(Array.from({length:16},()=>fetch('/data').then(r=>r.json())));try{await fetch('/data');return 'allowed'}catch(e){return all.length+':'+e.name}",'16:TypeError')
        run("const r=await Promise.all(Array.from({length:4},()=>fetch('/large?n=65536').then(r=>r.text())));try{await fetch('/large?n=1');return 'allowed'}catch(e){return [r.length,r[0].length,e.name]}",[4,65536,'TypeError'])
        run("const first=[fetch('/slow'),fetch('/slow')];const c=new AbortController();const queued=fetch('/queued-canceled',{signal:c.signal}).catch(e=>e.name);c.abort();await Promise.all(first);return await queued",'AbortError')
        assert not any(path=='/queued-canceled' for _,path,_ in seen),'canceled queued fetch reached the network'
        # Prove actual idle completion, not a pump disguised as a later API call.
        load();evaluate("globalThis.start=Date.now();fetch('/slow').then(r=>r.json()).then(()=>globalThis.fetchAt=Date.now()-start)")
        time.sleep(.6);assert int(evaluate('String(fetchAt)')['page']['result'])<500;count+=1
        load();evaluate("fetch('/slow').then(()=>document.title='OLD LEAK')");load('<title>Fresh</title><p id=out>Waiting</p>');time.sleep(.4)
        assert call('snapshot',{'session':session})['page']['snapshot']['title']=='Fresh';count+=1
        run("try{await fetch('/data');return 'allowed'}catch(e){return e.name}",'TypeError','<meta http-equiv=Content-Security-Policy content="connect-src none"><p id=out>Waiting</p>')
        assert not any(origin and origin not in [a,'null'] for _,_,origin in seen),seen
        assert not any(port==servers[2].server_port for port,_,_ in seen),'ungranted loopback origin received a request'
        call('session.close',{'session':session});proc.stdin.close();assert proc.wait(timeout=5)==0,proc.stderr.read().decode()
    finally:
        if proc.poll() is None:proc.kill();proc.wait()
        for server in servers:server.shutdown();server.server_close()
        for thread in threads:thread.join()
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'owned Fetch API correctness across two allowed origins and one ungranted origin, broker/OS sandbox','checks':count,'cases':rows,'executables_sha256':{n:hashlib.sha256((binary.parent/n).read_bytes()).hexdigest() for n in ['rook','rook-worker']}}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + '\n')
    print(f'{count} Fetch/Response/CORS/abort/quota/idle/generation checks passed.')

if __name__=='__main__':main()
