#!/usr/bin/env python3
"""Owned HTTP -> native AI click -> trusted Rust SVG export, not an HTML screenshot."""
import functools,hashlib,json,sys,threading
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
ROOT=Path(__file__).resolve().parents[1];sys.path.insert(0,str(ROOT/'scripts'))
from mcp_client import McpClient
from svg_preview import decode_preview
class Handler(SimpleHTTPRequestHandler):
    def log_message(self,*a):pass
server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(ROOT/'benchmarks/fixtures')));thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'artifacts/rook').resolve();client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
try:
    client.initialize();sid=tool('session_create')['session'];page=tool('navigate',session=sid,url=origin+'/layout-preview.html');ref=next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go');tool('click',session=sid,ref=ref)
    result=tool('render_svg',session=sid);svg=decode_preview(result['page']['result'],result['page']['dom_revision'],result['viewport'])
    if not svg.startswith('<svg ') or '<path ' not in svg or '<use ' not in svg or len(svg.encode())>192*1024:raise RuntimeError('Missing native vector output')
    if any(s in svg for s in ['<text','<script','foreignObject','http://127.0.0.1','https://']):raise RuntimeError('Unexpected HTML/external resource in native SVG')
    if '<image ' not in svg or 'data:image/png;base64,' not in svg:raise RuntimeError('Missing native decoded raster')
    out=ROOT/'reports/latest/preview.svg';out.parent.mkdir(exist_ok=True,parents=True);out.write_text(svg)
    if tool('evaluate',session=sid,source='document.getElementById("status").textContent')['page']['result']!='Hello Rook':raise RuntimeError('Native AI action did not run')
    print('Hello Rook');tool('session_close',session=sid)
finally:client.close();server.shutdown();server.server_close();thread.join()
