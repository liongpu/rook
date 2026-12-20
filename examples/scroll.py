#!/usr/bin/env python3
"""Owned HTTP -> root and nested native AI scroll -> PNG -> point click -> PNG."""
import functools,json,sys,threading
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
R=Path(__file__).resolve().parents[1];sys.path.insert(0,str(R/'scripts'))
from mcp_client import McpClient
from png_capture import capture_png
class Handler(SimpleHTTPRequestHandler):
 def log_message(self,*a):pass
server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(R/'benchmarks/fixtures')));thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'artifacts/rook').resolve();client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
try:
 client.initialize();sid=tool('session_create')['session'];tool('load',session=sid,html='<p>Owned</p>');tool('set_viewport',session=sid,width=640,height=360);tool('navigate',session=sid,url=origin+'/scroll-preview.html');page=tool('scroll',session=sid,x=0,y=280);ref=next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')=='port');tool('scroll',session=sid,ref=ref,x=0,y=100);meta,_=capture_png(tool,sid);tool('click_at',session=sid,frame=meta['frame'],x=400,y=100)
 if tool('evaluate',session=sid,source='document.getElementById("status").textContent')['page']['result']!='Hello Rook':raise RuntimeError('Native scrolled point action failed')
 meta,data=capture_png(tool,sid);out=R/'reports/latest/scroll-preview.png';out.parent.mkdir(exist_ok=True,parents=True);out.write_bytes(data);tool('session_close',session=sid);print('Hello Rook')
finally:client.close();server.shutdown();server.server_close();thread.join()
