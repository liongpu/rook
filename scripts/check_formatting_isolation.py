#!/usr/bin/env python3
"""Actual native formatting parser permissions, identity and quota recovery."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else 'reports/latest/formatting-isolation.json');rows=[];hits=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):
   hits.append(self.path);body=b'<!doctype html><p id=destination>Destination</p>';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);paths=[Path(__file__),R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 def load(html,s=None):return tool('load',session=s or sid,url=origin+'/',html=html)
 def ev(source,s=None):return tool('evaluate',session=s or sid,source=source)['page']['result']
 def check(name,actual,expected=True):row=dict(name=name,actual=actual,expected=expected,correct=actual==expected);rows.append(row);print(name,row['correct'],flush=True);assert row['correct'],row
 def quota(kind,html):
  rejected=False
  try:load(html)
  except McpToolError as error:rejected=('formatting '+kind+' limit') in str(error)
  check(kind+'-quota-rejects-document',rejected);load('<p id=recovered>Fresh</p>');check(kind+'-quota-allows-new-document',ev('document.body.innerHTML'),'<p id="recovered">Fresh</p>')
 try:
  client.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session']
  load('<p><b id=A><script>document.getElementById("A").id="B"</script></p>TEXT</b>');check('native-original-token-attributes-are-not-page-mutations',ev('JSON.stringify([document.querySelector("p b").id,document.querySelector("body > b").id])'),'["B","A"]')
  load('<p><b id=A><script>globalThis.factoryCalls=0;Object.setPrototypeOf(HTMLElement,new Proxy(function(){},{construct(){factoryCalls++;throw Error("public constructor invoked")}}))</script></p>TEXT</b>');check('new-clone-wrapper-does-not-call-public-constructor-chain',ev('JSON.stringify([factoryCalls,document.querySelector("body > b").id,document.querySelector("body > b").textContent])'),'[0,"A","TEXT"]')
  page=load('<p><a id=link href=/next>x<script>Element.prototype.getAttribute=()=>"forged";Object.defineProperty(Element.prototype,"tagName",{get:()=>"INPUT"})</script></p>y</a>');links=[n for n in page['page']['snapshot']['nodes'] if n['tag']=='a'];check('snapshot-reads-native-clone-type-and-attributes',[(n['text'],n['attributes'].get('href')) for n in links],[('x','/next'),('y','/next')]);clone=next(n['ref'] for n in links if n['text']=='y');page=tool('click',session=sid,ref=clone);check('clone-default-action-ignores-page-getter-overrides',page['page']['url'],origin+'/next');check('only-native-destination-contacted',hits,['/next'])
  page=load('<p><a id=link href=/next>x</p>y</a>');old=next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['tag']=='a' and n['text']=='y');ev('document.querySelector("body > a").remove()');rejected=False
  try:tool('click',session=sid,ref=old)
  except McpToolError as error:rejected='stale' in str(error) or 'changed' in str(error)
  check('formatting-clone-does-not-weaken-native-stale-refs',rejected)
  load('<b>outer<template><a href=/forbidden><script>globalThis.bad=1</script></template>after</b>');check('template-marker-does-not-reconstruct-inner-link-outside',ev('String(document.querySelectorAll("a").length)'),'0');check('template-script-stays-inert',ev('typeof bad'),'undefined')
  load('<div id=host></div>');ev('document.getElementById("host").innerHTML='+json.dumps('<b><div><script src='+origin+'/forbidden.js>globalThis.bad=1</script></b>tail</div>'));check('fragment-adoption-keeps-script-inert',ev('typeof bad'),'undefined');check('fragment-adoption-keeps-script-network-inert',hits,['/next'])
  load('<b><div><script id=probe>globalThis.runs=(globalThis.runs||0)+1;globalThis.saved=document.getElementById("probe")</script></b>tail</div>');check('parser-adoption-does-not-replay-script',ev('String(runs)'),'1');check('adoption-moves-existing-script-identity',ev('String(document.getElementById("probe")===saved)'),'true')
  load('<b><div><meta http-equiv="Content-Security-Policy" content="script-src \'none\'"><script src='+origin+'/forbidden.js></script><script>globalThis.bad=1</script></b>tail</div>');check('CSP-survives-adoption-tree-repair',ev('typeof bad'),'undefined');check('CSP-prevents-external-preparation-during-repair',hits,['/next'])
  load('<p><b>one</p>two');load('<p id=other>other</p>',other);check('active-formatting-is-private-to-session',ev('String(document.querySelectorAll("b").length)',other),'0');load('<p>new</p>');check('new-document-has-no-prior-formatting',ev('document.body.innerHTML'),'<p>new</p>')
  closed=('<b data-x="'+'v'*1200+'"></b>')*200;load(closed);check('closed-format-token-storage-is-released',ev('String(document.querySelectorAll("b").length)'),'200')
  quota('clone','<b><div></b></div>'*1025);quota('entry','<table><marquee></table>'*513);quota('token bytes',''.join('<b data-x="'+f'{i:03}'+'v'*2300+'">' for i in range(110)));quota('work','<table><marquee></table>'*500+'<span></span>'*2600)
  load('<div id=host>before</div>');failed=False
  try:ev('try{document.getElementById("host").innerHTML='+json.dumps('<b><div></b></div>'*1025)+'}catch(e){}')
  except McpToolError as error:failed='formatting clone limit' in str(error)
  check('caught-page-exception-cannot-hide-native-quota-failure',failed);load('<p>healthy</p>');check('fragment-quota-recovery-creates-a-fresh-document',ev('document.body.innerHTML'),'<p>healthy</p>')
  tool('session_close',session=other);tool('session_close',session=sid)
 finally:client.close();server.shutdown();server.server_close();thread.join()
 assert before==pins();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual owned MCP/native original-token/factory/type/action/ref/template/script identity/CSP/session/EOF/token lifetime and independent entry/token/clone/work quota checks with fresh-document recovery. Native Rust unit separately proves atomic fragment staging. No new IO authority, hard native CPU/RSS, full WPT or security audit claim.',input_sha256=before,inputs_unchanged=True,HTTP_requests=hits,results=rows),indent=2)+'\n');print(dict(checks=len(rows)))
if __name__=='__main__':main()
