#!/usr/bin/env python3
"""Native AI viewport, responsive Rust CSS, live MQL and fill/click; no pixel/render claim."""
import functools,json,sys,threading
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
ROOT=Path(__file__).resolve().parents[1];sys.path.insert(0,str(ROOT/'scripts'))
from mcp_client import McpClient
class Handler(SimpleHTTPRequestHandler):
    def log_message(self,*args):pass
server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(ROOT/'benchmarks/fixtures')));thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'artifacts/rook').resolve();client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
def tool(method,**p):return json.loads(client.tool('rook_'+method,p))
def ref(session,id):return next(n['ref'] for n in tool('snapshot',session=session)['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
try:
    client.initialize();s=tool('session_create')['session'];tool('navigate',session=s,url=origin+'/warm-viewport.html');tool('set_viewport',session=s,width=500,height=900);tool('fill',session=s,ref=ref(s,'name'),value='Rook');tool('click',session=s,ref=ref(s,'go'))
    source='JSON.stringify({text:document.getElementById("status").textContent,color:getComputedStyle(document.getElementById("status")).color,font:getComputedStyle(document.getElementById("status")).fontSize,mode:document.body.getAttribute("data-view"),events:viewportEvents})'
    actual=json.loads(tool('evaluate',session=s,source=source)['page']['result'])
    if actual!={'text':'Hello Rook','color':'rgb(0, 128, 0)','font':'50px','mode':'narrow','events':[True]}:raise RuntimeError(actual)
    tool('set_viewport',session=s,width=1280,height=720);actual=json.loads(tool('evaluate',session=s,source=source)['page']['result'])
    if actual!={'text':'Hello Rook','color':'rgb(0, 0, 128)','font':'128px','mode':'wide','events':[True,False]}:raise RuntimeError(actual)
    print(actual['text']);tool('session_close',session=s)
finally:client.close();server.shutdown();server.server_close();thread.join()
