#!/usr/bin/env python3
"""Common exact input pins and unchanged-document owned fixture server."""
import sys
sys.dont_write_bytecode=True
import base64,collections,functools,hashlib,importlib.metadata,json,threading
from pathlib import Path
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
from urllib.parse import urlsplit,unquote
from checkpoint import frozen
R=Path(__file__).resolve().parents[1]
CONFIG=[1280,720,1,True]
def require(ok,message):
    if not ok:raise RuntimeError(message)
def expression(task):
    return 'JSON.stringify({config:[innerWidth,innerHeight,devicePixelRatio,matchMedia("(prefers-color-scheme: light)").matches],value:JSON.parse((0,eval)('+json.dumps(task['expression'],ensure_ascii=True)+'))})'
def inputs(rook):
    browser=json.loads((R/'benchmarks/reference-browsers.json').read_text());code={}
    for name in ['chrome','firefox']:
        for path,rec in browser[name]['files'].items():
            p=Path(path);digest=hashlib.sha256(p.read_bytes()).hexdigest();require(p.stat().st_size==rec['bytes'] and digest==rec['sha256'],'Installed reference browser drift '+path);code[path]=digest
    dep=json.loads((R/'build/benchmark-websocket.json').read_text());dist=importlib.metadata.distribution('websockets');require(dist.version==dep['version'],'Benchmark WebSocket version drift');direct=json.loads(dist.read_text('direct_url.json'));require(direct['url']==dep['wheel']['url'] and direct['archive_info']['hashes']['sha256']==dep['wheel']['sha256'],'Benchmark wheel provenance drift')
    import websockets
    require(Path(websockets.__file__).resolve().is_relative_to(Path(dist.locate_file('websockets')).resolve()),'WebSocket import was redirected')
    for item in dist.files:
        if str(item).endswith('.py'):
            path=Path(dist.locate_file(item)).resolve();data=path.read_bytes();digest=hashlib.sha256(data).digest();require(item.hash and item.hash.mode=='sha256' and base64.urlsafe_b64encode(digest).decode().rstrip('=')==item.hash.value,'Installed WebSocket source differs from wheel RECORD');code[str(path)]=digest.hex()
        require(not str(item).endswith(('.so','.dylib','.pyd')),'Unexpected native benchmark WebSocket extension')
    binary=Path(rook).resolve()
    return dict(source_files_sha256=frozen(),code_sha256=code,executables_sha256={name:hashlib.sha256((binary.parent/name).read_bytes()).hexdigest() for name in ['rook','rook-worker']})
class Fixtures:
    def __init__(self):
        self.requests=[];self.lock=threading.Lock();self.transfers={e:collections.Counter() for e in ['rook','chrome','firefox','unknown']};owner=self
        class Handler(SimpleHTTPRequestHandler):
            def log_message(self,*args):pass
            def end_headers(self):self.send_header('Cache-Control','no-store');super().end_headers()
            def send_response(self,code,message=None):
                if hasattr(self,'record'):self.record['status']=code
                super().send_response(code,message)
            def copyfile(self,source,output):
                digest=hashlib.sha256();size=0
                while True:
                    data=source.read(65536)
                    if not data:break
                    output.write(data);digest.update(data);size+=len(data)
                self.record.update(body_bytes_written=size,body_sha256=digest.hexdigest())
                if self.record.get('status')==200 and size==self.record.get('bytes') and digest.hexdigest()==self.record.get('sha256'):
                    with owner.lock:owner.transfers[self.record['engine']][self.record['path']]+=1
            def do_GET(self):
                path=unquote(urlsplit(self.path).path);file=(R/'benchmarks/fixtures'/path.lstrip('/')).resolve();base=(R/'benchmarks/fixtures').resolve()
                agent=self.headers.get('User-Agent','');engine='firefox' if 'Firefox/' in agent else 'chrome' if 'Chrome/' in agent else 'rook' if 'rook/' in agent.lower() else 'unknown'
                record=dict(engine=engine,path=path,user_agent=agent)
                if file.is_file() and file.is_relative_to(base):record.update(bytes=file.stat().st_size,sha256=hashlib.sha256(file.read_bytes()).hexdigest())
                self.record=record
                with owner.lock:owner.requests.append(record)
                super().do_GET()
        self.server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(R/'benchmarks/fixtures')));self.thread=threading.Thread(target=self.server.serve_forever,daemon=True);self.thread.start();self.origin='http://127.0.0.1:'+str(self.server.server_port)
    def close(self):self.server.shutdown();self.server.server_close();self.thread.join()
    def counts(self,engine):
        with self.lock:return dict(self.transfers[engine])
