#!/usr/bin/env python3
"""Owned HTTP -> native AI action -> original Rust paint -> bounded native PNG chunks."""
import functools,json,sys,threading
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
ROOT=Path(__file__).resolve().parents[1];sys.path.insert(0,str(ROOT/'scripts'))
from mcp_client import McpClient
from png_capture import capture_png
class Handler(SimpleHTTPRequestHandler):
    def log_message(self,*a):pass
server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(ROOT/'benchmarks/fixtures')));thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'artifacts/rook').resolve();client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
try:
    client.initialize();sid=tool('session_create')['session'];page=tool('navigate',session=sid,url=origin+'/layout-preview.html');before,_=capture_png(tool,sid);tool('click_at',session=sid,frame=before['frame'],x=340,y=470)
    if tool('evaluate',session=sid,source='document.getElementById("status").textContent')['page']['result']!='Hello Rook':raise RuntimeError('Native AI action failed')
    meta,data=capture_png(tool,sid)
    if (meta['width'],meta['height'])!=(1280,720):raise RuntimeError('Native frame bounds')
    out=ROOT/'reports/latest/native-preview.png';out.parent.mkdir(parents=True,exist_ok=True);out.write_bytes(data);tool('session_close',session=sid);print('Hello Rook')
finally:client.close();server.shutdown();server.server_close();thread.join()
