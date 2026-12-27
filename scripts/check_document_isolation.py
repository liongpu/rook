#!/usr/bin/env python3
"""Actual native document insertion/PI/scripting authority and recovery probes."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else 'reports/latest/document-isolation.json');rows=[];hits=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):
   hits.append(self.path);body=b'<!doctype html><noscript><b id=fallback>B</b></noscript><script src="/private.js"></script><p id=ok>healthy</p>' if self.path=='/disabled' else b'<!doctype html><p id=ok>healthy</p>';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);paths=[Path(__file__),R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 def load(h,s=None):return tool('load',session=s or sid,url=origin+'/',html='<!doctype html>'+h)
 def ev(src,s=None):return tool('evaluate',session=s or sid,source=src)['page']['result']
 def check(n,a,e=True):r=dict(name=n,actual=a,expected=e,correct=a==e);rows.append(r);print(n,r['correct'],flush=True);assert r['correct'],r
 try:
  client.initialize();sid=tool('session_create')['session'];disabled=tool('session_create',scripting_enabled=False)['session']
  load('<script>globalThis.trace=[document.body===null]</script></head><script>trace.push(document.body===null,document.currentScript.parentNode===document.head)</script><p>X<script>trace.push(document.body.localName)</script>');check('parser-script-lazy-roots-and-borrowed-head',ev('JSON.stringify(trace)'),'[true,true,true,"body"]')
  load('<script>globalThis.h=document.head;h.remove()</script></head><meta name=late><p>X');check('removed-head-is-not-reattached-original-pointer-still-used',ev('JSON.stringify([document.head,h.querySelector("meta").name])'),'[null,"late"]')
  load('<script>globalThis.root=document.documentElement;root.remove()</script><p>X');check('removed-html-root-is-not-reattached-at-EOF',ev('JSON.stringify([document.documentElement,root.querySelector("p").textContent])'),'[null,"X"]')
  check('native-PI-constructor-default-data',ev('JSON.stringify([new ProcessingInstruction("pi").target,new ProcessingInstruction("pi").data])'),'["pi",""]')
  load('<?pi href="/private.css"?><p>X<?xml-stylesheet href="/private.css"?>');ev('document.body.append(document.createProcessingInstruction("xml-stylesheet",\'href="/private.css"\'))');check('HTML-PI-and-programmatic-xml-stylesheet-create-no-IO',hits,[])
  load('<frameset><frame src="/private-frame"><noframes><img src="/private.png"></noframes></frameset>');check('frameset-DOM-does-not-grant-browsing-context-or-frame-IO',hits,[]);check('native-document-body-is-frameset',ev('document.body.localName'),'frameset')
  load('<noscript><img src="/private.png"></noscript><p>X');check('enabled-noscript-text-is-not-image-IO',hits,[])
  load('<meta http-equiv=Content-Security-Policy content="script-src \'none\'"><noscript><img src="/private.png"></noscript><script>globalThis.ran=true</script>');check('CSP-is-not-parser-scripting-disabled',ev('JSON.stringify([document.querySelector("img"),typeof ran])'),'[null,"undefined"]');check('CSP-noscript-did-not-request-image',hits,[])
  tool('navigate',session=disabled,url=origin+'/disabled');check('disabled-HTTP-page-fetches-no-external-script',hits,['/disabled']);check('disabled-HTTP-noscript-is-native-DOM',ev('document.getElementById("fallback").textContent',disabled),'B')
  load('<script>globalThis.ran=true</script><button id=x onclick="globalThis.ran=true">Go</button>',disabled);p=tool('snapshot',session=disabled);ref=next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')=='x');tool('click',session=disabled,ref=ref);check('disabled-inline-script-and-handler-are-not-executed',ev('typeof ran',disabled),'undefined')
  load('<noscript><b>B</b></noscript>');check('scripting-setting-is-isolated-between-sessions',ev('document.querySelector("b")===null'),'true')
  p=load('<p><?pi one?></p><button id=go>Go</button>');ref=next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go');ev('document.querySelector("p").firstChild.data="two"');stale=False
  try:tool('click',session=sid,ref=ref)
  except McpToolError as e:stale='stale' in str(e) or 'changed' in str(e)
  check('PI-character-data-mutation-invalidates-AI-ref',stale)
  load('<div id=x>kept</div>');failed=False
  try:ev('try{document.getElementById("x").innerHTML="<?"+"a".repeat(257)+" ?>"}catch(e){}')
  except McpToolError as e:failed='processing instruction target limit' in str(e)
  check('PI-target-quota-cannot-be-hidden-from-broker',failed);load('<p id=ok>healthy</p>');check('PI-quota-fresh-document-recovers',ev('document.getElementById("ok").textContent'),'healthy')
  failed=False
  try:tool('session_create',scripting_enabled='false')
  except McpToolError as e:failed='boolean' in str(e)
  check('scripting-setting-rejects-string-coercion',failed)
  check('no-page-access-to-native-parser-flag-or-head-pointer',ev('JSON.stringify([typeof __rook_parser,typeof __rook_head_pointer])'),'["undefined","undefined"]')
  check('only-explicit-owned-HTTP-navigation-created-IO',hits,['/disabled']);tool('session_close',session=sid);tool('session_close',session=disabled)
 finally:client.close();server.shutdown();server.server_close();thread.join()
 assert before==pins();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Actual MCP document root/head pointer observations, PI and unsupported frame no-IO, separate fixed scripting session setting and CSP parser behavior, disabled HTTP script/handler blocking, stale refs and PI quota/recovery. Frame contexts, PI stylesheets/pseudoattributes, full HTML5/WebIDL and independent audit remain unimplemented. Native malformed2000 samples are bounded deterministic smoke, not sustained fuzz.',input_sha256=before,inputs_unchanged=True,HTTP_requests=hits,results=rows),indent=2)+'\n');print('checks',len(rows))
if __name__=='__main__':main()
