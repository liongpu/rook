#!/usr/bin/env python3
"""Owned import-map/JSON/SRI graph controlled by native AI tools, stdlib only."""
import base64,functools,hashlib,json,sys,threading
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
ROOT=Path(__file__).resolve().parents[1];sys.path.insert(0,str(ROOT/'scripts'))
from mcp_client import McpClient
FIXTURES=ROOT/'benchmarks/fixtures'
class Handler(SimpleHTTPRequestHandler):
    def log_message(self,*args):pass
    def do_GET(self):
        if self.path=='/warm-mapped-json.html':
            source=(FIXTURES/'warm-mapped-json.html').read_text().replace('__BASE__','/')
            for placeholder,name in [('__MAIN_SRI__','mapped-main.js'),('__FORMAT_SRI__','mapped-format.js'),('__CONFIG_SRI__','mapped-config.json')]:
                source=source.replace(placeholder,'sha256-'+base64.b64encode(hashlib.sha256((FIXTURES/name).read_bytes()).digest()).decode())
            raw=source.encode();self.send_response(200);self.send_header('Content-Type','text/html; charset=utf-8');self.send_header('Content-Length',str(len(raw)));self.end_headers();self.wfile.write(raw)
        else:super().do_GET()
server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(FIXTURES)))
thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'artifacts/rook').resolve()
client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
def reference(session,id):
    return next(n['ref'] for n in tool('snapshot',session=session)['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
try:
    client.initialize();session=tool('session_create')['session'];tool('navigate',session=session,url=origin+'/warm-mapped-json.html')
    if not tool('wait',session=session,selector='#go[data-module-ready]',timeout_ms=1500)['condition_met']:raise RuntimeError('mapped graph did not settle')
    tool('fill',session=session,ref=reference(session,'name'),value='Rook');tool('click',session=session,ref=reference(session,'go'))
    if not tool('wait',session=session,selector='#status[data-done]',timeout_ms=1500)['condition_met']:raise RuntimeError('mapped graph click did not settle')
    assert tool('evaluate',session=session,source='mappedMarker')['page']['result']=='mapped-json'
    print(json.loads(tool('extract',session=session,selector='#status')['page']['result'])[0]);tool('session_close',session=session)
finally:client.close();server.shutdown();server.server_close();thread.join()
