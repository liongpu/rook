#!/usr/bin/env python3
"""Actual MCP label authority, frame/ref, cancellation and HTTP submission."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from mcp_client import McpClient,McpToolError
from png_capture import capture_png
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/label-isolation.json');rows=[];hits=[]
 html='''<style>body{margin:0}label{display:block;width:200px;height:30px}input{display:block;width:200px;height:30px;padding:0}</style><form method=post action=/submit><label for=x>Name</label><input id=x name=name><label id=l for=c>Consent</label><input id=c type=checkbox name=consent value=yes><input id=y></form>'''
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):
   hits.append(['GET',self.path]);body=html.encode();self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
  def do_POST(self):
   size=int(self.headers['Content-Length']);assert size<=4096;body=self.rfile.read(size);hits.append(['POST',self.path,body.decode()]);reply=b'<title>Done</title><p>Hello Rook</p>';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(reply)));self.end_headers();self.wfile.write(reply)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
 paths=[Path(__file__),R/'scripts/mcp_client.py',R/'scripts/png_capture.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 def evaluate(src):return tool('evaluate',session=sid,source=src)['page']['result']
 def ref(p,name):return next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')==name)
 def check(name,actual,expected=True):
  row=dict(name=name,actual=actual,expected=expected,correct=actual==expected);rows.append(row);assert row['correct'],row
 def reject(name,n,fragment,**kw):
  try:tool(n,**kw)
  except McpToolError as e:check(name,fragment in str(e));return
  raise AssertionError('Expected rejection: '+name)
 try:
  client.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session'];p=tool('navigate',session=sid,url=origin+'/');tool('set_viewport',session=sid,width=320,height=240);tool('load',session=other,html=html)
  check('un-IDed-label-is-published',any(n['tag']=='label' and n['attributes'].get('for')=='x' for n in p['page']['snapshot']['nodes']))
  reject('foreign-label-ref','click','foreign',session=other,ref=ref(p,'l'))
  def point_label(selector):
   rect=json.loads(evaluate('JSON.stringify((()=>{const r=document.querySelector('+json.dumps(selector)+').getBoundingClientRect();return [r.x,r.y,r.width,r.height]})())'))
   meta,_=capture_png(tool,sid)
   return meta,rect
  meta,rect=point_label('label[for=x]');p=tool('click_at',session=sid,frame=meta['frame'],x=rect[0]+5,y=rect[1]+10)
  check('point-label-focuses-native-input',evaluate('document.activeElement.id'),'x')
  reject('focus-invalidates-old-frame','click_at','stale',session=sid,frame=meta['frame'],x=5,y=10)
  p=tool('snapshot',session=sid);p=tool('type_text',session=sid,ref=ref(p,'x'),text='Rook');check('current-focus-typing-after-label',evaluate('document.getElementById("x").value'),'Rook')
  # Page getter and method overrides cannot redirect a native label default.
  evaluate('const l=document.getElementById("l");Object.defineProperty(l,"control",{get:()=>document.getElementById("y")});Object.defineProperty(l,"htmlFor",{get:()=>"y"});l.click=()=>{throw Error("forged")};document.getElementById("c").click=()=>{throw Error("forged control")};document.getElementById("c").focus=()=>{throw Error("forged focus")};')
  p=tool('snapshot',session=sid);old=ref(p,'l');p=tool('click',session=sid,ref=old)
  check('semantic-label-ignores-page-control-getter',evaluate('String(document.getElementById("c").checked)'),'true')
  check('semantic-label-focus-ignores-page-method',evaluate('document.activeElement.id'),'c')
  reject('checkbox-invalidates-label-ref','click','stale',session=sid,ref=old)
  # Point click uses native hit ownership too, with the same overridden getters.
  meta,rect=point_label('#l');tool('click_at',session=sid,frame=meta['frame'],x=rect[0]+5,y=rect[1]+10)
  check('point-label-ignores-page-control-getter',evaluate('String(document.getElementById("c").checked)'),'false')
  p=tool('snapshot',session=sid);tool('click',session=sid,ref=ref(p,'l'))
  # Actual browser form navigation, not JS fetch or a fabricated server response.
  p=tool('evaluate',session=sid,source='document.querySelector("form").requestSubmit()')
  check('actual-label-driven-form-POST',hits,[['GET','/'],['POST','/submit','name=Rook&consent=yes']])
  check('actual-POST-response',p['page']['snapshot']['text'],'Hello Rook')
  for name,handler in [('cancel','e.preventDefault()'),('disable','document.getElementById("c").disabled=true'),('remove','document.getElementById("c").remove()'),('inert','document.getElementById("c").setAttribute("inert","")')]:
   p=tool('load',session=sid,html=html+'<script>document.getElementById("l").onclick=e=>{'+handler+'}</script>');tool('click',session=sid,ref=ref(p,'l'));check('handler-revalidation-'+name,evaluate('String(document.getElementById("c")?.checked??false)'),'false')
  p=tool('load',session=sid,html=html+'<script>document.getElementById("c").onfocus=()=>location.href="http://169.254.169.254/latest/meta-data/"</script>');reject('label-focus-navigation-SSRF','click','non-public address',session=sid,ref=ref(p,'l'))
  p=tool('load',session=sid,html=html);check('fresh-document-recovers-after-policy-rejection',evaluate('6*7'),'42')
  p=tool('load',session=sid,html=html+'<script>document.getElementById("l").onclick=()=>{while(true){}}</script>');reject('label-handler-deadline','click','deadline',session=sid,ref=ref(p,'l'))
  tool('load',session=sid,html=html);check('fresh-document-recovers-after-deadline',evaluate('6*7'),'42')
  check('other-session-state-unaffected',tool('evaluate',session=other,source='String(document.getElementById("c").checked)')['page']['result'],'false')
  tool('session_close',session=sid);tool('session_close',session=other)
 finally:
  client.close();server.shutdown();server.server_close();thread.join()
 assert pins()==before;output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual MCP semantic/point label activation, native state under getter overrides, stale/foreign refs/frame, cancellation/revalidation, owned HTTP form POST, SSRF/deadline and fresh-document recovery. Bounded probes, not security audit or full platform input/accessibility.',input_sha256=before,inputs_unchanged=True,http_requests=hits,results=rows),indent=2)+'\n');print({'checks':len(rows),'correct':sum(r['correct'] for r in rows)})
if __name__=='__main__':main()
