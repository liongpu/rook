#!/usr/bin/env python3
"""AI fills a renamed control; page past-name lookup is required before real POST."""
import sys
sys.dont_write_bytecode=True
import json,threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
from mcp_client import McpClient
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else 'artifacts/rook').resolve();hits=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):
   hits.append((self.path,'GET',''));body=b'''<!doctype html><form id=f method=post action=/receipt><input id=person name=legacy><button id=submit name=go value=yes>Send</button></form><script>const f=document.getElementById('f'),saved=f.legacy;saved.name='person';document.getElementById('submit').addEventListener('click',e=>{e.preventDefault();if(f.legacy!==saved)return;f.legacy.value+='!';HTMLFormElement.prototype.requestSubmit.call(f,document.getElementById('submit'))})</script>''';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
  def do_POST(self):
   body=self.rfile.read(int(self.headers['Content-Length'])).decode();hits.append((self.path,'POST',body));reply=b'<!doctype html><p>Hello Rook</p>';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(reply)));self.end_headers();self.wfile.write(reply)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 def ref(p,i):return next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')==i)
 try:
  client.initialize();sid=tool('session_create')['session'];p=tool('navigate',session=sid,url=origin+'/');tool('fill',session=sid,ref=ref(p,'person'),value='Rook');p=tool('snapshot',session=sid);p=tool('click',session=sid,ref=ref(p,'submit'));assert p['page']['snapshot']['text']=='Hello Rook';tool('session_close',session=sid)
 finally:client.close();server.shutdown();server.server_close();thread.join()
 assert hits==[('/','GET',''),('/receipt','POST','person=Rook%21&go=yes')],hits
 print('Hello Rook')
if __name__=='__main__':main()
