"""Actual AI form POST gated by correctly tokenized double-escaped script."""
import sys
sys.dont_write_bytecode=True
import json,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
from mcp_client import McpClient
hits=[]
HTML=b'''<!doctype html><script>
<!--
const raw="<script></script><input id=ghost>";
// -->
globalThis.ready=true;
</script><form method=post action=/receipt><input id=person name=person =ignored=ok data-q=a"b><button id=go name=go value=yes>Send</button></form><script>document.querySelector('form').addEventListener('submit',e=>{if(!globalThis.ready||document.getElementById('ghost')||document.getElementById('person').getAttribute('data-q')!=='a"b')e.preventDefault()})</script>'''
class Handler(BaseHTTPRequestHandler):
 def log_message(self,*args):pass
 def reply(self,body):self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 def do_GET(self):hits.append(('GET',self.path,''));self.reply(HTML)
 def do_POST(self):
  body=self.rfile.read(int(self.headers['Content-Length'])).decode();hits.append(('POST',self.path,body));self.reply(b'<!doctype html><p id=receipt>Hello Rook</p>')
server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(Path(sys.argv[1] if len(sys.argv)>1 else 'artifacts/rook').resolve()),'mcp','--allow-loopback-origin',origin])
def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
def ref(p,id):return next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
try:
 client.initialize();sid=tool('session_create')['session'];p=tool('navigate',session=sid,url=origin+'/');tool('fill',session=sid,ref=ref(p,'person'),value='Rook');p=tool('snapshot',session=sid);p=tool('click',session=sid,ref=ref(p,'go'));assert p['page']['url']==origin+'/receipt';assert json.loads(tool('extract',session=sid,selector='#receipt')['page']['result'])==['Hello Rook'];assert hits==[('GET','/',''),('POST','/receipt','person=Rook&go=yes')];tool('session_close',session=sid);print('Hello Rook')
finally:client.close();server.shutdown();server.server_close();thread.join()
