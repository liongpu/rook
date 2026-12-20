#!/usr/bin/env python3
"""Native module broker/realm/policy/resource/idle probes, not a security audit."""
import datetime,hashlib,json,sys,threading,time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit
import psutil
sys.dont_write_bytecode=True
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();rows=[];requests=[];gate=threading.Event();started=threading.Event();lock=threading.Lock()
    paths=[Path(__file__),ROOT/'scripts/mcp_client.py',binary,binary.parent/'rook-worker']
    def inputs():return {str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    before=inputs()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            with lock:requests.append(self.path)
            path=urlsplit(self.path).path;mime='text/javascript';code='export const value=7;globalThis.moduleRuns=(globalThis.moduleRuns||0)+1;'
            if path=='/config.json':code='{"value":7}';mime='application/json'
            elif path=='/buffered.js':code='globalThis.bufferedLeak=1'
            elif path=='/policy.js':time.sleep(.07);code="globalThis.policyRan=true;const m=document.createElement('meta');m.setAttribute('http-equiv','Content-Security-Policy');m.setAttribute('content',\"default-src 'none'\");document.body.appendChild(m)"
            elif path=='/blocking.js':time.sleep(.15);code='globalThis.blockingLeak=1'
            elif path=='/late-classic.js':time.sleep(.04);code='globalThis.classicLeak=1'
            elif path=='/slow.js':started.set();gate.wait(2);code='import "./child.js";globalThis.leaked=1;'
            elif path=='/large.js':code='/*'+('x'*(2*1024*1024))+'*/'
            elif path=='/loop.js':code='while(true){}'
            elif path=='/pending.js':code='await new Promise(()=>{});export const value=1'
            data=code.encode();self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(data)));self.end_headers()
            try:self.wfile.write(data)
            except (BrokenPipeError,ConnectionResetError):pass
    servers=[ThreadingHTTPServer(('127.0.0.1',0),Handler) for _ in range(2)];threads=[threading.Thread(target=s.serve_forever,daemon=True) for s in servers]
    for t in threads:t.start()
    a,b=[f'http://127.0.0.1:{s.server_port}' for s in servers];c=McpClient([str(binary),'mcp','--allow-loopback-origin',a])
    def t(name,**params):return json.loads(c.tool('rook_'+name,params))
    def check(name,condition,actual=None):
        rows.append({'name':name,'correct':bool(condition),'actual':actual});assert condition,rows[-1]
    def load(html='<p id=out>Waiting</p>',session=None):return t('load',session=session or s,html=html,url=a+'/index.html')
    def evaluate(source,session=None):return t('evaluate',session=session or s,source=source)['page']['result']
    def settle(source,session=None):
        target=session or s;evaluate('globalThis.result=null;'+source+'.then(v=>{result=v;document.getElementById("out").setAttribute("data-ready","1")},e=>{result={name:e.name};document.getElementById("out").setAttribute("data-ready","1")})',session=target)
        check('async-module-settles',t('wait',session=target,selector='[data-ready]',timeout_ms=1500)['condition_met']);return json.loads(evaluate('JSON.stringify(result)',session=target))
    def snapshot_count(path):
        with lock:return sum(urlsplit(u).path==path for u in requests)
    try:
        c.initialize();s=t('session_create')['session']
        load();before_count=snapshot_count('/value.js');actual=settle('Promise.all([import("./value.js"),import("./value.js")]).then(([a,b])=>[a===b,a.value,globalThis.moduleRuns])');check('same-realm-module-map-deduplicates-and-evaluates-once',actual==[True,7,1] and snapshot_count('/value.js')==before_count+1,actual)
        load();actual=settle('import("./value.js").then(m=>[m.value,globalThis.moduleRuns])');check('fresh-document-has-new-module-map',actual==[7,1] and snapshot_count('/value.js')==before_count+2,actual)
        other=t('session_create')['session'];load(session=other);actual=settle('import("./value.js").then(m=>[m.value,globalThis.moduleRuns])',session=other);check('separate-session-has-new-module-map',actual==[7,1] and snapshot_count('/value.js')==before_count+3,actual);t('session_close',session=other)
        load();start=len(requests);actual=settle('import('+json.dumps(b+'/private.js')+')');check('module-SSRF-without-exact-loopback-capability',actual=={'name':'TypeError'} and not any('/private.js' in u for u in requests[start:]),actual)
        load();start=len(requests);actual=settle('(async()=>{const out=[];for(const url of ["react","node:fs","data:text/javascript,export default 1","file:///rook-owned-no-file"]){try{await import(url);out.push("allowed")}catch(e){out.push(e.name)}}return out})()');check('unmapped-and-privileged-module-specifiers-send-nothing',actual==['TypeError']*4 and len(requests)==start,actual)
        load();actual=settle('(async()=>{let allowed=0,errors=[];for(let i=0;i<18;i++){try{await import("./budget.js?i="+i);allowed++}catch(e){errors.push(e.name)}}try{await import("./budget.js?i=16")}catch(e){errors.push(e.name)}return {allowed,errors}})()');check('sixteen-shared-script-resource-credits-and-cached-quota-failure',actual=={'allowed':16,'errors':['TypeError']*3} and snapshot_count('/budget.js')==16,actual)
        load();actual=settle('(async()=>{let ok=0;try{for(let i=0;i<140;i++){await import("./value.js");ok++}}catch(e){return [ok,e.name]}})()');check('dynamic-import-root-lifetime-budget',actual==[128,'TypeError'],actual)
        load();actual=settle('(async()=>{try{await import("./value.js",{with:{type:"owned-unsupported"}})}catch(e){return e.name}})()');check('unsupported-module-attributes-explicit-rejection',actual=='TypeError',actual)
        load();evaluate('globalThis.oldDone=false;import("./slow.js").then(()=>{oldDone=true})');check('old-module-request-started',started.wait(1));load('<p id=out>New document</p>');gate.set();time.sleep(.15);check('navigation-discards-old-module-and-does-not-load-descendants',evaluate('typeof globalThis.oldDone+":"+typeof globalThis.leaked')=='undefined:undefined' and snapshot_count('/child.js')==0)
        gate.clear();started.clear();load();evaluate('import("./slow.js").catch(()=>{});const meta=document.createElement("meta");meta.setAttribute("http-equiv","Content-Security-Policy");meta.setAttribute("content","default-src \'none\'");document.body.appendChild(meta)');gate.set();time.sleep(.15);check('late-module-source-under-CSP-does-not-load-descendants-or-execute',evaluate('typeof globalThis.leaked')=='undefined' and snapshot_count('/child.js')==0)
        for mode in ['async','defer']:
            load('<script '+mode+' src="./late-classic.js"></script><meta http-equiv="Content-Security-Policy" content="default-src \'none\'"><p id=out>Blocked</p>');time.sleep(.1)
            check('late-classic-'+mode+'-CSP-blocks-execution-and-retires-load-blocker',evaluate('typeof globalThis.classicLeak')=='undefined')
        load('<p id=out>Policy</p><script defer src="./buffered.js"></script><script async src="./policy.js"></script><script src="./blocking.js"></script><p id=out>Policy</p>')
        actual=json.loads(evaluate('JSON.stringify([typeof globalThis.bufferedLeak,typeof globalThis.blockingLeak,globalThis.policyRan,!!document.querySelector("meta[http-equiv]")])'))
        check('dynamic-CSP-retires-buffered-defer-and-blocking-resume-without-hang',actual==['undefined','undefined',True,True],actual)
        load('<meta http-equiv="Content-Security-Policy" content="default-src \'none\'"><p id=out>Blocked</p>');start=len(requests);actual=settle('import("./policy.js")');check('CSP-blocks-module-import-before-network',actual=={'name':'TypeError'} and len(requests)==start,actual)
        load();evaluate('globalThis.URL=function(){throw Error("page URL")};Array.prototype.toJSON=function(){return ["fake"]};globalThis.String=function(){throw Error("page String")}');actual=settle('import("./forgery.js").then(m=>({value:m.value,ok:typeof importMetaGhost===\'undefined\'}))');check('module-transport-ignores-page-URL-String-Array-overrides',actual=={'value':7,'ok':True},actual)
        load();evaluate('import("./pending.js");0');time.sleep(.05)
        def cpu():
            root=psutil.Process(c.proc.pid);return {p.pid:p.cpu_times().user+p.cpu_times().system for p in [root,*root.children(recursive=True)]}
        first=cpu();time.sleep(.2);last=cpu();delta=sum(last[n]-v for n,v in first.items() if n in last);check('pending-TLA-import-does-not-busy-poll-idle-worker',set(first)==set(last) and len(last)>=2 and delta<.05,{'cpu_seconds':delta,'processes':len(last)})
        def mapped(mark='bound'):
            return '<p id=out>Map</p><script type=importmap>{"imports":{"config":"./config.json"}}</script><script type=module>import data from "config" with {type:"json"};document.getElementById("out").textContent="'+mark+'"+data.value;</script>'
        load(mapped());check('JSON-import-through-native-map',evaluate('document.getElementById("out").textContent')=='bound7')
        load();actual=settle('import("config",{with:{type:"json"}})');check('import-map-does-not-leak-across-document',actual=={'name':'TypeError'},actual)
        other=t('session_create')['session'];load(mapped(),session=other);load();actual=settle('import("config",{with:{type:"json"}})');check('import-map-does-not-leak-between-sessions',actual=={'name':'TypeError'},actual);t('session_close',session=other)
        load('<p id=out>Map</p><script type=importmap>'+json.dumps({'imports':{'private':b+'/config.json'}})+'</script>');start=len(requests);actual=settle('import("private",{with:{type:"json"}})');check('mapped-JSON-still-requires-exact-private-origin-capability',actual=={'name':'TypeError'} and len(requests)==start,actual)
        load('<p id=out>Map</p><script type=importmap>'+json.dumps({'imports':{'private':'file:///rook-owned-no-file'}})+'</script>');start=len(requests);actual=settle('import("private",{with:{type:"json"}})');check('mapped-file-target-does-not-grant-file-or-network-authority',actual=={'name':'TypeError'} and len(requests)==start,actual)
        load('<p id=out>Records</p><script type=module>let ok=0;try{for(let i=0;i<2000;i++){import.meta.resolve("./record-"+i);ok++}}catch(e){globalThis.recordLimit=[ok,e.name]}</script>');actual=json.loads(evaluate('JSON.stringify(recordLimit)'));check('native-resolution-record-count-is-bounded',actual==[1024,'TypeError'],actual)
        # Large normalized URLs may be much larger than the input JSON. Reject atomically.
        rules={'p'+str(i):'./target'+str(i)+'.js' for i in range(300)}
        html='<p id=out>State</p><script type=importmap>{"imports":{"kept":"./kept.js"}}</script><script type=importmap>'+json.dumps({'imports':rules})+'</script><script type=module>let error;try{import.meta.resolve("p0")}catch(e){error=e.name}globalThis.mapState=[import.meta.resolve("kept").endsWith("/kept.js"),error]</script>'
        response=t('load',session=s,url=a+'/'+'x'*3700+'/index.html',html=html);actual=json.loads(evaluate('JSON.stringify(mapState)'));check('normalized-map-state-limit-is-atomic',actual==[True,'TypeError'] and any('state budget' in w for w in response['page']['warnings']),actual)
        failed=False
        try:load('<p id=out>Count</p><script>for(let i=0;i<20;i++){const m=document.createElement("script");m.type="importmap";m.text="{}";document.body.appendChild(m)}</script>')
        except Exception as error:failed='import map source/count budget' in str(error)
        check('import-map-count-budget-rejects-without-refund',failed);load();check('import-map-budget-fresh-realm-recovers',evaluate('1+1')=='2')
        for path in ['large.js','loop.js']:
            load();failed=False
            try:
                response=t('load',session=s,url=a+'/index.html',html='<p id=out>Waiting</p><script type=module src="./'+path+'"></script>')
                failed=path=='large.js' and any('Failed to fetch module' in w for w in response['page']['warnings'])
            except Exception as error:failed=any(word in str(error).lower() for word in ['budget','limit','deadline','terminated','exceeded'])
            check('module-'+path+'-budget-or-watchdog-rejects',failed)
            load();check('module-'+path+'-fresh-realm-recovers',evaluate('1+1')=='2')
        t('session_close',session=s)
    finally:
        gate.set();c.close()
        for server in servers:server.shutdown();server.server_close()
        for thread in threads:thread.join(2)
    if inputs()!=before:raise RuntimeError('module isolation inputs changed')
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'owned native module policy/realm/resource/idle probes, not hard quotas/fuzz/audit','input_sha256':before,'inputs_unchanged':True,'results':rows}
    (ROOT/'reports/latest/module-isolation.json').write_text(json.dumps(report,indent=2)+'\n');print({'checks':len(rows),'correct':sum(r['correct'] for r in rows)},flush=True)
if __name__=='__main__':main()
