#!/usr/bin/env python3
"""AI controls an owned form after incremental table parsing and script-driven relocation."""
import sys
sys.dont_write_bytecode=True
import json,threading,urllib.parse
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
   if self.path=='/controls.js':
    body=b'globalThis.tableBoundary=[document.querySelectorAll("td").length,document.getElementById("submit")===null];document.getElementById("mount").append(document.getElementById("form-table"));';mime='text/javascript'
   else:
    body=b'<!doctype html><form method=post action=/receipt><div id=mount></div><table id=form-table><tr><td><label for=person>Name</label><td><input id=person name=person><script src=/controls.js></script><tr><td><button id=submit>Continue</button></table></form>';mime='text/html'
   self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
  def do_POST(self):
   body=self.rfile.read(int(self.headers['Content-Length'])).decode();hits.append((self.path,'POST',body));data=b'<!doctype html><p id=receipt>Hello Rook</p>' if body=='person=Rook' else b'Wrong body';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(data)));self.end_headers();self.wfile.write(data)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 def ref(page,id):return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
 try:
  client.initialize();sid=tool('session_create')['session'];page=tool('navigate',session=sid,url=origin+'/');state=json.loads(tool('evaluate',session=sid,source='JSON.stringify([tableBoundary,document.querySelectorAll("#mount > table > tbody > tr").length,document.getElementById("person").form.tagName])')['page']['result']);assert state==[[2,True],2,'FORM'],state
  page=tool('snapshot',session=sid);tool('fill',session=sid,ref=ref(page,'person'),value='Rook');page=tool('snapshot',session=sid);result=tool('click',session=sid,ref=ref(page,'submit'));assert result['page']['snapshot']['text']=='Hello Rook';tool('session_close',session=sid)
 finally:client.close();server.shutdown();server.server_close();thread.join()
 assert hits==[('/','GET',''),('/controls.js','GET',''),('/receipt','POST','person=Rook')],hits
 print('Hello Rook')
if __name__=='__main__':main()
