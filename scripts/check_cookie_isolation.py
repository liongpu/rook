#!/usr/bin/env python3
"""Actual broker context/cookie provenance/redirect/resource/RPC authority checks."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading,subprocess,time,urllib.parse,html,socket
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/cookie-isolation.json');rows=[];hits=[];servers=[];threads=[];slow=threading.Event();release=threading.Event();finished=threading.Event()
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):self.owned()
  def do_POST(self):self.owned()
  def do_OPTIONS(self):self.owned()
  def owned(self):
   p=urllib.parse.urlsplit(self.path);q=urllib.parse.parse_qs(p.query);cookie=self.headers.get('Cookie');origin=self.headers.get('Origin');body=self.rfile.read(int(self.headers.get('Content-Length','0'))).decode();hits.append(dict(port=self.server.server_port,host=self.server.server_address[0],path=self.path,method=self.command,cookie=cookie,origin=origin,body=body))
   if p.path=='/slow':slow.set();release.wait(2)
   self.send_response(302 if p.path=='/redirect' else 200)
   if origin:self.send_header('Access-Control-Allow-Origin',origin)
   self.send_header('Access-Control-Allow-Credentials','true');self.send_header('Access-Control-Allow-Methods','GET, POST');self.send_header('Access-Control-Allow-Headers',self.headers.get('Access-Control-Request-Headers','X-Owned'))
   if p.path=='/seed':
    for v in ['sid=private; HttpOnly; Path=/; SameSite=Lax','visible=yes; Path=/']:self.send_header('Set-Cookie',v)
   if p.path=='/site-seed':
    for v in ['strict=1; Secure; SameSite=Strict; Path=/','lax=1; Secure; SameSite=Lax; Path=/','recent=1; Secure; Path=/','none=1; Secure; SameSite=None; Path=/','chip=first-party; Secure; SameSite=None; Partitioned; Path=/']:self.send_header('Set-Cookie',v)
   if q.get('set'):self.send_header('Set-Cookie',q['set'][0])
   if p.path=='/redirect':self.send_header('Set-Cookie','hop=kept; Path=/');self.send_header('Location','/after-redirect')
   if p.path=='/slow':self.send_header('Set-Cookie','late=blocked; Path=/')
   if p.path=='/echo':data=json.dumps(dict(cookie=cookie,method=self.command)).encode();mime='application/json'
   elif p.path=='/resource.js':data=('document.body.setAttribute('+json.dumps(q.get('mark',['data-js'])[0])+',"ready")').encode();mime='text/javascript'
   elif p.path=='/resource.png':data=(R/'benchmarks/fixtures/images/checker.png').read_bytes();mime='image/png'
   elif p.path=='/resource.css':data=b'body{--cookie-resource:ready}';mime='text/css'
   else:data=('<p id=out>'+html.escape(cookie or 'empty')+'</p><button id=go>Go</button>').encode();mime='text/html'
   self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(data)));self.end_headers()
   try:self.wfile.write(data)
   except (BrokenPipeError,ConnectionResetError):pass
   if p.path=='/slow':finished.set()
 class Server6(ThreadingHTTPServer):address_family=socket.AF_INET6
 for host in ['127.0.0.1','127.0.0.1','::1']:
  s=(Server6 if ':' in host else ThreadingHTTPServer)((host,0),Handler);t=threading.Thread(target=s.serve_forever,daemon=True);t.start();servers.append(s);threads.append(t)
 origins=['http://'+('['+s.server_address[0]+']' if ':' in s.server_address[0] else s.server_address[0])+':'+str(s.server_port) for s in servers];c=McpClient([str(binary),'mcp',*[arg for origin in origins for arg in ['--allow-loopback-origin',origin]]]);paths=[Path(__file__),R/'scripts/mcp_client.py',R/'benchmarks/fixtures/images/checker.png',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(c.tool('rook_'+n,kw))
 def ev(src,s=None):return tool('evaluate',session=s or sid,source=src)['page']['result']
 def data(src,s=None):return json.loads(ev('JSON.stringify((()=>{'+src+'})())',s))
 def nav(index=0,path='/empty',s=None):return tool('navigate',session=s or sid,url=origins[index]+path)
 def check(name,a,b=True):row=dict(name=name,actual=a,expected=b,correct=a==b);rows.append(row);print(name,row['correct'],flush=True);assert row['correct'],row
 def run(src,s=None):
  s=s or sid;ev('document.body.removeAttribute("data-done");globalThis.cookieProbe=null;(async()=>{'+src+'})().then(x=>{globalThis.cookieProbe=JSON.stringify(x);document.body.setAttribute("data-done","")}).catch(e=>{globalThis.cookieProbe=JSON.stringify({error:String(e)});document.body.setAttribute("data-done","")})',s);ready=tool('wait',session=s,selector='[data-done]',timeout_ms=2000);assert ready['condition_met'];return json.loads(ev('cookieProbe',s))
 def pairs(text):return sorted(text.split('; ')) if text and text!='empty' else []
 try:
  result=subprocess.run([str(binary),'sandbox-check'],capture_output=True,text=True,check=True,timeout=10);native=json.loads(result.stdout)
  for key in ['cookie_origin_grant_enforced','cookie_sequence_enforced','cookie_reset_revocation_enforced']:check('native-'+key,native[key])
  c.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session'];nav(path='/seed');check('HttpOnly-never-enters-document-getter',ev('document.cookie'),'visible=yes');nav(s=other);check('same-origin-session-contexts-do-not-share-cookie-jar',ev('document.getElementById("out").textContent',other),'empty')
  nav(1);check('cookies-share-host-across-ports',pairs(ev('document.getElementById("out").textContent')),['sid=private','visible=yes'])
  tool('load',session=sid,url=origins[0]+'/',html='<p id=out>Injected metadata</p>');check('metadata-does-not-grant-DOM-cookie-access',data('const r=[];for(const f of [()=>document.cookie,()=>document.cookie="fake=1; Path=/"])try{f();r.push("ok")}catch(e){r.push([e.name,e.code])}return r'),[['SecurityError',18]]*2)
  target=origins[0]+'/echo?set='+urllib.parse.quote('injected=bad; Path=/');check('metadata-credentialed-fetch-has-no-cookie-authority',run('const r=await fetch('+json.dumps(target)+',{credentials:"include"});return (await r.json()).cookie'),None);nav();check('metadata-response-did-not-set-cookie',ev('document.cookie'),'visible=yes')
  ev('const b=document.createElement("base");b.href='+json.dumps(origins[2]+'/')+';document.head.append(b);document.cookie="base=original; Path=/"');nav();check('base-cannot-select-another-cookie-host',ev('document.cookie.includes("base=original")'),'true')
  ev('Object.defineProperty(document,"cookie",{get:()=>"forged",set:()=>{}})');nav();check('page-getter-overrides-do-not-select-backend-cookie-state',ev('document.cookie.includes("visible=yes")'),'true')
  ev('document.cookie="before=written; Path=/";location.href="/followed"');check('synchronous-set-before-navigation-is-persisted',ev('document.cookie.includes("before=written")'),'true')
  ev('setTimeout(()=>{document.cookie="idle=written; Path=/";document.body.setAttribute("data-idle","")},25)');ready=tool('wait',session=sid,selector='[data-idle]',timeout_ms=1000);check('idle-cookie-RPC-does-not-require-an-active-client-call',ready['condition_met']);nav();check('idle-cookie-persists-after-reset',ev('document.cookie.includes("idle=written")'),'true')
  nav(path='/redirect');check('redirect-response-Set-Cookie-survives-next-hop',ev('document.getElementById("out").textContent.includes("hop=kept")'),'true')
  nav(2,path='/site-seed');nav();check('cross-site-subresource-sends-only-None-and-matching-partition',run('return (await(await fetch('+json.dumps(origins[2]+'/echo')+',{credentials:"include"})).json()).cookie'),'none=1')
  ev('location.href='+json.dumps(origins[2]+'/cross-site-navigation'));check('cross-site-top-GET-filters-Strict',pairs(ev('document.getElementById("out").textContent')),['chip=first-party','lax=1','none=1','recent=1'])
  nav();chip=origins[2]+'/echo?set='+urllib.parse.quote('chip=third-party; Secure; SameSite=None; Partitioned; Path=/');run('await fetch('+json.dumps(chip)+',{credentials:"include"});return true');check('CHIPS-third-party-partition-is-keyed-to-top-site',pairs(run('return (await(await fetch('+json.dumps(origins[2]+'/echo')+',{credentials:"include"})).json()).cookie')),['chip=third-party','none=1']);nav(2);check('CHIPS-first-party-partition-is-independent',ev('document.cookie.includes("chip=first-party")&&!document.cookie.includes("third-party")'),'true')
  nav();ev('var s=document.createElement("script");s.src='+json.dumps(origins[1]+'/resource.js?mark=data-script')+';document.body.append(s)');ready=tool('wait',session=sid,selector='[data-script]',timeout_ms=1000);check('classic-resource-with-cookie-completes',ready['condition_met']);captured=next(x for x in reversed(hits) if x['path']=='/resource.js?mark=data-script');check('classic-resource-uses-session-cookie-jar','sid=private' in (captured['cookie'] or ''))
  ev('var s=document.createElement("script");s.crossOrigin="anonymous";s.src='+json.dumps(origins[1]+'/resource.js?mark=data-anon')+';document.body.append(s)');ready=tool('wait',session=sid,selector='[data-anon]',timeout_ms=1000);check('anonymous-cross-origin-resource-completes',ready['condition_met']);captured=next(x for x in reversed(hits) if x['path']=='/resource.js?mark=data-anon');check('anonymous-cross-origin-resource-omits-cookies',captured['cookie'],None)
  ev('const l=document.createElement("link");l.rel="stylesheet";l.href='+json.dumps(origins[1]+'/resource.css')+';l.onload=()=>document.body.setAttribute("data-css","");document.head.append(l)');ready=tool('wait',session=sid,selector='[data-css]',timeout_ms=1000);check('stylesheet-cookie-resource-completes',ready['condition_met']);captured=next(x for x in reversed(hits) if x['path']=='/resource.css');check('stylesheet-uses-same-session-jar','sid=private' in (captured['cookie'] or ''))
  ev('var image=new Image();image.onload=()=>document.body.setAttribute("data-image","");image.src='+json.dumps(origins[1]+'/resource.png')+';document.body.append(image)');ready=tool('wait',session=sid,selector='[data-image]',timeout_ms=1000);check('image-cookie-resource-completes',ready['condition_met']);captured=next(x for x in reversed(hits) if x['path']=='/resource.png');check('image-uses-same-session-jar','sid=private' in (captured['cookie'] or ''))
  ev('globalThis.cookieAbort=new AbortController();fetch("/slow",{credentials:"include",signal:cookieAbort.signal}).then(()=>document.body.setAttribute("data-aborted","wrong")).catch(()=>document.body.setAttribute("data-aborted","yes"))');check('slow-owned-response-entered',slow.wait(1));ev('cookieAbort.abort()');release.set();check('aborted-response-finished-on-server',finished.wait(2));tool('wait',session=sid,selector='[data-aborted]',timeout_ms=1000);tool('wait',session=sid,selector='never-matches-cookie',timeout_ms=100);check('canceled-Fetch-response-cannot-late-set-cookie',ev('document.cookie.includes("late=blocked")'),'false')
  ev('document.cookie="private-close=value; Path=/"',other);tool('session_close',session=other);fresh=tool('session_create')['session'];nav(s=fresh);check('closed-context-cookie-state-is-not-reused',ev('document.cookie',fresh),'');tool('session_close',session=fresh)
  check('cookie-native-bridge-is-private',ev('typeof __rook_cookie'),'undefined')
  nav()
  for _ in range(64):ev('for(var cookieCredit=0;cookieCredit<64;cookieCredit++)void document.cookie')
  check('operation-credit-exhaustion-is-recoverable',data('try{void document.cookie;return "missing"}catch(e){return [e.name,e.code]}'),['QuotaExceededError',22])
  nav();check('new-document-renews-cookie-RPC-credits',ev('document.cookie.includes("visible=yes")'),'true');tool('session_close',session=sid)
 finally:
  release.set();c.close()
  for s in servers:s.shutdown();s.server_close()
  for t in threads:t.join()
 assert before==pins();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual owned HTTP broker/session/metadata/base/prototype/idle/redirect/port/site/CHIPS/resource/CORS/cancellation/close authority probes plus three forged worker IPC modes. Source sites use distinct loopback IPs; no public mutating request, durable profiles/full frames/OS-site-isolation/hard CPU RSS or independent audit claim.',input_sha256=before,inputs_unchanged=True,native_worker_probes=native,HTTP_requests=hits,results=rows),indent=2)+'\n');print(dict(checks=len(rows)))
if __name__=='__main__':main()
