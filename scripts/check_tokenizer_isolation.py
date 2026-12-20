#!/usr/bin/env python3
"""Native tokenizer authority, raw-script boundaries, bounds and fresh worlds."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else 'reports/latest/tokenizer-isolation.json');rows=[];hits=[]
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
  client.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session']
  raw='<script>\n<!--\nconst raw="<script></script><input id=ghost>";\n// -->\nglobalThis.ready=true;\n</script>'
  load('<!doctype html>'+raw+'<button id=go>Go</button>');check('double-escaped-script-runs-once-without-ghost-DOM',ev('JSON.stringify([ready,raw,document.getElementById("ghost")])'),'[true,"<script></script><input id=ghost>",null]')
  p=tool('snapshot',session=sid);check('native-AI-snapshot-excludes-raw-ghost-control',any(n['attributes'].get('id')=='ghost' for n in p['page']['snapshot']['nodes']),False)
  load('<!doctype html><script>globalThis.eofRan=true');check('EOF-unclosed-script-does-not-execute',ev('typeof eofRan'),'undefined')
  for n,html in [('comment','<!doctype html><body><!--<script src="/private.js"></script>'),('incomplete-tag','<!doctype html><script src="/private.js'),('incomplete-attribute','<!doctype html><img src="/private.png')]:
   load(html);check(n+'-does-not-request-embedded-resources',hits,[])
  load('<!doctype html><div id=x></div>');ev('document.getElementById("x").innerHTML="<script>globalThis.fragmentRan=true</script><!--z--!><p id=after>after"');check('fragment-script-stays-inert-after-recovery',ev('JSON.stringify([typeof fragmentRan,document.getElementById("after").textContent])'),'["undefined","after"]')
  p=load('<!doctype html><button id=go>Go</button><div id=x></div>');ref=next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go');ev('document.getElementById("x").innerHTML="<!--z--!><input id=fresh>"');stale=False
  try:tool('click',session=sid,ref=ref)
  except McpToolError as e:stale='stale' in str(e) or 'changed' in str(e)
  check('recovered-fragment-mutation-invalidates-AI-ref',stale)
  ev('Element.prototype.getAttribute=()=>"forged";Object.defineProperty(HTMLInputElement.prototype,"name",{get(){return "forged"}})');check('parser-attributes-ignore-public-getters',ev('(()=>{const x=document.getElementById("x");x.innerHTML="<input id=native name=real name=wrong>";return String(document.getElementsByName("real").length)})()'),'1')
  load('<!doctype html><p>other</p>',other);check('separate-session-has-no-script-global',ev('typeof ready',other),'undefined')
  for name,source,needle in [('tag-name','"<"+"a".repeat(257)+">"','element name limit exceeded'),('attribute-name','"<p "+"a".repeat(257)+"=x>"','attribute name limit exceeded'),('attribute-count','"<p "+Array.from({length:129},(_,i)=>"a"+i+"=x").join(" ")+">"','attribute count limit exceeded')]:
   load('<!doctype html><div id=x>kept</div>');failed=False
   try:ev('try{document.getElementById("x").innerHTML='+source+'}catch(e){}')
   except McpToolError as e:failed=needle in str(e)
   check('native-'+name+'-quota-cannot-be-hidden',failed);load('<!doctype html><p id=healthy>healthy</p>');check(name+'-quota-fresh-document-recovery',ev('document.getElementById("healthy").textContent'),'healthy')
  check('tokenizer-created-no-HTTP-side-effects',hits,[]);check('no-parser-or-raw-state-bridge-global',ev('JSON.stringify([typeof __rook_parser,typeof __rook_raw_state])'),'["undefined","undefined"]');tool('session_close',session=other);tool('session_close',session=sid)
 finally:client.close();server.shutdown();server.server_close();thread.join()
 assert before==pins();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Actual MCP raw script execution/boundaries and ghost-node exclusion, comment/incomplete-tag no-IO, fragment script inertness/references, public getter poisoning, session/fresh worlds and independent tag-name/attribute-name/attribute-count quota rejection/recovery. Native units separately cover atomic fragment rollback and5000 malformed samples. No full HTML5/PI/encoding, hard native CPU/RSS or independent audit claim.',input_sha256=before,inputs_unchanged=True,HTTP_requests=hits,results=rows),indent=2)+'\n');print('checks',len(rows))
if __name__=='__main__':main()
