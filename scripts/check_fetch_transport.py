#!/usr/bin/env python3
"""Owned two-origin Fetch captures: OPTIONS, real bodies, redirects, guards, abort."""
import argparse,datetime,hashlib,json,sys,threading,time
from email.parser import BytesParser
from email.policy import default
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs,urlsplit,urlencode
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook',nargs='?',type=Path,default=ROOT/'target/release/rook')
    parser.add_argument('--output',type=Path,default=ROOT/'reports/latest/fetch-transport-correctness.json')
    args=parser.parse_args();binary=args.rook.resolve();rows=[];traces=[];lock=threading.Lock();preflight_done={}
    paths=[Path(__file__),ROOT/'scripts/chrome_pipe.py',ROOT/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')]
    def inputs():return {str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    before=inputs()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def answer(self,status,body=b'',headers=None):
            self.send_response(status)
            for k,v in headers or []:self.send_header(k,v)
            self.send_header('Content-Length',str(len(body)));self.end_headers()
            if self.command!='HEAD':
                try:self.wfile.write(body)
                except (BrokenPipeError,ConnectionResetError):pass
        def handle_request(self):
            u=urlsplit(self.path);q=parse_qs(u.query);rid=q.get('rid',[''])[0]
            if not u.path.startswith('/api/'):
                self.answer(200,b'<p id=out>Waiting</p>',[('Content-Type','text/html;charset=utf-8')]);return
            size=int(self.headers.get('Content-Length','0'))
            if not 0<=size<=65536:raise RuntimeError('Owned server body bound')
            body=self.rfile.read(size);origin=self.headers.get('Origin');ct=self.headers.get('Content-Type','')
            mark='A' if origin==a else 'B' if origin==b else origin
            row={'id':rid,'destination':'A' if self.server.server_port==servers[0].server_port else 'B','method':self.command,'origin':mark,'acrm':self.headers.get('Access-Control-Request-Method'),'acrh':self.headers.get('Access-Control-Request-Headers'),'size':len(body),'content_type':ct,'authorization':self.headers.get('Authorization'),'x_owned':self.headers.get('X-Owned'),'x_byte':self.headers.get('X-Byte'),'cookie':self.headers.get('Cookie')}
            with lock:traces.append(row)
            headers=[('Access-Control-Allow-Origin',origin or '*')]
            if self.command=='OPTIONS':
                pf=q.get('pf',['ok'])[0];status=204
                headers += [('Access-Control-Allow-Methods',self.headers.get('Access-Control-Request-Method','GET')),('Access-Control-Allow-Headers',self.headers.get('Access-Control-Request-Headers','')),('Access-Control-Max-Age',q.get('age',['10'])[0])]
                if pf=='deny-status':status=403
                if pf=='deny-origin':headers[0]=('Access-Control-Allow-Origin','https://wrong.example')
                if pf=='duplicate-origin':headers.append(('Access-Control-Allow-Origin',origin or '*'))
                if pf=='deny-method':headers[1]=('Access-Control-Allow-Methods','GET')
                if pf=='deny-header':headers[2]=('Access-Control-Allow-Headers','x-wrong')
                if pf=='wildcard':headers[1]=('Access-Control-Allow-Methods','*');headers[2]=('Access-Control-Allow-Headers','*')
                if pf=='no-method':headers=[h for h in headers if h[0]!='Access-Control-Allow-Methods']
                if pf=='redirect':status=307;headers.append(('Location','/api/echo?rid='+rid))
                if pf=='slow':time.sleep(.25)
                self.answer(status,headers=headers)
                if rid in preflight_done:preflight_done[rid].set()
                return
            if u.path=='/api/loop':self.answer(307,headers=headers+[('Location',self.path)]);return
            if 'redirect' in q:
                self.answer(int(q['redirect'][0]),headers=headers+[('Location',q['to'][0])]);return
            if q.get('acao')==['missing']:headers=[]
            if q.get('acao')==['duplicate']:headers.append(('Access-Control-Allow-Origin',origin or '*'))
            text=body.decode('utf-8',errors='replace') if len(body)<=1024 else '<large>'
            pairs=None
            if ct.startswith('multipart/form-data'):
                message=BytesParser(policy=default).parsebytes(('Content-Type: '+ct+'\r\nMIME-Version: 1.0\r\n\r\n').encode()+body)
                pairs=[[part.get_param('name',header='content-disposition'),part.get_payload(decode=True).decode()] for part in message.iter_parts()]
            payload={'method':self.command,'origin':mark,'type':ct.split(';')[0],'text':text,'size':len(body),'auth':row['authorization'],'x':row['x_owned'],'byte':row['x_byte'],'cookie':row['cookie'],'pairs':pairs}
            encoded=json.dumps(payload,ensure_ascii=True).encode();self.answer(200,encoded,headers+[('Content-Type','application/json'),('Access-Control-Expose-Headers','x-result'),('X-Result','allowed'),('Set-Cookie','hidden=1')])
        do_GET=handle_request;do_HEAD=handle_request;do_POST=handle_request;do_PUT=handle_request;do_PATCH=handle_request;do_DELETE=handle_request;do_OPTIONS=handle_request
    servers=[ThreadingHTTPServer(('127.0.0.1',0),Handler) for _ in range(3)]
    a,b,denied=[f'http://127.0.0.1:{s.server_port}' for s in servers];threads=[threading.Thread(target=s.serve_forever,daemon=True) for s in servers]
    for t in threads:t.start()
    client=McpClient([str(binary),'mcp','--allow-loopback-origin',a,'--allow-loopback-origin',b]);chrome=None
    def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
    def url(origin,rid,**q):return origin+'/api/echo?'+urlencode({'rid':rid,**q})
    def run(name,source,expected,methods,engines=('rook','chrome'),extra_trace=None,reference_difference=None):
        for engine in engines:
            rid=str(len(rows))+'-'+engine;context=None;preflight_done[rid]=threading.Event()
            standard_expected=expected;wanted=reference_difference['actual'] if engine=='chrome' and reference_difference else expected;wanted_methods=reference_difference['methods'] if engine=='chrome' and reference_difference else methods
            u=url(b,rid);same=url(a,rid)
            code=source.replace('$URL',json.dumps(u)).replace('$SAME',json.dumps(same)).replace('$DENIED',json.dumps(url(denied,rid))).replace('$A',json.dumps(a)).replace('$B',json.dumps(b)).replace('$ID',json.dumps(rid))
            try:
                expression='(async()=>{'+code+'})()'
                if engine=='rook':
                    tool('load',session=session,url=a+'/fixture',html='<p id=out>Waiting</p>')
                    tool('evaluate',session=session,source='globalThis.result=null;'+expression+'.then(v=>{result=v;document.getElementById("out").setAttribute("data-ready","1")},e=>{result={unexpected:String(e)};document.getElementById("out").setAttribute("data-ready","1")})')
                    if not tool('wait',session=session,selector='[data-ready]',timeout_ms=2000)['condition_met']:raise RuntimeError('Fetch did not settle')
                    actual=json.loads(tool('evaluate',session=session,source='JSON.stringify(result)')['page']['result'])
                else:
                    target,context=chrome.create('');chrome.call('Page.navigate',{'url':a+'/fixture'},target)
                    deadline=time.monotonic()+10
                    while not chrome.evaluate(target,'document.getElementById("out")!==null'):
                        if time.monotonic()>=deadline:raise TimeoutError('Chrome fixture readiness')
                        time.sleep(.01)
                    actual=chrome.evaluate(target,expression)
                if 'pf=slow' in code:preflight_done[rid].wait(2);time.sleep(.05)
                with lock:seen=[dict(t) for t in traces if t['id']==rid]
                observed_methods=[r['method'] for r in seen]
                correct=actual==wanted and observed_methods==wanted_methods and (extra_trace(seen) if extra_trace else True)
            except Exception as error:actual={'exception':str(error)};seen=[];observed_methods=[];correct=False
            finally:
                if context:chrome.call('Target.disposeBrowserContext',{'browserContextId':context})
            row={'engine':engine,'name':name,'actual':actual,'expected':wanted,'standard_expected':standard_expected,'reference_note':reference_difference['note'] if reference_difference else None,'requests':seen,'expected_methods':wanted_methods,'correct':correct};rows.append(row)
            if not correct:print(json.dumps(row,ensure_ascii=False),flush=True)
    try:
        client.initialize();session=tool('session_create')['session'];chrome=ChromePipe()
        run('same-origin-JSON-POST','const r=await fetch($SAME,{method:"POST",headers:{"Content-Type":"application/json","X-Owned":"yes"},body:JSON.stringify({q:"Phúc😀"})});const d=await r.json();return [r.type,d.method,d.origin,d.type,d.text,d.x,r.headers.get("set-cookie")];',['basic','POST','A','application/json','{"q":"Phúc😀"}','yes',None],['POST'])
        run('cross-origin-simple-string-POST','const r=await fetch($URL,{method:"POST",body:"Phúc😀"});const d=await r.json();return [r.type,d.method,d.origin,d.type,d.text];',['cors','POST','A','text/plain','Phúc😀'],['POST'])
        run('cross-origin-JSON-preflight','const r=await fetch($URL,{method:"POST",headers:{"Content-Type":"application/json","X-Owned":"yes"},body:"{}"});const d=await r.json();return [d.method,d.type,d.text,d.x,r.headers.get("x-result")];',['POST','application/json','{}','yes','allowed'],['OPTIONS','POST'],extra_trace=lambda t:t[0]['acrm']=='POST' and t[0]['acrh']=='content-type,x-owned' and t[0]['size']==0)
        run('PUT-preflight-byte-body','const r=await fetch($URL,{method:"PUT",body:new Uint8Array([0,1,255])});const d=await r.json();return [d.method,d.size,d.type];',['PUT',3,''],['OPTIONS','PUT'])
        run('PATCH-preflight-method','const r=await fetch($URL,{method:"PATCH",headers:{"X-Owned":"patch"},body:"x"});return (await r.json()).method;','PATCH',['OPTIONS','PATCH'])
        run('DELETE-preflight-method','return (await (await fetch($URL,{method:"DELETE"})).json()).method;','DELETE',['OPTIONS','DELETE'])
        run('OPTIONS-as-user-method-preflights','return (await fetch($URL,{method:"OPTIONS"})).status;',204,['OPTIONS','OPTIONS'])
        run('Latin1-header-wire','const r=await fetch($URL,{headers:{"X-Byte":"é"}});return (await r.json()).byte;','é',['OPTIONS','GET'])
        run('forbidden-headers-cannot-send','const r=await fetch($SAME,{headers:{Cookie:"forged",Origin:"https://forged",Host:"forged","Content-Length":"999","X-Owned":"yes"}});const d=await r.json();return [d.cookie,d.origin,d.x];',[None,None,'yes'],['GET'])
        run('no-cors-post-filters-headers','const r=await fetch($URL,{method:"POST",mode:"no-cors",headers:{"Content-Type":"application/json","X-Owned":"no"},body:"{}"});return [r.type,r.status,await r.text()];',['opaque',0,''],['POST'],extra_trace=lambda t:t[0]['x_owned'] is None and t[0]['content_type']=='text/plain;charset=UTF-8' and t[0]['size']==2)
        run('URLSearchParams-POST','const p=new URLSearchParams([["q","Phúc 😀"],["q","two"]]);const d=await (await fetch($URL,{method:"POST",body:p})).json();return [d.type,d.text];',['application/x-www-form-urlencoded','q=Ph%C3%BAc+%F0%9F%98%80&q=two'],['POST'])
        run('FormData-POST-actual-multipart','const f=new FormData();f.append("q","Phúc😀");f.append("a","1");f.append("a","2");const d=await (await fetch($URL,{method:"POST",body:f})).json();return [d.type,d.pairs];',['multipart/form-data',[['q','Phúc😀'],['a','1'],['a','2']]],['POST'])
        run('Request-clone-consumed-by-fetch','const r=new Request($SAME,{method:"POST",body:"request-body"}),c=r.clone();const d=await (await fetch(r)).json();return [r.bodyUsed,d.text,await c.text()];',[True,'request-body','request-body'],['POST'])
        for pf in ['deny-status','deny-origin','duplicate-origin','deny-method','deny-header','redirect']:
            run('preflight-'+pf,'try{await fetch($URL+"&pf='+pf+'",{method:"PUT",headers:{"X-Owned":"secret"},body:"must-not-send"});return "allowed"}catch(e){return e.name}', 'TypeError',['OPTIONS'])
        run('preflight-wildcard-method-header','return (await (await fetch($URL+"&pf=wildcard",{method:"PUT",headers:{"X-Owned":"yes"},body:"x"})).json()).x;','yes',['OPTIONS','PUT'])
        run('Authorization-needs-explicit-allow','try{await fetch($URL+"&pf=wildcard",{headers:{Authorization:"owned-secret"}});return "allowed"}catch(e){return e.name}', 'TypeError',['OPTIONS'],reference_difference={'actual':'allowed','methods':['OPTIONS','GET'],'note':'Fetch preflight checks Authorization as a non-wildcard header and requires an explicit allow. Chrome 159 observed accepts ACAH=* and sends Authorization; Rook retains the standard explicit-allow rule. Not a shared output.'})
        run('Authorization-explicit-preflight','return (await (await fetch($URL,{headers:{Authorization:"owned-secret"}})).json()).auth;', 'owned-secret',['OPTIONS','GET'])
        run('POST-preflight-no-allow-method-required','return (await (await fetch($URL+"&pf=no-method",{method:"POST",headers:{"X-Owned":"yes"},body:"x"})).json()).method;','POST',['OPTIONS','POST'])
        run('PUT-preflight-missing-allow-method-rejected','try{await fetch($URL+"&pf=no-method",{method:"PUT"});return "allowed"}catch(e){return e.name}','TypeError',['OPTIONS'])
        for acao in ['missing','duplicate']:
            run('actual-CORS-'+acao,'try{await fetch($URL+"&acao='+acao+'",{method:"POST",body:"sent-simple-body"});return "allowed"}catch(e){return e.name}','TypeError',['POST'])
        run('preflight-cache-same-document','const u=$URL;await fetch(u,{method:"PUT",headers:{"X-Owned":"one"},body:"1"});return (await (await fetch(u,{method:"PUT",headers:{"X-Owned":"two"},body:"2"})).json()).x;', 'two',['OPTIONS','PUT','PUT'])
        run('preflight-zero-age','const u=$URL+"&age=0";await fetch(u,{method:"PUT"});return (await (await fetch(u,{method:"PUT"})).json()).method;', 'PUT',['OPTIONS','PUT','OPTIONS','PUT'])
        run('preflight-cache-key-method-and-header','const u=$URL;await fetch(u,{method:"PUT",headers:{"X-Owned":"one"}});await fetch(u,{method:"DELETE",headers:{"X-Owned":"one"}});return (await (await fetch(u,{method:"PUT",headers:{"X-Other":"one"}})).json()).method;', 'PUT',['OPTIONS','PUT','OPTIONS','DELETE','OPTIONS','PUT'])
        for status in [301,302,303,307,308]:
            run('POST-redirect-'+str(status),'const next=$A+"/api/echo?rid="+$ID;const u=$SAME+"&redirect='+str(status)+'&to="+encodeURIComponent(next);const d=await (await fetch(u,{method:"POST",headers:{"Content-Type":"application/json"},body:"{}"})).json();return [d.method,d.text,d.type];',['GET','',''] if status in [301,302,303] else ['POST','{}','application/json'],['POST','GET'] if status in [301,302,303] else ['POST','POST'])
        run('cross-redirect-strips-Authorization','const next=$B+"/api/echo?rid="+$ID;const u=$SAME+"&redirect=307&to="+encodeURIComponent(next);const d=await (await fetch(u,{method:"POST",headers:{Authorization:"must-not-cross"},body:"body"})).json();return [d.auth,d.origin,d.text];',[None,'A','body'],['POST','POST'])
        run('redirect-new-target-requires-preflight','const next=$B+"/api/echo?rid="+$ID;const u=$SAME+"&redirect=307&to="+encodeURIComponent(next);const d=await (await fetch(u,{method:"POST",headers:{"Content-Type":"application/json","X-Owned":"yes"},body:"{}"})).json();return [d.method,d.text];',['POST','{}'],['POST','OPTIONS','POST'])
        run('abort-during-preflight-no-actual-body','const c=new AbortController();const p=fetch($URL+"&pf=slow",{method:"PUT",headers:{"X-Owned":"yes"},body:"never-send",signal:c.signal});setTimeout(()=>c.abort("preflight-stop"),50);try{await p;return "allowed"}catch(e){return e}', 'preflight-stop',['OPTIONS'])
        # Private destinations are a Rook capability policy, not a Chrome parity case.
        run('private-POST-destination-blocked','try{await fetch($DENIED,{method:"POST",headers:{"X-Owned":"yes"},body:"private"});return "allowed"}catch(e){return e.name}','TypeError',[],engines=('rook',))
        run('same-origin-mode-crossing-before-send','try{await fetch($URL,{method:"POST",mode:"same-origin",body:"private"});return "allowed"}catch(e){return e.name}','TypeError',[])
        run('page-getters-and-JSON-cannot-replace-request','const r=new Request($SAME,{method:"POST",headers:{"X-Owned":"native"},body:"native-body"});Object.defineProperty(r,"url",{get(){throw Error("forged URL")}});Object.defineProperty(r,"method",{get(){return "DELETE"}});Object.defineProperty(r,"headers",{get(){throw Error("forged headers")}});Array.prototype.toJSON=()=>{throw Error("forged JSON array")};const response=await fetch(r);delete Array.prototype.toJSON;const d=await response.json();return [d.method,d.text,d.x];',['POST','native-body','native'],['POST'])
        run('prepared-upload-budget-before-fifth-send','let count=0;for(let i=0;i<4;i++){const r=await fetch($SAME,{method:"POST",body:new Uint8Array(65536)});if((await r.json()).size===65536)count++}try{await fetch($SAME,{method:"POST",body:"x"});return "allowed"}catch(e){return [count,e.name]}',[4,'TypeError'],['POST']*4,engines=('rook',))
        run('redirect-replays-share-wire-budget','try{await fetch($SAME.replace("/api/echo?","/api/loop?"),{method:"POST",body:new Uint8Array(65536)});return "allowed"}catch(e){return e.name}','TypeError',['POST']*4,engines=('rook',))
        # Same target URL across reload and another session must not inherit a
        # different document's cached permissions or prepared upload credits.
        cache_id='context-isolation';target=url(b,cache_id);other=tool('session_create')['session']
        for which in [session,session,other]:
            tool('load',session=which,url=a+'/fixture',html='<p id=out>Waiting</p>')
            code='fetch('+json.dumps(target)+',{method:"PUT",headers:{"X-Owned":"yes"}}).then(r=>r.json()).then(v=>{globalThis.cacheResult=v.method;document.getElementById("out").setAttribute("data-ready","1")})'
            tool('evaluate',session=which,source=code)
            if not tool('wait',session=which,selector='[data-ready]',timeout_ms=2000)['condition_met']:raise RuntimeError('Scoped preflight did not settle')
            if tool('evaluate',session=which,source='cacheResult')['page']['result']!='PUT':raise RuntimeError('Scoped request failed')
        with lock:observed=[dict(t) for t in traces if t['id']==cache_id]
        correct=[t['method'] for t in observed]==['OPTIONS','PUT']*3
        rows.append({'engine':'rook','name':'cache-reload-and-session-isolation','requests':observed,'expected_methods':['OPTIONS','PUT']*3,'correct':correct})
        tool('session_close',session=other)
        tool('session_close',session=session)
    finally:
        client.close()
        if chrome:chrome.close()
        for s in servers:s.shutdown();s.server_close()
        for t in threads:t.join()
    if inputs()!=before:raise RuntimeError('Fetch transport inputs changed')
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'owned local actual Fetch OPTIONS/body/header/redirect/cache/cancel captures; no public mutating request, cookie jar/full Fetch/streams/audit/performance claim','input_sha256':before,'inputs_unchanged':True,'chrome_version':chrome.version,'results':rows}
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n');print({e:{'correct':sum(r['correct'] for r in rows if r['engine']==e),'cases':sum(r['engine']==e for r in rows)} for e in ['rook','chrome']},flush=True)
    if not all(r['correct'] for r in rows):raise SystemExit(1)
if __name__=='__main__':main()
