#!/usr/bin/env python3
"""Real HTTP image -> native AI click -> decode() -> trusted passive PNG-in-SVG."""
import functools,json,sys,threading
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
ROOT=Path(__file__).resolve().parents[1];sys.path.insert(0,str(ROOT/'scripts'))
from mcp_client import McpClient
from svg_preview import decode_preview
class Handler(SimpleHTTPRequestHandler):
    def log_message(self,*a):pass
    def do_GET(self):
        if self.path!='/warm-images.html':return super().do_GET()
        body=(ROOT/'benchmarks/fixtures/warm-images.html').read_text().replace('__BASE__','images/').encode();self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(ROOT/'benchmarks/fixtures')));thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'artifacts/rook').resolve();client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
try:
    client.initialize();sid=tool('session_create')['session'];r=tool('navigate',session=sid,url=origin+'/warm-images.html');ref=next(n['ref'] for n in r['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go');tool('click',session=sid,ref=ref)
    if not tool('wait',session=sid,selector='[data-done]',timeout_ms=1000)['condition_met']:raise RuntimeError('Image readiness failed')
    if tool('evaluate',session=sid,source='document.getElementById("status").textContent')['page']['result']!='Image ready 24x40':raise RuntimeError('Wrong raster')
    svg=decode_preview(tool('render_svg',session=sid)['page']['result'])
    if '<image ' not in svg or 'data:image/png;base64,' not in svg:raise RuntimeError('Missing native pixels')
    print('Hello Rook');tool('session_close',session=sid)
finally:client.close();server.shutdown();server.server_close();thread.join()
