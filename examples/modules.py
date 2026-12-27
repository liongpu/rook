#!/usr/bin/env python3
"""Native AI fill/click with a real static module graph, stdlib only."""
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
def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
def reference(session,id):
    page=tool('snapshot',session=session)['page'];return next(n['ref'] for n in page['snapshot']['nodes'] if n['attributes'].get('id')==id)
try:
    client.initialize();session=tool('session_create')['session'];tool('navigate',session=session,url=origin+'/warm-module.html')
    if not tool('wait',session=session,selector='#go[data-module-ready]',timeout_ms=1500)['condition_met']:raise RuntimeError('module graph did not settle')
    tool('fill',session=session,ref=reference(session,'name'),value='Rook');tool('click',session=session,ref=reference(session,'go'))
    if not tool('wait',session=session,selector='#status[data-done]',timeout_ms=1500)['condition_met']:raise RuntimeError('module click did not settle')
    print(json.loads(tool('extract',session=session,selector='#status')['page']['result'])[0]);tool('session_close',session=session)
finally:
    client.close();server.shutdown();server.server_close();thread.join()
