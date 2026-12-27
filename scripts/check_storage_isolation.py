#!/usr/bin/env python3
"""Actual session/origin/provenance/navigation/storage credit and quota gates."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading,subprocess
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/storage-isolation.json');rows=[];hits=[];servers=[];threads=[];origins=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):
   hits.append([self.server.server_port,self.path]);
   if self.path=='/redirect':self.send_response(302);self.send_header('Location',origins[1]+'/landed');self.end_headers();return
   html='<p id=out>Owned</p><button id=go>Go</button>'
   if self.path=='/idle':html+='<script>setTimeout(()=>{localStorage.setItem("idle","delivered");sessionStorage.setItem("idle","session");document.getElementById("out").setAttribute("data-written","")},25)</script>'
   body=html.encode();self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 for _ in range(2):
  server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();servers.append(server);threads.append(thread);origins.append(f'http://127.0.0.1:{server.server_port}')
 c=McpClient([str(binary),'mcp',*[arg for origin in origins for arg in ['--allow-loopback-origin',origin]]]);paths=[Path(__file__),R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(c.tool('rook_'+n,kw))
 def ev(source,s=None):return tool('evaluate',session=s or sid,source=source)['page']['result']
 def data(source,s=None):return json.loads(ev('JSON.stringify((()=>{'+source+'})())',s))
 def check(name,actual,expected=True):
  row=dict(name=name,actual=actual,expected=expected,correct=actual==expected);rows.append(row);print(name,row['correct'],flush=True);assert row['correct'],row
 def nav(origin=0,path='/',s=None):return tool('navigate',session=s or sid,url=origins[origin]+path)
 def reject(name,n,fragment,**kw):
  try:tool(n,**kw)
  except McpToolError as e:check(name,fragment in str(e));return
  raise AssertionError('Expected '+name+' rejection')
 try:
  native_probe=subprocess.run([str(binary),'sandbox-check'],capture_output=True,text=True,check=True,timeout=10);native_results=json.loads(native_probe.stdout)
  for key in ['storage_origin_grant_enforced','storage_sequence_enforced','storage_reset_revocation_enforced']:check('native-worker-'+key,native_results[key])
  c.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session'];nav();ev('localStorage.setItem("secret","A-owned");sessionStorage.setItem("secret","A-session")');nav(path='/next');check('same-origin-navigation-persists-both-areas',data('return [localStorage.secret,sessionStorage.secret]'),['A-owned','A-session'])
  nav(s=other);check('same-origin-independent-session-is-empty',data('return [localStorage.length,sessionStorage.length]',other),[0,0])
  nav(1);check('different-port-origin-cannot-read-A',data('return [localStorage.getItem("secret"),sessionStorage.getItem("secret")]'),[None,None]);ev('localStorage.secret="B-owned";sessionStorage.secret="B-session"');nav();check('return-to-A-restores-only-A',data('return [localStorage.secret,sessionStorage.secret]'),['A-owned','A-session']);nav(path='/redirect');check('redirect-grants-final-origin-not-source',data('return [localStorage.secret,sessionStorage.secret]'),['B-owned','B-session'])
  nav();ev('const b=document.createElement("base");b.href='+json.dumps(origins[1]+'/')+';document.head.append(b)');check('base-URL-cannot-retarget-storage-origin',ev('localStorage.secret'),'A-owned')
  tool('load',session=sid,url=origins[0]+'/',html='<p>Injected URL metadata</p>');check('metadata-load-has-opaque-storage',data('const r=[];for(const f of [()=>localStorage,()=>sessionStorage])try{f();r.push("ok")}catch(e){r.push([e.name,e.code,e instanceof DOMException])}return r'),[['SecurityError',18,True]]*2)
  reject('public-load-cannot-forge-storage-provenance','load','unknown field',session=sid,url=origins[0],html='<p>forged</p>',storage_origin=origins[0]);nav();check('opaque-load-did-not-read-or-overwrite-vault',ev('localStorage.secret'),'A-owned')
  check('private-bridge-and-forged-brands-unavailable',data('let called=0;Object.setPrototypeOf(Storage,class{constructor(){called++}});const s=localStorage;let brand;try{Storage.prototype.getItem.call(Object.create(Storage.prototype),"secret")}catch(e){brand=e.name}return [called,typeof __rook_storage,brand,s.secret]'),[0,'undefined','TypeError','A-owned'])
  ev('Storage.prototype.setItem=()=>{};Object.defineProperty(globalThis,"localStorage",{value:{secret:"forged"}})');nav();check('page-prototype-and-window-overrides-cannot-rewrite-broker-vault',ev('localStorage.secret'),'A-owned')
  ev('localStorage.setItem("beforeNavigation","yes");location.href="/followed"');check('write-before-page-navigation-survives-reset',ev('localStorage.beforeNavigation'),'yes')
  nav(path='/idle');ready=tool('wait',session=sid,selector='[data-written]',timeout_ms=1000);check('idle-storage-mutations-run-without-evaluate',ready['condition_met']);nav(path='/after-idle');check('idle-writes-arrive-before-reset-reply',data('return [localStorage.idle,sessionStorage.idle]'),['delivered','session'])
  ev('localStorage.clear();sessionStorage.clear()');check('quota-overwrite-atomic-and-recoverable',data('localStorage.setItem("k","x".repeat(8191));let e;try{localStorage.setItem("k","y".repeat(8192))}catch(x){e=[x.name,x.code,x instanceof DOMException]}return [e,localStorage.getItem("k").length,localStorage.getItem("k")[0],localStorage.length]'),[['QuotaExceededError',22,True],8191,'x',1])
  ev('localStorage.clear()');check('entry-count-bound-is-independent',data('for(let i=0;i<512;i++)localStorage.setItem("k"+i,"");let name;try{localStorage.setItem("overflow","")}catch(e){name=e.name}return [name,localStorage.length,localStorage.getItem("overflow")]'),['QuotaExceededError',512,None]);ev('localStorage.clear()');check('area-quota-clear-recovers',ev('String(localStorage.length)'),'0')
  tool('session_close',session=other);fresh=tool('session_create')['session'];nav(s=fresh);check('closed-session-does-not-become-a-shared-profile',data('return [localStorage.length,sessionStorage.length]',fresh),[0,0])
  for start in range(0,4096,64):ev('for(let i='+str(start)+';i<'+str(start+64)+';i++)localStorage.setItem("counter",String(i));"ok"',fresh)
  check('document-event-credit-bound-keeps-last-committed-value',data('let e;try{localStorage.setItem("counter","overflow")}catch(x){e=x.name}return [e,localStorage.counter] ',fresh),['QuotaExceededError','4095']);nav(path='/credit-reset',s=fresh);check('new-document-restores-vault-and-renews-credits',data('const old=localStorage.counter;localStorage.counter="renewed";return [old,localStorage.counter]',fresh),['4095','renewed']);tool('session_close',session=fresh)
  payload=tool('session_create')['session'];nav(s=payload)
  for i in range(64):ev('localStorage.setItem("k",String.fromCharCode('+str(i)+')+"x".repeat(8190));"ok"',payload)
  check('document-payload-bound-is-independent',data('let e;try{localStorage.setItem("k","short")}catch(x){e=x.name}return [e,localStorage.getItem("k").charCodeAt(0),localStorage.getItem("k").length]',payload),['QuotaExceededError',63,8191]);nav(path='/payload-reset',s=payload);check('new-document-preserves-bounded-payload',data('const old=localStorage.getItem("k").charCodeAt(0);localStorage.setItem("k","ok");return [old,localStorage.k]',payload),[63,'ok']);tool('session_close',session=payload)
  nav();check('other-session-quota-failures-did-not-affect-owner',ev('String(localStorage.length)'),'0');tool('session_close',session=sid)
 finally:
  c.close()
  for server in servers:server.shutdown();server.server_close()
  for thread in threads:thread.join()
 assert pins()==before;output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual MCP HTTP navigation/redirect/base URL/opaque metadata/session partitioning, private native brands/overrides, idle and pre-navigation FIFO persistence, independent16KiB UTF16 area/512 entries/4096 changes/1MiB mutation payload bounds with atomic failures and new-document recovery. Native sandbox-check separately verifies no-grant/replay/post-reset forged worker IPC. No durable disk/shared-context multi-window events/hard RSS CPU/full origin-process isolation or security audit claim.',input_sha256=before,inputs_unchanged=True,HTTP_requests=hits,native_worker_probes=native_results,results=rows),indent=2)+'\n');print({'checks':len(rows)})
if __name__=='__main__':main()
