#!/usr/bin/env python3
"""Native history authority, current-path broker work, quotas and recovery."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,hashlib,json,subprocess,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit
from mcp_client import McpClient
from reference_inputs import inputs,require
R=Path(__file__).resolve().parents[1]
def main():
 p=argparse.ArgumentParser();p.add_argument('rook');p.add_argument('--output',default='reports/latest/history-isolation.json');args=p.parse_args();binary=Path(args.rook).resolve();before=inputs(binary);rows=[];hits=[];fatal=None;native=None;closed=None;idle_signal=threading.Event()
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*_):pass
  def do_GET(self):self.respond()
  def do_POST(self):self.respond()
  def respond(self):
   body=self.rfile.read(int(self.headers.get('Content-Length','0')));path=urlsplit(self.path).path;hits.append(dict(method=self.command,path=self.path,cookie=self.headers.get('Cookie'),origin=self.headers.get('Origin'),referer=self.headers.get('Referer'),body=body.decode()))
   if path=='/history-signal':idle_signal.set()
   if path=='/head-start':data=b'<!doctype html><head><script>globalThis.historyHeadBefore=document.body;history.replaceState(1,"","/private/head");globalThis.historyHeadAfter=document.body;</script><script src="head.js"></script></head><body><p id="out">Head route</p>';mime='text/html'
   elif path=='/private/head.js':data=b'globalThis.historyHeadReady=[location.pathname,document.cookie]';mime='text/javascript'
   elif path.endswith('echo'):data=json.dumps(dict(path=path,cookie=self.headers.get('Cookie'))).encode();mime='application/json'
   elif path.endswith('route.js'):data=b'document.body.setAttribute("data-resource-url",document.URL)';mime='text/javascript'
   elif self.command=='POST':data=b'<p id="out">Saved</p>';mime='text/html'
   else:data=b'<!doctype html><title>History authority</title><p id="out">Ready</p><button id="go">Go</button><form method="post" action="save"><input name="value" value="yes"><button id="send">Send</button></form>';mime='text/html'
   self.send_response(200);self.send_header('Content-Type',mime+'; charset=utf-8');self.send_header('Content-Length',str(len(data)));self.send_header('Cache-Control','no-store')
   if path in ['/start','/head-start']:
    for value in ['private=visible; Path=/private/','hidden=secret; HttpOnly; Path=/','scoped=; Max-Age=0; Path=/private']:self.send_header('Set-Cookie',value)
   self.end_headers();self.wfile.write(data)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin='http://127.0.0.1:'+str(server.server_port);c=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
 def tool(name,**params):return json.loads(c.tool('rook_'+name,params))
 def ev(source,session=None):return tool('evaluate',session=session or sid,source=source)['page']['result']
 def data(source,session=None):return json.loads(ev('JSON.stringify((()=>{'+source+'})())',session))
 def nav(path='/start',session=None):return tool('navigate',session=session or sid,url=origin+path)
 def check(name,actual,expected=True):
  row=dict(name=name,actual=actual,expected=expected,correct=actual==expected);rows.append(row);print(name,row['correct'],flush=True);require(row['correct'],row)
 def run(source):
  ev('document.body.removeAttribute("data-done");globalThis.historyProbe=null;(async()=>{'+source+'})().then(value=>{globalThis.historyProbe=JSON.stringify(value);document.body.setAttribute("data-done","")}).catch(error=>{globalThis.historyProbe=JSON.stringify({error:String(error)});document.body.setAttribute("data-done","")})');ready=tool('wait',session=sid,selector='[data-done]',timeout_ms=2000);require(ready['condition_met'],'History async completion deadline');return json.loads(ev('historyProbe'))
 try:
  probe=subprocess.run([str(binary),'sandbox-check'],capture_output=True,text=True,timeout=15,check=True);native=json.loads(probe.stdout)
  for key in ['history_origin_rewrite_enforced','history_sequence_enforced','history_reset_revocation_enforced','history_invalid_realm_revocation_enforced','history_cannot_create_cookie_grant','history_credit_enforced','history_reset_FIFO_drain_enforced']:check('native-'+key,native[key])
  c.initialize();sid=tool('session_create')['session'];nav();check('initial-path-hides-private-cookie',ev('document.cookie'),'')
  frame=json.loads(tool('render_png',session=sid)['page']['result']);page=tool('evaluate',session=sid,source='globalThis.idleHistoryActivated=false;document.getElementById("go").onclick=()=>{idleHistoryActivated=true};setTimeout(()=>{history.pushState(1,"","/private/idle");fetch("/history-signal")},100)');old_ref=next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go');check('idle-route-change-confirmed-without-another-AI-call',idle_signal.wait(2));rejected=False
  try:tool('click',session=sid,ref=old_ref)
  except Exception as error:rejected='stale' in str(error).lower()
  check('idle-history-change-expires-native-ref',rejected);rejected=False
  try:tool('click_at',session=sid,frame=frame['frame'],x=10,y=10)
  except Exception as error:rejected='stale' in str(error).lower()
  check('idle-history-change-expires-native-PNG-frame-activation',rejected);chunk=json.loads(tool('read_png',session=sid,frame=frame['frame'],offset=0,length=32)['page']['result']);check('immutable-snapshot-chunks-keep-captured-revision',chunk['revision'],frame['revision']);check('stale-history-ref-did-not-activate-handler',data('return [location.pathname,idleHistoryActivated];'),['/private/idle',False]);nav()
  ev('history.pushState({route:1},"","/private/page");localStorage.setItem("route","kept")')
  check('cookie-RPC-uses-current-history-path',ev('document.cookie'),'private=visible')
  check('same-document-URL-and-storage-agree',data('return [document.URL===location.href,document.baseURI===location.href,localStorage.getItem("route")];'),[True,True,'kept'])
  check('relative-Fetch-uses-new-base-and-cookie-grant',run('document.cookie="scoped=right";const response=await fetch("echo");return await response.json()'),dict(path='/private/echo',cookie='private=visible; scoped=right; hidden=secret'))
  ev('const script=document.createElement("script");script.src="route.js";document.body.append(script)');ready=tool('wait',session=sid,selector='[data-resource-url]',timeout_ms=2000);check('relative-script-uses-current-route',ready['condition_met']);check('relative-script-native-URL',ev('document.body.getAttribute("data-resource-url")'),origin+'/private/page');check('relative-script-HTTP-path',any(x['path']=='/private/route.js' for x in hits))
  check('back-updates-cookie-path-without-dropping-storage',run('await new Promise(resolve=>{addEventListener("popstate",resolve,{once:true});history.back()});return [location.pathname,document.cookie,localStorage.getItem("route")];'),['/start','','kept'])
  check('forward-restores-state-cookie-and-document',run('await new Promise(resolve=>{addEventListener("popstate",resolve,{once:true});history.forward()});return [location.pathname,history.state.route,document.cookie];'),['/private/page',1,'private=visible; scoped=right'])
  check('failed-clone-does-not-change-broker-cookie-path',data('let e;try{history.pushState(()=>1,"","/bad")}catch(x){e=x.name}return [e,location.pathname,document.cookie];'),['DataCloneError','/private/page','private=visible; scoped=right'])
  check('forged-document-URL-cannot-rewrite-authority',data('Object.defineProperty(document,"URL",{get:()=>"https://evil.invalid/"});Object.defineProperty(document,"baseURI",{get:()=>"https://evil.invalid/"});let e;try{history.pushState(0,"","https://evil.invalid/")}catch(x){e=x.name}history.replaceState({route:2},"","/private/current");return [e,location.pathname,document.cookie];'),['SecurityError','/private/current','private=visible; scoped=right'])
  latest=tool('snapshot',session=sid);reference=next(n['ref'] for n in latest['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go');ev('history.pushState(0,"","/private/ref")');stale=False
  try:tool('click',session=sid,ref=reference)
  except Exception:stale=True
  check('pre-history-AI-ref-is-stale',stale)
  ev('globalThis.historyRealmMarker=1;document.getElementById("send").click()');post=next(x for x in reversed(hits) if x['method']=='POST');check('form-POST-resolves-current-route-in-broker',post['path'],'/private/save');check('form-POST-keeps-HttpOnly-cookie','hidden=secret' in (post['cookie'] or ''));check('form-POST-body',post['body'],'value=yes');check('cross-document-navigation-discards-old-realm',ev('typeof historyRealmMarker'),'undefined')
  nav();tool('load',session=sid,url=origin+'/synthetic',html='<p>Metadata only</p>');ev('history.pushState(0,"","/private/synthetic")');check('history-does-not-create-cookie-or-storage-grants',data('const out=[];for(const f of [()=>document.cookie,()=>localStorage.getItem("route")])try{f();out.push("granted")}catch(e){out.push(e.name)}return out;'),['SecurityError','SecurityError'])
  check('synthetic-route-Fetch-still-omits-session-cookies',run('return await(await fetch("echo",{credentials:"include"})).json()'),dict(path='/private/echo',cookie=None))
  nav();check('new-document-resets-history-state',data('return [history.length,history.state];'),[1,None])
  check('state-byte-limit-is-atomic-and-recoverable',data('history.replaceState({ok:1},"","/small");let e;try{history.pushState("x".repeat(65536),"","/large")}catch(x){e=[x.name,x.code]}return [e,history.state.ok,location.pathname];'),[['QuotaExceededError',22],1,'/small'])
  nav();check('retained-state-quota-does-not-partially-commit',data('let e=null,last=null;for(let i=0;i<30;i++){try{history.pushState({i,text:"x".repeat(60000)},"","/entry/"+i);last=i}catch(x){e=[x.name,x.code];break}}return [e,history.state.i===last,location.pathname==="/entry/"+last];'),[['QuotaExceededError',22],True,True])
  nav();check('entry-eviction-preserves-bounded-length',data('for(let i=0;i<260;i++)history.pushState(i,"","/entry/"+i);return [history.length,history.state,location.pathname];'),[256,259,'/entry/259'])
  nav()
  for _ in range(64):ev('for(let i=0;i<64;i++)history.replaceState(null,"")')
  check('history-credit-limit-is-recoverable',data('try{history.replaceState(1,"");return "missing"}catch(e){return [e.name,e.code,history.state]}'),['QuotaExceededError',22,None]);nav();ev('history.pushState(7,"","/new")');check('new-document-renews-history-credit',ev('history.state'),'7')
  check('shared-buffer-storage-is-rejected-without-commit',data('let result="unavailable";if(typeof SharedArrayBuffer==="function")try{history.pushState(new SharedArrayBuffer(8),"","/shared");result="accepted"}catch(e){result=e.name}return [result==="unavailable"||result==="DataCloneError",history.state,location.pathname];'),[True,7,'/new'])
  nav('/head-start');check('head-script-history-preserves-lazy-body-and-current-cookie-path',data('return [historyHeadBefore,historyHeadAfter,historyHeadReady];'),[None,None,['/private/head','private=visible']]);check('parser-blocking-script-after-history-uses-new-base',any(x['path']=='/private/head.js' for x in hits))
  check('history-private-globals-are-absent',ev('typeof __rook_dom+"/"+typeof __rook_set_history_fetch_brand'),'undefined/undefined');tool('session_close',session=sid)
 except BaseException as error:fatal=repr(error)
 finally:
  try:c.close();closed=dict(exit_code=c.proc.returncode,clean_exit=c.proc.returncode==0)
  except Exception as error:closed=dict(clean_exit=False,error=repr(error))
  server.shutdown();server.server_close();thread.join(timeout=2)
 unchanged=inputs(binary)==before;report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Owned actual HTTP native History IPC grants/replay/reset/credits, new-path cookie/Fetch/script/POST authority, synthetic-load denial, stale refs, state/retained/entry quotas and recovery. Not full cross-document history/Navigation API, hard native CPU/RSS or independent audit.',**before,inputs_unchanged=unchanged,results=rows,native_worker_probes=native,http_requests=hits,cleanup=closed,fatal_error=fatal)
 output=R/args.output;output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(report,indent=2)+'\n');print(dict(checks=len(rows),fatal_error=fatal,cleanup=closed));require(unchanged,'History authority inputs changed');require(fatal is None,'History authority failure: '+str(fatal));require(closed['clean_exit'],'History authority cleanup failed')
if __name__=='__main__':main()
