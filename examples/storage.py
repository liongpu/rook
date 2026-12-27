#!/usr/bin/env python3
"""Actual AI form -> storage -> navigation -> checkout -> verified POST."""
import sys
sys.dont_write_bytecode=True
import json,threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
from mcp_client import McpClient
HOME='''<input id=name><button id=go>Continue</button><script>document.getElementById('go').onclick=()=>{localStorage.person=document.getElementById('name').value;sessionStorage.cart='book-2';location.href='/checkout'}</script>'''
CHECKOUT='''<p id=out>Waiting</p><form method=post action=/done><input id=person type=hidden name=person><input id=cart type=hidden name=cart><button id=send>Confirm</button></form><script>document.getElementById('person').value=localStorage.person;document.getElementById('cart').value=sessionStorage.cart;document.getElementById('out').textContent='Ready '+localStorage.person</script>'''
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else 'artifacts/rook').resolve();hits=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def reply(self,html):
   body=html.encode();self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
  def do_GET(self):hits.append(['GET',self.path]);self.reply(CHECKOUT if self.path=='/checkout' else HOME)
  def do_POST(self):
   size=int(self.headers['Content-Length']);assert size<=4096;data=self.rfile.read(size).decode();hits.append(['POST',self.path,data]);self.reply('<p>Hello Rook</p><script>localStorage.removeItem("person");sessionStorage.clear()</script>')
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';c=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
 def tool(n,**kw):return json.loads(c.tool('rook_'+n,kw))
 def ref(p,name):return next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')==name)
 try:
  c.initialize();sid=tool('session_create')['session'];p=tool('navigate',session=sid,url=origin+'/');p=tool('fill',session=sid,ref=ref(p,'name'),value='Rook');p=tool('click',session=sid,ref=ref(p,'go'));assert 'Ready Rook' in p['page']['snapshot']['text'];p=tool('click',session=sid,ref=ref(p,'send'));assert p['page']['snapshot']['text']=='Hello Rook';assert hits==[['GET','/'],['GET','/checkout'],['POST','/done','person=Rook&cart=book-2']],hits
  p=tool('evaluate',session=sid,source='JSON.stringify([localStorage.length,sessionStorage.length])');assert json.loads(p['page']['result'])==[0,0];tool('session_close',session=sid);print('Hello Rook')
 finally:c.close();server.shutdown();server.server_close();thread.join()
if __name__=='__main__':main()
