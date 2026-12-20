#!/usr/bin/env python3
"""Owned HTTP form -> native Tab/type/Tab/Enter -> actual broker POST."""
import sys
sys.dont_write_bytecode=True
import html,json,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs
R=Path(__file__).resolve().parents[1];sys.path.insert(0,str(R/'scripts'))
from mcp_client import McpClient
posts=[]
class Handler(BaseHTTPRequestHandler):
 def log_message(self,*a):pass
 def send(self,body):
  data=body.encode();self.send_response(200);self.send_header('Content-Type','text/html;charset=utf-8');self.send_header('Content-Length',str(len(data)));self.end_headers();self.wfile.write(data)
 def do_GET(self):self.send('<form method=post action="/submit"><input id=name name=name><button id=go>Send</button></form>')
 def do_POST(self):
  data=self.rfile.read(int(self.headers['Content-Length']));posts.append((self.path,data));name=parse_qs(data.decode())['name'][0];self.send('<h1 id=result>Hello '+html.escape(name)+'</h1>')
server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'artifacts/rook').resolve();c=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
def tool(n,**kw):return json.loads(c.tool('rook_'+n,kw))
try:
 c.initialize();sid=tool('session_create')['session'];tool('navigate',session=sid,url=origin+'/');p=tool('press_key',session=sid,key='Tab');ref=next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')=='name');tool('type_text',session=sid,ref=ref,text='Rook');tool('press_key',session=sid,key='Tab');tool('press_key',session=sid,key='Enter');value=tool('evaluate',session=sid,source='document.getElementById("result").textContent')['page']['result'];assert value=='Hello Rook' and posts==[('/submit',b'name=Rook')],(value,posts);tool('session_close',session=sid);print(value)
finally:c.close();server.shutdown();server.server_close();thread.join()
