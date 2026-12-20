#!/usr/bin/env python3
"""Native parser state, script/CSP/ref/resource bounds through actual MCP/HTTP."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else 'reports/latest/html-tree-isolation.json');rows=[];hits=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):
   hits.append(self.path)
   if self.path=='/block.js':body=b'globalThis.boundary=[document.querySelectorAll("td").length,document.getElementById("later")===null,document.getElementById("host").textContent];document.getElementById("host").append(document.getElementById("table"));';mime='text/javascript'
   elif self.path=='/forbidden.js':body=b'globalThis.forbidden=true';mime='text/javascript'
   else:body=b'<!doctype html><div id=host></div><table id=table>BEFORE<script src=/block.js></script>AFTER<tr><td id=later>cell</table>';mime='text/html'
   self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);paths=[Path(__file__),R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 def ev(src,s=None):return tool('evaluate',session=s or sid,source=src)['page']['result']
 def load(html,s=None):return tool('load',session=s or sid,html=html)
 def check(name,actual,expected=True):row=dict(name=name,actual=actual,expected=expected,correct=actual==expected);rows.append(row);print(name,row['correct'],flush=True);assert row['correct'],row
 try:
  client.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session'];tool('navigate',session=sid,url=origin+'/');check('blocking-script-sees-only-preceding-table-content',json.loads(ev('JSON.stringify(boundary)')),[0,True,'']);check('blocking-resource-is-not-replayed',hits.count('/block.js'),1)
  check('foster-location-follows-script-relocated-table',ev('document.getElementById("host").innerHTML'), 'AFTER<table id="table"><script src="/block.js"></script><tbody><tr><td id="later">cell</td></tr></tbody></table>')
  load('<table><td id=first>A<td id=second>B</table>');loaded=tool('snapshot',session=sid);old=next(n['ref'] for n in loaded['page']['snapshot']['nodes'] if n['attributes'].get('id')=='first');ev('document.getElementById("first").replaceWith(document.createElement("button"))');rejected=False
  try:tool('click',session=sid,ref=old)
  except McpToolError as error:rejected='stale' in str(error) or 'changed' in str(error)
  check('implicit-parser-nodes-do-not-weaken-stale-ref-validation',rejected)
  load('<table><template><script>globalThis.bad=true</script><tr><td>T</template><tr><td>R</table>');check('template-table-script-remains-inert',ev('typeof bad'),'undefined');check('template-content-does-not-enter-document-queries',ev('String(document.querySelectorAll("td").length)'),'1')
  load('<table><td><meta http-equiv="Content-Security-Policy" content="script-src \'none\'"><script src="'+origin+'/forbidden.js"></script><script>globalThis.bad=true</script></table>');check('CSP-meta-in-cell-blocks-following-inline-script',ev('typeof bad'),'undefined');check('CSP-meta-in-cell-blocks-network-preparation','/forbidden.js' not in hits)
  load('<table><td id=one>A</table>',other);load('<table><td id=two>B</table>');check('parser-state-is-private-to-session',ev('document.querySelector("td").id',other),'one');check('new-realm-does-not-retain-prior-parser-mode',ev('document.querySelector("td").id'),'two')
  for name,html in [('depth','<table><td>'*100),('work','<div>'*100+'</caption>'*6000),('nodes','<table>'+('<tr><td>x'*6000))]:
   rejected=False
   try:load(html)
   except McpToolError as error:rejected='limit' in str(error)
   check(name+'-limit-rejects-document',rejected);load('<p id=recovered>ok</p>');check(name+'-limit-allows-fresh-document-recovery',ev('document.body.innerHTML'),'<p id="recovered">ok</p>')
  load('<table> terminal');check('EOF-flush-does-not-leak-into-next-load',ev('document.body.innerHTML'),' terminal<table></table>');load('<p>new</p>');check('fresh-document-has-no-pending-table-text',ev('document.body.innerHTML'),'<p>new</p>')
  tool('session_close',session=other);tool('session_close',session=sid)
 finally:client.close();server.shutdown();server.server_close();thread.join()
 assert before==pins();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual owned MCP/native parser script boundary/relocation/implicit nodes, CSP/inert template, session/ref/reset and depth/node/lifetime-work recovery checks. No added IO authority, sustained fuzz or production-security/WPT claim.',input_sha256=before,inputs_unchanged=True,HTTP_requests=hits,results=rows),indent=2)+'\n');print(dict(checks=len(rows)))
if __name__=='__main__':main()
