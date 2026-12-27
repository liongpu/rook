#!/usr/bin/env python3
"""Owned AI sign-in -> HttpOnly cookie -> authenticated Fetch -> logout."""
import sys
sys.dont_write_bytecode=True
import json,threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
from mcp_client import McpClient
HOME='<form method=post action=/login><input id=user name=user required><input id=password type=password name=password required><button id=login>Sign in</button></form>'
ACCOUNT='''<p id=out>Signed in Rook</p><button id=load>Load private data</button><script>document.getElementById('load').onclick=()=>fetch('/private',{headers:{'X-Csrf':document.cookie.split('=')[1]}}).then(r=>r.json()).then(d=>{document.getElementById('out').textContent=d.message;document.body.setAttribute('data-ready','')})</script>'''
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else 'artifacts/rook').resolve();hits=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def send(self,status,body,mime='text/html',cookie=None,location=None):
   data=body.encode();self.send_response(status);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(data)))
   if cookie:self.send_header('Set-Cookie',cookie)
   if location:self.send_header('Location',location)
   self.end_headers();self.wfile.write(data)
  def do_GET(self):
   cookie=self.headers.get('Cookie','');hits.append(['GET',self.path,cookie]);signed='sid=fixture-session' in cookie
   if self.path=='/':self.send(200,HOME,cookie='csrf=owned; SameSite=Strict; Path=/')
   elif self.path=='/account':self.send(200 if signed else 401,ACCOUNT if signed else '<p>Signed out</p>')
   elif self.path=='/private':
    assert signed and self.headers.get('X-Csrf')=='owned';self.send(200,json.dumps(dict(message='Hello Rook')),'application/json')
   else:self.send(404,'<p>Missing</p>')
  def do_POST(self):
   count=int(self.headers.get('Content-Length','0'));assert count<=4096;body=self.rfile.read(count).decode();hits.append(['POST',self.path,body])
   if self.path=='/login':
    assert body=='user=Rook&password=owned-fixture';self.send(303,'',cookie='sid=fixture-session; Secure; HttpOnly; SameSite=Lax; Path=/',location='/account')
   elif self.path=='/logout':self.send(204,'',cookie='sid=; Max-Age=0; Secure; HttpOnly; Path=/')
   else:self.send(404,'<p>Missing</p>')
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';c=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
 def tool(n,**kw):return json.loads(c.tool('rook_'+n,kw))
 def ref(p,name):return next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')==name)
 try:
  c.initialize();sid=tool('session_create')['session'];p=tool('navigate',session=sid,url=origin+'/');p=tool('fill',session=sid,ref=ref(p,'user'),value='Rook');p=tool('fill',session=sid,ref=ref(p,'password'),value='owned-fixture');p=tool('click',session=sid,ref=ref(p,'login'));assert 'Signed in Rook' in p['page']['snapshot']['text'];p=tool('click',session=sid,ref=ref(p,'load'));ready=tool('wait',session=sid,selector='[data-ready]',timeout_ms=1000);assert ready['condition_met'];p=tool('snapshot',session=sid);assert 'Hello Rook' in p['page']['snapshot']['text'];p=tool('evaluate',session=sid,source='document.cookie');assert p['page']['result']=='csrf=owned'
  tool('evaluate',session=sid,source='fetch("/logout",{method:"POST"}).then(()=>document.body.setAttribute("data-logout",""))');ready=tool('wait',session=sid,selector='[data-logout]',timeout_ms=1000);assert ready['condition_met'];p=tool('navigate',session=sid,url=origin+'/account');assert p['page']['http_status']==401 and p['page']['snapshot']['text']=='Signed out';assert [r[:2] for r in hits]==[['GET','/'],['POST','/login'],['GET','/account'],['GET','/private'],['POST','/logout'],['GET','/account']],hits;tool('session_close',session=sid);print('Hello Rook')
 finally:c.close();server.shutdown();server.server_close();thread.join()
if __name__=='__main__':main()
