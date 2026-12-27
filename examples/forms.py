#!/usr/bin/env python3
"""AI fill/click -> actual owned HTTP POST -> fresh document; stdlib only."""
import html,json,sys,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qsl
sys.dont_write_bytecode=True
ROOT=Path(__file__).resolve().parents[1];sys.path.insert(0,str(ROOT/'scripts'))
from mcp_client import McpClient
class Handler(BaseHTTPRequestHandler):
    def log_message(self,*args):pass
    def do_POST(self):
        length=int(self.headers.get('Content-Length','0'))
        if length>65536:self.send_error(413);return
        fields=dict(parse_qsl(self.rfile.read(length).decode()))
        body=('<p id=done>Hello '+html.escape(fields.get('name',''))+'</p>').encode()
        self.send_response(200);self.send_header('Content-Type','text/html;charset=utf-8');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
origin=f'http://127.0.0.1:{server.server_port}';binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'artifacts/rook').resolve()
client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
def tool(name,**params):return json.loads(client.tool('rook_'+name,params))
def ref(p,name):return next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')==name)
try:
    client.initialize();s=tool('session_create')['session']
    p=tool('load',session=s,url=origin+'/',html='<form action="/hello" method=post><input id=name name=name required><button id=go>Submit</button></form>')
    p=tool('fill',session=s,ref=ref(p,'name'),value='Rook');tool('click',session=s,ref=ref(p,'go'))
    print(json.loads(tool('extract',session=s,selector='#done')['page']['result'])[0]);tool('session_close',session=s)
finally:
    client.close();server.shutdown();server.server_close();thread.join()
