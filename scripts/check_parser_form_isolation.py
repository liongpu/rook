#!/usr/bin/env python3
"""Native owner/action/ref authority and independent reassociation work quota."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else 'reports/latest/parser-form-isolation.json');rows=[];hits=[]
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
 html='<!doctype html><table><form id=f method=post action=/receipt><tr><td><input id=person name=person><button id=submit name=go value=yes>Send</button></table></form><form id=forged method=post action=/forbidden></form>'
 try:
  client.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session'];load(html);check('native-parser-owner-is-not-an-ancestor',ev('JSON.stringify([document.getElementById("f").contains(document.getElementById("person")),document.getElementById("person").form.id])'),'[false,"f"]')
  ev('Object.defineProperty(HTMLInputElement.prototype,"form",{get(){return document.getElementById("forged")}});Object.defineProperty(HTMLButtonElement.prototype,"form",{get(){return document.getElementById("forged")}});Object.defineProperty(HTMLFormElement.prototype,"elements",{get(){return []}});Element.prototype.getAttribute=()=>"forged"');p=tool('snapshot',session=sid);check('snapshot-keeps-native-control-identities',ref(p,'person') is not None);tool('fill',session=sid,ref=ref(p,'person'),value='Rook');p=tool('snapshot',session=sid);p=tool('click',session=sid,ref=ref(p,'submit'));check('AI-submit-ignores-page-owner-and-collection-getters',p['page']['url'],origin+'/receipt');check('native-body-and-destination',hits,[('/receipt','person=Rook&go=yes')])
  p=load(html);ev('document.getElementById("submit").addEventListener("click",()=>document.getElementById("f").remove())');p=tool('snapshot',session=sid);p=tool('click',session=sid,ref=ref(p,'submit'));check('reentrant-form-removal-revalidates-before-default',p['page']['url'],origin+'/');check('removed-owner-does-not-send-body',hits,[('/receipt','person=Rook&go=yes')])
  p=load(html);old=ref(p,'submit');ev('document.getElementById("forged").append(document.getElementById("person"))');failed=False
  try:tool('click',session=sid,ref=old)
  except McpToolError as e:failed='stale' in str(e) or 'changed' in str(e)
  check('owner-mutation-invalidates-old-native-ref',failed)
  p=load(html);foreign=ref(p,'submit');load('<p>other</p>',other);failed=False
  try:tool('click',session=other,ref=foreign)
  except McpToolError:failed=True
  check('parser-owners-cannot-cross-session-refs',failed);check('second-session-owner-state-empty',ev('String(document.forms.length)',other),'0');load('<input id=person>');check('new-document-revokes-parser-owner-state',ev('String(document.getElementById("person").form===null)'),'true')
  load('<form id=f><template id=t><form id=inner><input id=x><script>globalThis.bad=1</script></form></template><input id=y></form>');check('template-owner-is-isolated-from-outer-form',ev('JSON.stringify([document.getElementById("t").content.querySelector("input").form.id,document.getElementById("y").form.id,typeof bad])'),'["inner","f","undefined"]')
  load(html.replace('action=/receipt','action=http://127.0.0.1:1/blocked'));p=tool('snapshot',session=sid);failed=False
  try:tool('click',session=sid,ref=ref(p,'submit'))
  except McpToolError:failed=True
  check('historical-owner-does-not-grant-another-network-origin',failed);check('no-extra-contact-after-policy-rejection',hits,[('/receipt','person=Rook&go=yes')])
  quota='<table id=t><form><tr><td>'+''.join('<input>' for _ in range(96))+'</table></form><div id=host></div>';load(quota);failed=False
  try:ev('const t=document.getElementById("t"),h=document.getElementById("host");for(let i=0;i<1000;i++){try{t.remove();h.append(t)}catch(e){}}')
  except McpToolError as e:failed='parser form association work limit' in str(e)
  check('caught-page-exception-cannot-hide-native-owner-work-quota',failed);load('<p>healthy</p>');check('owner-work-quota-allows-fresh-document-recovery',ev('document.body.innerHTML'),'<p>healthy</p>');check('no-extra-POSTs-after-quota-and-recovery',hits,[('/receipt','person=Rook&go=yes')]);tool('session_close',session=other);tool('session_close',session=sid)
 finally:client.close();server.shutdown();server.server_close();thread.join()
 assert before==pins();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual MCP native parser-owner/default-submit/body/getter poisoning/reentrant removal/stale ref/session/template/network-policy and owner work quota/recovery checks. Rust separately tests atomic fragment/batch rollback. No hard native CPU/RSS, full legacy named WebIDL/past names or security audit claim.',input_sha256=before,inputs_unchanged=True,POSTs=hits,results=rows),indent=2)+'\n');print('checks',len(rows))
if __name__=='__main__':main()
