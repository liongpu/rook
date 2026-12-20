#!/usr/bin/env python3
"""Owned HTTP widget PNG -> native point focus -> typing -> actual form POST."""
import sys
sys.dont_write_bytecode=True
import html,json,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs
R=Path(__file__).resolve().parents[1];sys.path.insert(0,str(R/'scripts'))
from mcp_client import McpClient
from png_capture import capture_png
posts=[]
class Handler(BaseHTTPRequestHandler):
 def log_message(self,*a):pass
 def reply(self,s):
  b=s.encode();self.send_response(200);self.send_header('Content-Type','text/html;charset=utf-8');self.send_header('Content-Length',str(len(b)));self.end_headers();self.wfile.write(b)
 def do_GET(self):self.reply('''<style>body{margin:0;font:16px/24px "Noto Sans";background-color:#f4f7fb}form{width:280px;padding:20px}input{display:block;width:260px;height:32px;padding:4px;margin:8px 0}button{display:block;width:120px;padding:8px;background-color:#1769e0;color:white}</style><form action=/submit method=post><p>Native form controls</p><input id=name name=name placeholder="Your name"><input type=password value="Hidden secret"><button>Send</button></form>''')
 def do_POST(self):
  b=self.rfile.read(int(self.headers['Content-Length']));posts.append((self.path,b));name=parse_qs(b.decode())['name'][0];self.reply('<h1 id=result>Hello '+html.escape(name)+'</h1>')
server=ThreadingHTTPServer(('127.0.0.1',0),Handler);t=threading.Thread(target=server.serve_forever,daemon=True);t.start();origin=f'http://127.0.0.1:{server.server_port}';binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'artifacts/rook').resolve();c=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
def tool(n,**kw):return json.loads(c.tool('rook_'+n,kw))
try:
 c.initialize();sid=tool('session_create')['session'];tool('load',session=sid,html='<p>Owned</p>');tool('set_viewport',session=sid,width=320,height=280);tool('navigate',session=sid,url=origin+'/');meta,data=capture_png(tool,sid);(R/'reports/latest/widget-preview.png').write_bytes(data);r=json.loads(tool('evaluate',session=sid,source='JSON.stringify(document.getElementById("name").getBoundingClientRect().toJSON())')['page']['result']);tool('click_at',session=sid,frame=meta['frame'],x=r['x']+10,y=r['y']+10);assert tool('evaluate',session=sid,source='document.activeElement.id')['page']['result']=='name'
 for key in 'Rook':tool('press_key',session=sid,key=key)
 meta,data=capture_png(tool,sid);(R/'reports/latest/widget-preview.png').write_bytes(data);tool('press_key',session=sid,key='Enter');s=tool('evaluate',session=sid,source='document.getElementById("result").textContent')['page']['result'];assert s=='Hello Rook' and posts==[('/submit',b'name=Rook')],(s,posts);tool('session_close',session=sid);print(s)
finally:c.close();server.shutdown();server.server_close();t.join()
