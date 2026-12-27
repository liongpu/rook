#!/usr/bin/env python3
"""Native AI font shorthand/cascade/reset metadata, no font IO/shape/render claim."""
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
    client.initialize();s=tool('session_create')['session'];tool('navigate',session=s,url=origin+'/warm-font.html');tool('fill',session=s,ref=ref(s,'name'),value='Rook');tool('click',session=s,ref=ref(s,'go'))
    actual=json.loads(tool('evaluate',session=s,source='JSON.stringify({text:document.getElementById("status").textContent,style:getComputedStyle(document.getElementById("status")).fontStyle,size:getComputedStyle(document.getElementById("status")).fontSize,line:getComputedStyle(document.getElementById("status")).lineHeight,caps:getComputedStyle(document.getElementById("status")).fontVariantCaps,kerning:getComputedStyle(document.getElementById("status")).fontKerning})')['page']['result'])
    if actual!={'text':'Hello Rook','style':'italic','size':'20px','line':'30px','caps':'small-caps','kerning':'auto'}:raise RuntimeError(actual)
    print(actual['text']);tool('session_close',session=s)
finally:client.close();server.shutdown();server.server_close();thread.join()
