#!/usr/bin/env python3
"""Native mode/type authority, inert identifiers, bounds and session recovery."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else 'reports/latest/doctype-isolation.json');rows=[];hits=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):
   hits.append(('GET',self.path));body=b'<!doctype html SYSTEM "/private.dtd"><p>Owned document</p>';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);paths=[Path(__file__),R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 def load(h,s=None):return tool('load',session=s or sid,url=origin+'/',html=h)
 def ev(src,s=None):return tool('evaluate',session=s or sid,source=src)['page']['result']
 def check(n,a,e=True):r=dict(name=n,actual=a,expected=e,correct=a==e);rows.append(r);print(n,r['correct'],flush=True);assert r['correct'],r
 try:
  client.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session'];tool('navigate',session=sid,url=origin+'/');check('SYSTEM-identifier-creates-no-network-request',hits,[('GET','/')])
  load('<!doctype html SYSTEM "file:///etc/passwd"><p>x</p>');check('file-SYSTEM-identifier-is-only-an-inert-string',ev('JSON.stringify([document.doctype.systemId,document.body.textContent])'),'["file:///etc/passwd","x"]')
  load('<p id=UP class=MiX>x</p>');ev('Object.defineProperty(Document.prototype,"compatMode",{get(){return "CSS1Compat"}});Object.defineProperty(Document.prototype,"doctype",{get(){return document.body}})');check('public-mode-getter-cannot-change-native-selector-mode',ev('String(document.querySelectorAll("#up.mix").length)'),'1');check('public-mode-getter-cannot-change-live-class-query',ev('String(document.getElementsByClassName("mix").length)'),'1')
  load('<!doctype html><p id=x>x</p>');ev('globalThis.saved=document.doctype;Object.defineProperty(saved,"nodeType",{value:1});Object.defineProperty(saved,"name",{value:"bad"})');check('native-type-checks-ignore-forged-public-type',ev('(()=>{try{document.body.appendChild(saved);return "bad"}catch(e){return e.name}})()'),'HierarchyRequestError');check('failed-insertion-keeps-native-document-doctype',ev('String(document.doctype===saved&&saved.parentNode===document)'),'true')
  check('doctype-factory-ignores-public-superclass-chain',ev('(()=>{let calls=0;Object.setPrototypeOf(DocumentType,new Proxy(function(){},{construct(){calls++;throw Error("public")}}));const d=document.implementation.createDocumentType("new","p","s");return JSON.stringify([calls,d.name,d.publicId,d.systemId])})()'),'[0,"new","p","s"]')
  p=load('<!doctype html><button id=go>Go</button>');ref=next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go');ev('document.doctype.remove()');stale=False
  try:tool('click',session=sid,ref=ref)
  except McpToolError as e:stale='stale' in str(e) or 'changed' in str(e)
  check('doctype-tree-mutation-invalidates-AI-ref',stale);check('removing-doctype-does-not-recompute-mode',ev('String(document.compatMode)'),'CSS1Compat')
  load('<p>second</p>',other);check('session-document-mode-is-independent',ev('JSON.stringify([document.compatMode,document.doctype])',other),'["BackCompat",null]');load('<!doctype html><p>fresh</p>');check('navigation-creates-fresh-mode-and-native-type',ev('JSON.stringify([document.compatMode,document.doctype.name])'),'["CSS1Compat","html"]')
  for label,code,needle in [('node','for(let i=0;i<16385;i++)try{document.implementation.createDocumentType("x","","")}catch(e){}','DOM node limit exceeded'),('byte','for(let i=0;i<100;i++)try{document.implementation.createDocumentType("x","p".repeat(60000),"")}catch(e){}','DOM allocation limit exceeded')]:
   load('<!doctype html><p>quota</p>');failed=False
   try:ev(code)
   except McpToolError as e:failed=needle in str(e)
   check('doctype-'+label+'-quota-cannot-be-hidden-by-page-catch',failed);load('<!doctype html><p>healthy</p>');check('doctype-'+label+'-quota-fresh-world-recovery',ev('String(document.implementation.createDocumentType("ok","","").name)'),'ok')
  check('no-DTD-or-other-HTTP-side-effects',hits,[('GET','/')]);check('no-private-mode-or-type-bridge-global',ev('JSON.stringify([typeof __rook_doctype,typeof __rook_document_mode])'),'["undefined","undefined"]');tool('session_close',session=other);tool('session_close',session=sid)
 finally:client.close();server.shutdown();server.server_close();thread.join()
 assert before==pins();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Actual MCP native mode/type vs forged page getters, inert HTTP/file SYSTEM identifiers, private factory, stale refs, session/fresh worlds and node/byte quota rejection/recovery. Native Rust separately tests atomic insertion and bounded malformed inputs. No external DTD resolver/IO was added; no hard native CPU/RSS or independent production audit claim.',input_sha256=before,inputs_unchanged=True,HTTP_requests=hits,results=rows),indent=2)+'\n');print('checks',len(rows))
if __name__=='__main__':main()
