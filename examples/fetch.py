#!/usr/bin/env python3
"""Native AI -> page Request/JSON POST -> owned HTTP server; stdlib only."""
import json,sys,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
ROOT=Path(__file__).resolve().parents[1];sys.path.insert(0,str(ROOT/'scripts'))
from mcp_client import McpClient
class Handler(BaseHTTPRequestHandler):
    def log_message(self,*args):pass
    def do_POST(self):
        length=int(self.headers.get('Content-Length','0'))
        if not 0<=length<=65536:self.send_error(413);return
        data=json.loads(self.rfile.read(length));body=json.dumps({'message':'Hello '+data['name']}).encode()
        self.send_response(200);self.send_header('Content-Type','application/json');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'artifacts/rook').resolve();client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
try:
    client.initialize();session=tool('session_create')['session']
    tool('load',session=session,url=origin+'/',html='<button id=go>Send JSON</button><p id=out>Waiting</p><script>document.getElementById("go").onclick=async()=>{const request=new Request("/hello",{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({name:"Rook"})});const value=await (await fetch(request)).json();const out=document.getElementById("out");out.textContent=value.message;out.setAttribute("data-ready","1")};</script>')
    page=tool('snapshot',session=session);reference=next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go');tool('click',session=session,ref=reference)
    if not tool('wait',session=session,selector='[data-ready]',timeout_ms=1500)['condition_met']:raise RuntimeError('POST did not settle')
    print(json.loads(tool('extract',session=session,selector='#out')['page']['result'])[0]);tool('session_close',session=session)
finally:
    client.close();server.shutdown();server.server_close();thread.join()
