"""AI HTTP POST requires shared Ruby recovery and inert frameset fragment DOM."""
import sys
sys.dont_write_bytecode=True
import json,threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
from mcp_client import McpClient
hits=[]
HTML=b'''<!doctype html><form id=f method=post action=/receipt><ruby id=r><rb><input id=person name=person><rt id=hint>Name<rb><button id=go name=go value=yes>Send</button></ruby></form><script>const frames=document.createElement('frameset');frames.innerHTML='<frame name=kept><noframes><input id=ghost></noframes>';const ready=document.getElementById('r').children.length===3&&document.getElementById('go').parentNode.parentNode.id==='r'&&frames.querySelector('frame').name==='kept'&&frames.querySelector('input')===null;document.getElementById('f').addEventListener('submit',e=>{if(!ready)e.preventDefault()});</script>'''
class Handler(BaseHTTPRequestHandler):
 def log_message(self,*args):pass
 def reply(self,b):self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(b)));self.end_headers();self.wfile.write(b)
 def do_GET(self):hits.append(('GET',self.path,''));self.reply(HTML)
 def do_POST(self):
  data=self.rfile.read(int(self.headers['Content-Length'])).decode();hits.append(('POST',self.path,data));self.reply(b'<!doctype html><p id=receipt>Hello Rook</p>')
server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(Path(sys.argv[1] if len(sys.argv)>1 else 'artifacts/rook').resolve()),'mcp','--allow-loopback-origin',origin])
def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
def ref(p,id):return next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
try:
 client.initialize();sid=tool('session_create')['session'];p=tool('navigate',session=sid,url=origin+'/');tool('fill',session=sid,ref=ref(p,'person'),value='Rook');p=tool('snapshot',session=sid);p=tool('click',session=sid,ref=ref(p,'go'));assert p['page']['url']==origin+'/receipt';assert json.loads(tool('extract',session=sid,selector='#receipt')['page']['result'])==['Hello Rook'];assert hits==[('GET','/',''),('POST','/receipt','person=Rook&go=yes')];tool('session_close',session=sid);print('Hello Rook')
finally:client.close();server.shutdown();server.server_close();thread.join()
