#!/usr/bin/env python3
"""Actual typed CSS broker/generation/quota probes, not an independent audit."""
import datetime,hashlib,json,sys,threading,time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();paths=[Path(__file__),ROOT/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();rows=[];requests=[];gate=threading.Event();started=threading.Event();lock=threading.Lock()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            with lock:requests.append((self.server.server_port,self.path))
            source='#x{color:red}';mime='text/css'
            if self.path.startswith('/slow.css'):started.set();gate.wait(2);source='@import "child.css";#x{color:red}'
            if self.path.startswith('/large.css'):source='/*'+('x'*63900)+'*/#x{color:red}'
            if self.path=='/policy.html':source='<link rel=stylesheet href="a.css"><div id=x>Blocked</div>';mime='text/html'
            data=source.encode();self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(data)))
            if self.path=='/policy.html':self.send_header('Content-Security-Policy',"default-src 'none'")
            self.end_headers()
            try:self.wfile.write(data)
            except (BrokenPipeError,ConnectionResetError):pass
    servers=[ThreadingHTTPServer(('127.0.0.1',0),Handler) for _ in range(2)];threads=[threading.Thread(target=s.serve_forever,daemon=True) for s in servers]
    for t in threads:t.start()
    a,b=[f'http://127.0.0.1:{s.server_port}' for s in servers];client=McpClient([str(binary),'mcp','--allow-loopback-origin',a])
    def tool(name,**kw):return json.loads(client.tool('rook_'+name,kw))
    def load(html='<div id=x>Fresh</div>',session=None):return tool('load',session=session or sid,url=a+'/index.html',html=html)
    def evaluate(source,session=None):return tool('evaluate',session=session or sid,source=source)['page']['result']
    def check(name,condition,actual=None):rows.append(dict(name=name,correct=bool(condition),actual=actual));assert condition,rows[-1]
    def count(path):
        with lock:return sum(url.split('?',1)[0]==path for _,url in requests)
    def recover(name):load();check(name+'-fresh-document-recovery',evaluate('getComputedStyle(document.getElementById("x")).color')=='rgb(0, 0, 0)')
    try:
        client.initialize();sid=tool('session_create')['session'];r=load('<link rel=stylesheet href=a.css><div id=x>Ready</div>');check('external-stylesheet-applies-via-native-broker',evaluate('getComputedStyle(document.getElementById("x")).color')=='rgb(255, 0, 0)' and count('/a.css')==1)
        recover('loaded-sheet');other=tool('session_create')['session'];load('<link rel=stylesheet href=a.css><div id=x>',other);check('stylesheet-cache-does-not-cross-sessions',evaluate('getComputedStyle(document.getElementById("x")).color')=='rgb(0, 0, 0)' and evaluate('getComputedStyle(document.getElementById("x")).color',other)=='rgb(255, 0, 0)');tool('session_close',session=other)
        start=len(requests);load('<link rel=stylesheet href="'+b+'/denied.css"><div id=x>Denied</div>');check('CSS-private-origin-requires-exact-capability',not any(port==servers[1].server_port for port,_ in requests[start:]))
        start=len(requests);load('<link rel=stylesheet href="file:///rook-owned-no-file"><div id=x>Denied</div>');check('CSS-file-destination-grants-no-IO',len(requests)==start)
        start=len(requests);tool('navigate',session=sid,url=a+'/policy.html');check('broker-header-CSP-denies-CSS-before-network',requests[start:]==[(servers[0].server_port,'/policy.html')])
        gate.clear();started.clear();load();evaluate('const l=document.createElement("link");l.rel="stylesheet";l.href="slow.css";document.head.appendChild(l)');check('CSS-owned-delayed-root-started',started.wait(1));load();gate.set();time.sleep(.12);check('new-document-drops-old-sheet-and-imports',count('/child.css')==0 and evaluate('getComputedStyle(document.getElementById("x")).color')=='rgb(0, 0, 0)')
        gate.clear();started.clear();load();evaluate('const l=document.createElement("link");l.rel="stylesheet";l.href="slow.css";document.head.appendChild(l)');check('late-CSP-owned-root-started',started.wait(1));evaluate('const m=document.createElement("meta");m.setAttribute("http-equiv","Content-Security-Policy");m.setAttribute("content","default-src none");document.head.appendChild(m)');gate.set();time.sleep(.12);check('late-meta-CSP-prevents-CSS-descendants-and-application',count('/child.css')==0 and evaluate('getComputedStyle(document.getElementById("x")).color')=='rgb(0, 0, 0)')
        gate.clear();started.clear();load('<button id=x>Owned</button>');r=tool('evaluate',session=sid,source='const l=document.createElement("link");l.rel="stylesheet";l.href="slow.css";document.head.appendChild(l)');old=next(n['ref'] for n in r['page']['snapshot']['nodes'] if n['attributes'].get('id')=='x');revision=r['page']['dom_revision'];check('async-ref-test-root-started',started.wait(1));gate.set();time.sleep(.15);stale=False
        try:tool('click',session=sid,ref=old)
        except Exception as error:stale=any(w in str(error).lower() for w in ['changed','stale','revision'])
        check('async-stylesheet-invalidates-native-ref-without-another-API-call',stale);now=tool('evaluate',session=sid,source='getComputedStyle(document.getElementById("x")).color');check('async-sheet-advances-native-revision-and-applies',now['page']['dom_revision']>revision and now['page']['result']=='rgb(255, 0, 0)')
        cases=[('resource-credit','<link rel=stylesheet href="root.css"><div id=x></div>',None),('version-credit','<div id=x></div>','const s=document.createElement("style");document.head.appendChild(s);for(let i=0;i<129;i++){s.textContent="#x{color:red}/*"+i+"*/";getComputedStyle(document.getElementById("x")).color}'),('lifetime-bytes','<style>/*'+('x'*10000)+'*/</style>'+''.join('<link rel=stylesheet href="large.css?i='+str(i)+'">' for i in range(4))+'<div id=x>',None),('URL-metadata','<div id=x>','const l=document.createElement("link");l.rel="stylesheet";l.href="a.css?"+"x".repeat(5000);document.head.appendChild(l);getComputedStyle(document.getElementById("x")).color')]
        # Thirty-three dynamic links each require a separate reserved CSS token.
        cases[0]=('resource-credit','<div id=x>', 'for(let i=0;i<33;i++){const l=document.createElement("link");l.rel="stylesheet";l.href="a.css?i="+i;document.head.appendChild(l)}')
        expected={'resource-credit':'stylesheet resource budget','version-credit':'stylesheet version budget','lifetime-bytes':'stylesheet lifetime source budget','URL-metadata':'stylesheet URL/integrity metadata limit'}
        for name,html,source in cases:
            failed=False;diagnostic=''
            try:
                load(html)
                if source:evaluate(source)
            except Exception as error:diagnostic=str(error);failed=expected[name] in diagnostic
            check(name+'-specific-quota-rejection',failed,diagnostic);recover(name)
        r=load(''.join('<link rel=stylesheet href="large.css?broker='+str(i)+'">' for i in range(5))+'<div id=x>');check('independent-broker-delivered-source-budget',any('broker stylesheet source budget exceeded' in w for w in r['page']['warnings']),r['page']['warnings']);recover('broker-delivered-source-budget')
        tool('session_close',session=sid)
    finally:
        gate.set();client.close()
        for s in servers:s.shutdown();s.server_close()
        for t in threads:t.join(3)
    assert pins()==before
    output=Path(sys.argv[2]) if len(sys.argv)>2 else ROOT/'reports/latest/stylesheet-isolation.json'
    output.parent.mkdir(parents=True,exist_ok=True)
    output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned actual typed CSS broker/URL/CSP/generation/quota/ref probes; no full CSS/security/audit claim',input_sha256=before,inputs_unchanged=True,results=rows),indent=2)+'\n');print({'checks':len(rows),'correct':sum(r['correct'] for r in rows)})
if __name__=='__main__':main()
