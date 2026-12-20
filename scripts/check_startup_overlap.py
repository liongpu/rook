#!/usr/bin/env python3
"""Actual pre-response worker overlap, cookies/redirects and failure cleanup."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,hashlib,json,subprocess,threading,time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
import psutil
R=Path(__file__).resolve().parents[1]
def require(ok,message):
    if not ok:raise RuntimeError(message)
def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, default=R/'reports/latest/startup-overlap.json')
    args=parser.parse_args()
    binary=args.rook.resolve();worker=binary.with_name('rook-worker');rows=[];requests=[];state={};lock=threading.Lock();published=threading.Event()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            name=self.path.strip('/').split('/')[0]
            cookie=self.headers.get('Cookie','')
            with lock:requests.append(dict(path=self.path,cookie=cookie))
            if self.path.endswith('/cookie.js'):
                body=('globalThis.requestCookie='+json.dumps('; '.join(sorted(cookie.split('; '))))+';').encode();mime='text/javascript'
            else:
                # Hold every document/redirect response until the owned worker
                # executable exists. This tests causal ordering, not a guessed
                # speed threshold or whether the host happened to be idle.
                require(published.wait(2),'Owned CLI PID was not published')
                deadline=time.monotonic()+2;observed=[]
                while time.monotonic()<deadline and not observed:
                    try:
                        for child in psutil.Process(state['pid']).children(recursive=True):
                            try:
                                if Path(child.exe())==worker and child.status()!=psutil.STATUS_ZOMBIE:
                                    observed.append(dict(pid=child.pid,created=child.create_time()))
                            except psutil.NoSuchProcess:pass
                    except psutil.NoSuchProcess:break
                    if not observed:time.sleep(.002)
                with lock:state.setdefault('observed',[]).append(dict(path=self.path,workers=observed))
                if not observed:
                    self.send_error(500,'worker missing before response');return
                if name=='redirect' and not self.path.endswith('/final'):
                    self.send_response(302);self.send_header('Location','/redirect/final');self.send_header('Set-Cookie','from_redirect=ok; Path=/');self.send_header('Content-Length','0');self.end_headers();return
                body=('<p id=out>ready</p><script>document.cookie="from_page=ok; Path=/"</script><script src="/'+name+'/cookie.js"></script>').encode();mime='application/octet-stream' if name=='rejected_mime' else 'text/html; charset=utf-8'
            self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(body)))
            if not self.path.endswith('/cookie.js'):self.send_header('Set-Cookie','from_header=ok; Path=/')
            self.end_headers()
            try:self.wfile.write(body)
            except (BrokenPipeError,ConnectionResetError):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin='http://127.0.0.1:'+str(server.server_port)
    paths=[Path(__file__),R/'scripts/mcp_client.py',R/'Cargo.toml',R/'Cargo.lock',R/'crates/rook-cli/src/main.rs',R/'crates/rook-cli/src/worker.rs',R/'crates/rook-worker/src/main.rs',R/'crates/rook-runtime/src/lib.rs',R/'crates/rook-runtime/src/bootstrap.rs',R/'benchmarks/requirements.txt',binary,worker]
    pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    try:
        for name in ['cookies','snapshot','redirect','rejected_mime','rejected_source']:
            with lock:state.clear();published.clear()
            source='JSON.stringify([document.getElementById("out").textContent,document.cookie.split("; ").sort().join("; "),requestCookie])'
            command=[str(binary),'open',origin+'/'+name,'--allow-loopback-origin',origin]
            if name=='cookies':source=source.ljust(65536)
            if name!='snapshot':command+=['--eval',('x'*65537 if name=='rejected_source' else source),'--result-only']
            command+=['--json'];proc=subprocess.Popen(command,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
            with lock:state['pid']=proc.pid;published.set()
            try:out,err=proc.communicate(timeout=6)
            finally:
                if proc.poll() is None:proc.kill();proc.wait()
            captured=[x for x in requests if x['path'].strip('/').split('/')[0]==name]
            observed=list(state.get('observed',[]))
            if name=='rejected_source':
                payload=json.loads(out)
                require(proc.returncode!=0 and not payload['ok'] and 'source byte limit' in payload['error'],payload)
                require(not captured and not observed,'Rejected source started an HTTP request')
                rows.append(dict(name=name,correct=True,worker_before_headers=[],requests=[],
                                 actual=dict(returncode=proc.returncode,error=payload['error']),rejected_before_fetch=True))
                continue
            require(observed and all(len(x['workers'])==1 for x in observed),'Worker was absent or duplicated before document headers: '+name)
            workers={(x['pid'],x['created']) for event in observed for x in event['workers']};require(len(workers)==1,'Redirect replaced/duplicated the worker')
            for pid,created in workers:
                try:require(psutil.Process(pid).create_time()!=created,'Owned worker survived CLI completion')
                except psutil.NoSuchProcess:pass
            if name.startswith('rejected_'):
                payload=json.loads(out);require(proc.returncode!=0 and not payload['ok'] and 'snapshot' not in payload,'Failed preparation must not return a page result')
                require(not any(x['path'].endswith('/cookie.js') for x in captured),'Rejected document executed/requested page script')
                require('document media type not supported' in payload['error'],'Unexpected preparation rejection')
                actual=dict(returncode=proc.returncode,error=payload['error'])
            else:
                payload=json.loads(out);require(proc.returncode==0 and payload['ok'],(name,payload,err.decode()))
                cookies='; '.join(sorted(['from_header=ok','from_page=ok']+(['from_redirect=ok'] if name=='redirect' else [])))
                scripts=[x for x in captured if x['path'].endswith('/cookie.js')];require(len(scripts)==1 and '; '.join(sorted(scripts[0]['cookie'].split('; ')))==cookies,'Prelaunched worker lost document/redirect cookie authority')
                if name=='snapshot':require(payload['snapshot']['text']=='ready','Normal snapshot behavior changed');actual=payload['snapshot']['text']
                else:actual=json.loads(payload['result']);require(actual==['ready',cookies,cookies],'Prepared realm/cookie result mismatch')
            rows.append(dict(name=name,correct=True,worker_before_headers=observed,worker_reaped=True,requests=captured,actual=actual))
    finally:server.shutdown();server.server_close();thread.join()
    require(pins()==before,'Startup integration inputs changed')
    report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Owned HTTP responses are held until one actual sandbox-launched worker executable exists. Checks cover DOM results, cookie authority, redirects and cleanup after rejection.',inputs_unchanged=True,input_sha256=before,results=rows)
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(report,indent=2)+'\n');print('5 actual startup overlap/cookie/redirect/rejection cleanup gates passed')
if __name__=='__main__':main()
