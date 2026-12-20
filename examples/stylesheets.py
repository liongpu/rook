#!/usr/bin/env python3
"""Native AI controls with two real brokered CSS resources, no render claim."""
import functools,json,sys,threading
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
ROOT=Path(__file__).resolve().parents[1];sys.path.insert(0,str(ROOT/'scripts'))
from mcp_client import McpClient
class Handler(SimpleHTTPRequestHandler):
    def do_GET(self):
        if self.path!='/stylesheet-example.html':return super().do_GET()
        data=(ROOT/'benchmarks/fixtures/warm-external-style.html').read_text().replace('__BASE__','./').encode();self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(data)));self.end_headers();self.wfile.write(data)
    def log_message(self,*args):pass
server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(ROOT/'benchmarks/fixtures')));thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'artifacts/rook').resolve();client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
def tool(method,**p):return json.loads(client.tool('rook_'+method,p))
def ref(session,id):return next(n['ref'] for n in tool('snapshot',session=session)['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
try:
    client.initialize();s=tool('session_create')['session'];tool('navigate',session=s,url=origin+'/stylesheet-example.html');tool('fill',session=s,ref=ref(s,'name'),value='Rook');tool('click',session=s,ref=ref(s,'go'))
    actual=json.loads(tool('evaluate',session=s,source='JSON.stringify({text:document.getElementById("status").textContent,color:getComputedStyle(document.getElementById("status")).color,padding:getComputedStyle(document.getElementById("status")).padding,margin:getComputedStyle(document.getElementById("status")).marginTop})')['page']['result'])
    if actual!={'text':'Hello Rook','color':'rgb(0, 128, 0)','padding':'2px 4px','margin':'3px'}:raise RuntimeError(actual)
    print(actual['text']);tool('session_close',session=s)
finally:client.close();server.shutdown();server.server_close();thread.join()
