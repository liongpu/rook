#!/usr/bin/env python3
"""AI follows a repaired anchor, fills a repaired form and verifies its actual POST."""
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
   hits.append((self.path,'GET',''))
   if self.path=='/':body=b'<!doctype html><a id=old href=/wrong>Old<div><a id=next href=/form>Continue</a></div>'
   elif self.path=='/form':body=b'<!doctype html><form method=post action=/receipt><b><p><label for=person>Name</label><input id=person name=person></b><button id=submit>Send</button></p></form>'
   else:body=b'Wrong destination'
   self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
  def do_POST(self):
   data=self.rfile.read(int(self.headers['Content-Length'])).decode();hits.append((self.path,'POST',data));body=b'<!doctype html><p id=result>Hello Rook</p>' if data=='person=Rook' else b'Wrong body';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 def ref(page,identifier):return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==identifier)
 try:
  client.initialize();sid=tool('session_create')['session'];page=tool('navigate',session=sid,url=origin+'/');page=tool('click',session=sid,ref=ref(page,'next'));assert page['page']['url']==origin+'/form';tool('fill',session=sid,ref=ref(page,'person'),value='Rook');page=tool('snapshot',session=sid);page=tool('click',session=sid,ref=ref(page,'submit'));assert page['page']['snapshot']['text']=='Hello Rook';tool('session_close',session=sid)
 finally:client.close();server.shutdown();server.server_close();thread.join()
 assert hits==[('/','GET',''),('/form','GET',''),('/receipt','POST','person=Rook')],hits
 print('Hello Rook')
if __name__=='__main__':main()
