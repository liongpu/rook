#!/usr/bin/env python3
"""Actual MCP authority/recovery probes for Ruby and inert frameset fragment parsing."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
CAPACITY_MANIFEST=R/'benchmarks/dom-capacity.json'
def main():
 limit=json.loads(CAPACITY_MANIFEST.read_text())['node_limit']
 binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else 'reports/latest/body-isolation.json');rows=[];hits=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):
   hits.append(self.path);body=b'<!doctype html><p id=ok>healthy</p>';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);paths=[Path(__file__),R/'scripts/mcp_client.py',CAPACITY_MANIFEST,binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 def load(h,s=None):return tool('load',session=s or sid,url=origin+'/',html='<!doctype html>'+h)
 def ev(src,s=None):return tool('evaluate',session=s or sid,source=src)['page']['result']
 def check(n,a,e=True):r=dict(name=n,actual=a,expected=e,correct=a==e);rows.append(r);print(n,r['correct'],flush=True);assert r['correct'],r
 try:
  client.initialize();sid=tool('session_create')['session'];other=tool('session_create',scripting_enabled=False)['session'];markup='<form id=f><ruby id=r><rb><input id=person name=person value=A><rt>Hint<rb><button id=go name=go value=yes>Send</button></ruby></form><div id=stage></div>'
  p=load(markup);check('native-snapshot-controls-after-ruby-recovery',sorted(n['attributes']['id'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id') in ['person','go']),['go','person']);check('native-parser-form-owner-and-order',ev('JSON.stringify([document.getElementById("r").children.length,new FormData(document.getElementById("f")).get("person"),document.getElementById("go").form.id])'),'[3,"A","f"]')
  ev('document.getElementById("stage").innerHTML="<ruby id=fragment><rb>A<rt>B<rb>C"');check('fragment-uses-same-ruby-implied-end-rules',ev('JSON.stringify(Array.from(document.getElementById("fragment").children,n=>[n.localName,n.textContent]))'),'[["rb","A"],["rt","B"],["rb","C"]]')
  p=tool('snapshot',session=sid);ref=next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go');ev('document.getElementById("stage").innerHTML="<ruby><rb>X<rt>Y"');stale=False
  try:tool('click',session=sid,ref=ref)
  except McpToolError as e:stale='stale' in str(e) or 'changed' in str(e)
  check('recovered-fragment-mutation-invalidates-old-native-ref',stale)
  load('<frameset id=host>');ev('globalThis.frameHost=document.getElementById("host");frameHost.innerHTML=\'<frame src="/private-frame"><noframes><img src="/private.png"><script>globalThis.ghost=true</script><input id=ghost></noframes><?pi href="/private.css"?>\'');check('new-frameset-fragment-creates-native-frame-node',ev('frameHost.querySelectorAll("frame").length'),'1');check('noframes-raw-content-is-not-DOM-or-execution',ev('JSON.stringify([document.getElementById("ghost"),typeof ghost,frameHost.querySelector("script")])'),'[null,"undefined",null]');check('connected-frame-PI-and-raw-content-create-no-IO',hits,[])
  ev('frameHost.querySelector("frame").src="/changed-private-frame"');check('unsupported-frame-src-mutation-has-no-IO-authority',hits,[])
  check('foreign-frameset-stays-foreign-native-DOM',ev('(()=>{const r=document.createElementNS("http://www.w3.org/2000/svg","frameset");r.innerHTML="<frame/>";return r.firstChild.namespaceURI})()'),'http://www.w3.org/2000/svg')
  load('<body><noscript><ruby id=r><rb>A<rt>B<rb>C</ruby></noscript><script>globalThis.ran=true</script>',other);check('disabled-session-retains-native-ruby-parser-rules',ev('JSON.stringify([document.getElementById("r").children.length,typeof ran])',other),'[3,"undefined"]')
  load('<div id=stage></div>');ev('document.getElementById("stage").innerHTML=\'<ruby><rb>A<rt><meta http-equiv=Content-Security-Policy content="script-src none"><rb>B</ruby>\';const s=document.createElement("script");s.textContent="globalThis.ran=true";document.body.append(s)');check('recovered-fragment-keeps-native-inserted-CSP-block',ev('typeof ran'),'undefined')
  load('<div id=stage></div>');ev('Element.prototype.getAttribute=()=>"forged";Object.defineProperty(Node.prototype,"parentNode",{get(){return null},configurable:true});document.getElementById("stage").innerHTML="<ruby id=r><rb>A<rt>B<rb>C"');check('public-getter-poison-does-not-change-native-parser-tree',ev('JSON.stringify(Array.from(document.getElementById("r").children,n=>n.localName))'),'["rb","rt","rb"]')
  frames=limit//2
  for name,source,needle in [('depth','"<frameset>".repeat(200)','depth limit'),('node',f'"<frame>".repeat({limit-frames})','node limit')]:
   load('<frameset id=host>');failed=False
   if name=='node':
    # Keep each markup argument below its independent bridge byte cap.
    ev(f'document.getElementById("host").innerHTML="<frame>".repeat({frames});void 0')
   try:ev('try{document.getElementById("host").innerHTML='+source+'}catch(e){}')
   except McpToolError as e:failed=needle in str(e)
   check('frameset-'+name+'-quota-cannot-be-hidden',failed);load('<input id=ok value=healthy>');check('frameset-'+name+'-fresh-realm-recovers-normal-control',ev('document.getElementById("ok").value'),'healthy')
  check('fresh-realm-has-no-old-frame-wrapper-or-parser-globals',ev('JSON.stringify([typeof frameHost,typeof __rook_ruby,typeof __rook_frameset])'),'["undefined","undefined","undefined"]');check('new-native-rules-created-no-HTTP-side-effects',hits,[]);tool('session_close',session=sid);tool('session_close',session=other)
 finally:client.close();server.shutdown();server.server_close();thread.join()
 assert before==pins();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Actual MCP native Ruby recovery/form owners/ref invalidation; inert frameset fragment nodes/raw/PI/src no-IO, namespace boundary, disabled session/CSP/getter authority and depth/node quota recovery. Frameset DOM creates no browsing contexts; Ruby annotation layout, full HTML5/fragment/WebIDL, hard native limits and production remain open. Native8000 deterministic successful malformed parses are smoke, not sustained fuzz/audit.',input_sha256=before,inputs_unchanged=True,HTTP_requests=hits,results=rows),indent=2)+'\n');print('checks',len(rows))
if __name__=='__main__':main()
