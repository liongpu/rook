#!/usr/bin/env python3
"""Actual native alias/name/query state, authority, quotas and fresh-world recovery."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else 'reports/latest/form-name-isolation.json');rows=[];hits=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_POST(self):
   data=self.rfile.read(int(self.headers['Content-Length'])).decode();hits.append((self.path,data));body=b'<!doctype html><p>Receipt</p>';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);paths=[Path(__file__),R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 def load(h,s=None):return tool('load',session=s or sid,url=origin+'/',html=h)
 def ev(src,s=None):return tool('evaluate',session=s or sid,source=src)['page']['result']
 def ref(p,i):return next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')==i)
 def check(n,a,e=True):r=dict(name=n,actual=a,expected=e,correct=a==e);rows.append(r);print(n,r['correct'],flush=True);assert r['correct'],r
 html='<!doctype html><form id=f method=post action=/receipt><input id=person name=legacy><button id=submit name=go value=yes>Send</button></form><form id=g action=/forbidden></form><script>const f=document.getElementById("f"),saved=f.legacy;saved.name="person"</script>'
 try:
  client.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session'];load(html);check('native-past-alias-survives-name-reflection',ev('String(f.legacy===saved)'),'true')
  ev('Element.prototype.getAttribute=()=>"forged";Object.defineProperty(HTMLInputElement.prototype,"name",{get:()=>"forged"});Object.getOwnPropertyDescriptor=()=>({value:null});globalThis.factoryCalls=0;Object.setPrototypeOf(HTMLInputElement,new Proxy(function(){},{construct(){factoryCalls++;throw Error("public constructor")}}));document.createElement("input").name="fresh"');check('new-typed-name-wrapper-does-not-call-public-constructor-chain',ev('String(factoryCalls)'),'0');check('native-descendant-query-ignores-public-attribute-getters',ev('String(document.getElementsByName("person")[0]===saved)'),'true');check('past-alias-does-not-use-public-descriptor-getter',ev('String(f.legacy===saved)'),'true')
  p=tool('snapshot',session=sid);tool('fill',session=sid,ref=ref(p,'person'),value='Rook');p=tool('snapshot',session=sid);p=tool('click',session=sid,ref=ref(p,'submit'));check('AI-native-submit-ignores-form-submit-name-clobbering',p['page']['url'],origin+'/receipt');check('POST-uses-current-native-name-and-value',hits,[('/receipt','person=Rook&go=yes')])
  p=load(html);old=ref(p,'submit');ev('saved.remove();f.append(saved)');check('transient-owner-change-revokes-old-alias',ev('String(f.legacy===undefined)'),'true');failed=False
  try:tool('click',session=sid,ref=old)
  except McpToolError as e:failed='stale' in str(e) or 'changed' in str(e)
  check('owner-reset-invalidates-old-action-ref',failed)
  load('<form id=f><input name=legacy id=x></form>',other);check('second-session-has-no-first-document-alias',ev('String(document.getElementById("f").person===undefined)',other),'true');load('<form id=f></form>');check('fresh-document-has-no-prior-alias',ev('String(document.getElementById("f").legacy===undefined)'),'true')
  load('<form id=f><input name=x></form>');check('no-privileged-factory-global-exposed',ev('JSON.stringify([typeof __rook_dom,typeof __rook_form_names,typeof __rook_collection])'),'["undefined","undefined","undefined"]')
  load('<p>query quota</p>');failed=False;message=''
  try:ev('globalThis.held=[];for(let i=0;i<40;i++){try{held.push(document.getElementsByTagName("q".repeat(60000)))}catch(e){}}')
  except McpToolError as e:message=str(e);failed='DOM collection query budget exceeded' in message
  check('retained-query-budget-cannot-be-hidden-by-page-catch',failed);load('<p>healthy</p>');check('query-budget-recovers-with-fresh-document',ev('JSON.stringify([document.body.innerHTML,document.getElementsByTagName("p").length])'),'["<p>healthy</p>",1]')
  load('<form id=f><input id=x name=old></form><script>globalThis.f=document.getElementById("f");globalThis.x=document.getElementById("x");globalThis.counter=0</script>');failed=False
  for _ in range(32):
   try:ev('for(let k=0;k<64;k++){const n="n"+(counter++);x.name=n;try{void f[n]}catch(e){}}')
   except McpToolError as e:failed='form named property work limit exceeded' in str(e);break
  check('native-past-name-work-budget-cannot-be-hidden',failed);load('<form id=f><input name=fresh></form>');check('name-work-budget-recovers-with-fresh-document',ev('String(document.getElementById("f").fresh instanceof HTMLInputElement)'),'true');check('no-extra-POSTs-from-alias-or-quota-operations',hits,[('/receipt','person=Rook&go=yes')]);tool('session_close',session=other);tool('session_close',session=sid)
 finally:client.close();server.shutdown();server.server_close();thread.join()
 assert before==pins();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual MCP alias lifetime, typed private wrapper factory, getter/descriptor poisoning, current-name POST, clobbered submit, stale refs, session/fresh-document state, no private bridge globals and independent retained-query/name-work budgets with recovery. Native Rust separately proves entry/bytes and atomic mutation reservation. No new IO authority, hard native CPU/RSS, all WebIDL/HTML5 or independent audit claim.',input_sha256=before,inputs_unchanged=True,POSTs=hits,results=rows),indent=2)+'\n');print('checks',len(rows))
if __name__=='__main__':main()
