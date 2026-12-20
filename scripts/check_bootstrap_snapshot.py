#!/usr/bin/env python3
"""Actual native worlds/callback authority after build-only JS image hydration."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,re,threading,time,tomllib,urllib.parse
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
def require(ok,message):
    if not ok:raise RuntimeError(message)
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/bootstrap-snapshot.json');rows=[];requests=[];documents={};client=None;sessions=[]
    source=[R/'Cargo.toml',R/'Cargo.lock',R/'crates/rook-runtime/build.rs',R/'crates/rook-runtime/Cargo.toml',R/'crates/rook-runtime/src/bootstrap.rs',R/'crates/rook-runtime/src/lib.rs',R/'crates/rook-runtime/src/style_properties.rs',*[R/'crates/rook-runtime/src'/f'{name}.js' for name in ['snapshot_frame','dom','fetch','navigator']],R/'scripts/mcp_client.py',Path(__file__),binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in source};before=pins();worker=(binary.parent/'rook-worker').read_bytes();images={}
    build_dir = binary.parent/'build'
    if not build_dir.is_dir():
        build_dir = R/'target/release/build'
    for p in build_dir.glob('rook-runtime-*/out/browser.snapshot.bin'):
        data=p.read_bytes()
        if data and worker.count(data)==1:
            tag=p.with_name('bootstrap_tag.rs').read_text();require(re.fullmatch(r'const BUILD_TAG: u32 = [0-9]+;\nconst BUILD_V8_VERSION: &str = "[^"\r\n]+";\n',tag),'Unexpected startup metadata');digest=hashlib.sha256(data).hexdigest();images[digest]=dict(bytes=len(data),sha256=digest,offset=worker.find(data),build_tag=int(re.search(r'= ([0-9]+);',tag).group(1)),v8_version=re.search(r'= "([^"]+)";',tag).group(1))
    require(len(images)==1,'Require unique exact embedded startup image');image=next(iter(images.values()));require(256<=image['bytes']<=4*1024*1024,'Startup image size cap')
    def check(name,actual,expected=True):
        row=dict(name=name,actual=actual,expected=expected,correct=actual==expected);rows.append(row);print(name,row['correct'],flush=True);require(row['correct'],row)
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            path=urllib.parse.urlsplit(self.path).path;requests.append(dict(port=self.server.server_port,path=self.path,cookie=self.headers.get('Cookie')));mime='text/html';body=b'<!doctype html><title>Native</title><p id=out>Fresh</p>'
            body=documents.get((self.server.server_port,self.path),body)
            if path=='/api':body=json.dumps({'path':self.path,'cookie':self.headers.get('Cookie')}).encode();mime='application/json'
            if path=='/module.js':body=b'export const base=import.meta.url;';mime='text/javascript'
            self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(body)));self.end_headers()
            try:self.wfile.write(body)
            except (BrokenPipeError,ConnectionResetError):pass
    servers=[ThreadingHTTPServer(('127.0.0.1',0),Handler) for _ in range(2)];threads=[threading.Thread(target=s.serve_forever,daemon=True) for s in servers]
    for thread in threads:thread.start()
    a,b=[f'http://127.0.0.1:{s.server_port}' for s in servers];client=McpClient([str(binary),'mcp','--allow-loopback-origin',a,'--allow-loopback-origin',b])
    def tool(name,**kw):return json.loads(client.tool('rook_'+name,kw))
    def ev(session,source):return tool('evaluate',session=session,source=source)['page']['result']
    def load(session,url,html='<title>Fresh</title><p id=out>Fresh</p>'):
        target=urllib.parse.urlsplit(url);documents[(target.port,target.path+('?' + target.query if target.query else ''))]=html.encode();return tool('navigate',session=session,url=url)
    def wait(session):require(tool('wait',session=session,selector='[data-ready]',timeout_ms=2000)['condition_met'],'Hydrated callback completion deadline')
    private='JSON.stringify([typeof __rook_dom,typeof __rook_fetch,typeof __rook_cookie,typeof __rook_storage,typeof __rook_flush_scripts,typeof __rook_queue_microtask,typeof __rook_form_entries,typeof __rook_snapshot_bind])'
    try:
        client.initialize();x=tool('session_create')['session'];y=tool('session_create')['session'];sessions=[x,y];tool('load',session=x,url=a+'/forged',html='<p>No grant</p>');check('trusted-HTML-URL-cannot-forge-cookie-or-storage-grants',json.loads(ev(x,'JSON.stringify([(()=>{try{document.cookie;return false}catch(e){return e.name==="SecurityError"}})(),(()=>{try{localStorage.getItem("x");return false}catch(e){return e.name==="SecurityError"}})()])')),[True,True]);load(x,a+'/one');load(y,a+'/other')
        check('fresh-window-proxy-aliases-and-EventTarget-brand',json.loads(ev(x,'JSON.stringify([window===globalThis,self===globalThis,window.document===document,this===globalThis,dispatchEvent(new Event("probe"))])')),[True]*5)
        check('hydrated-bridges-remain-private',json.loads(ev(x,private)),['undefined']*8)
        version=tomllib.loads((R/'Cargo.toml').read_text())['workspace']['package']['version'];check('navigator-config-read-from-current-Rust-host',ev(x,'navigator.userAgent').startswith('Rook/'+version+' '))
        check('current-native-host-URL-and-request-base',json.loads(ev(x,'JSON.stringify([document.URL,new Request("./api").url])')),[a+'/one',a+'/api'])
        ev(x,'document.cookie="snapshot=one; Path=/";localStorage.setItem("snapshot","one");globalThis.pageOnly="one";Object.prototype.snapshotMarker="one";Request.prototype.snapshotMarker="one";Document.prototype.snapshotMarker="one";setTimeout(()=>document.title="old timer",60000)')
        check('second-session-cookie-storage-are-isolated',json.loads(ev(y,'JSON.stringify([document.cookie,localStorage.getItem("snapshot"),typeof pageOnly,Object.hasOwn(Object.prototype,"snapshotMarker")])')),['',None,'undefined',False])
        ev(y,'document.cookie="snapshot=two; Path=/";localStorage.setItem("snapshot","two")');check('first-session-native-host-state-retained',json.loads(ev(x,'JSON.stringify([document.cookie,localStorage.getItem("snapshot")])')),['snapshot=one','one'])
        load(x,a+'/fresh');check('fresh-image-does-not-retain-page-prototypes-or-globals',json.loads(ev(x,'JSON.stringify([typeof pageOnly,Object.hasOwn(Object.prototype,"snapshotMarker"),Object.hasOwn(Request.prototype,"snapshotMarker"),Object.hasOwn(Document.prototype,"snapshotMarker"),document.title])')),['undefined',False,False,False,'Fresh'])
        check('same-origin-broker-storage-survives-realm-recreation',json.loads(ev(x,'JSON.stringify([document.cookie,localStorage.getItem("snapshot")])')),['snapshot=one','one'])
        check('fresh-native-timer-credits',ev(x,'const id=setTimeout(()=>{},60000);clearTimeout(id);String(id)'),'1')
        load(x,b+'/moved');check('cross-origin-port-storage-and-current-request-base',json.loads(ev(x,'JSON.stringify([document.cookie,localStorage.getItem("snapshot"),new Request("./api").url])')),['snapshot=one',None,b+'/api'])
        load(x,a+'/return');check('return-to-origin-uses-current-broker-vault',json.loads(ev(x,'JSON.stringify([document.cookie,localStorage.getItem("snapshot")])')),['snapshot=one','one'])
        ev(x,'Array.prototype[Symbol.iterator]=function(){throw Error("page iterator")};globalThis.iteratorResults=[document.URL,document.cookie,localStorage.getItem("snapshot")];queueMicrotask(()=>document.title="Microtask");')
        check('hydrated-callbacks-do-not-use-page-array-iterators',json.loads(ev(x,'JSON.stringify(iteratorResults)')),[a+'/return','snapshot=one','one']);check('fresh-native-microtask-callback',ev(x,'document.title'),'Microtask')
        load(x,a+'/insert');check('hydrated-parser-insertion-callback',ev(x,'const s=document.createElement("script");s.text="globalThis.inserted=42";document.body.append(s);String(inserted)'),'42')
        ev(x,'globalThis.receipt=null;fetch("/api?world=one").then(r=>r.json()).then(v=>{receipt=v;document.documentElement.setAttribute("data-ready","")})');wait(x);check('hydrated-Fetch-callback-current-origin-cookie',json.loads(ev(x,'JSON.stringify(receipt)')),{'path':'/api?world=one','cookie':'snapshot=one'})
        ev(x,'document.documentElement.removeAttribute("data-ready");import("./module.js").then(m=>{globalThis.moduleBase=m.base;document.documentElement.setAttribute("data-ready","")})');wait(x);check('fresh-native-module-callback-current-import-meta',ev(x,'moduleBase'),a+'/module.js')
        load(x,a+'/csp','<meta http-equiv=Content-Security-Policy content="script-src none"><p id=out>Policy</p>');check('code-generation-policy-applies-to-restored-builtins',json.loads(ev(x,'JSON.stringify([(()=>{try{eval("1");return false}catch(e){return e.name==="EvalError"}})(),(()=>{try{new Function("return 1");return false}catch(e){return e.name==="EvalError"}})(),(()=>{try{new WebAssembly.Module(new Uint8Array([0,97,115,109,1,0,0,0]));return false}catch(e){return e instanceof WebAssembly.CompileError}})()])')),[True]*3)
        values=[];times=[]
        for index in range(24):
            load(x,a+'/random/'+str(index));value=json.loads(ev(x,'JSON.stringify([Math.random(),Date.now()])'));values.append(value[0]);times.append(value[1])
        check('fresh-random-state-across-restored-isolates',len(set(values)),24);now=int(time.time()*1000);check('Date-now-is-live-after-restore',all(abs(now-t)<5000 for t in times));check('private-binder-and-callbacks-still-absent',json.loads(ev(x,private)),['undefined']*8)
        for sid in sessions:tool('session_close',session=sid)
        sessions=[]
    finally:
        if client:
            for sid in sessions:
                try:tool('session_close',session=sid)
                except Exception:pass
            client.close()
        for server in servers:server.shutdown();server.server_close()
        for thread in threads:thread.join()
    require(before==pins(),'Snapshot inputs changed');output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Actual native MCP fresh isolate hydration, private callbacks, current URL/navigator/timers/DOM/FETCH/modules, session/origin vault and prototype state, context code-generation policy and fresh random/time samples. Distinct samples are functional smoke, not entropy quality, hard process quotas, full snapshot/platform conformance, sustained fuzz or production-security proof.',input_sha256=before,inputs_unchanged=True,image=image,requests=requests,results=rows),indent=2)+'\n');print(dict(checks=len(rows),snapshot_bytes=image['bytes']),flush=True)
if __name__=='__main__':main()
