#!/usr/bin/env python3
"""AI fill/click -> public Rust URL/params -> History -> real native POST."""
import sys
sys.dont_write_bytecode=True
import json,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
def main():
    hits=[]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*_):pass
        def do_GET(self):
            data=(R/'benchmarks/fixtures/url-builder.html').read_bytes();self.send_response(200);self.send_header('Content-Type','text/html; charset=utf-8');self.send_header('Content-Length',str(len(data)));self.end_headers();self.wfile.write(data)
        def do_POST(self):
            body=self.rfile.read(int(self.headers.get('Content-Length','0'))).decode();hits.append((self.path,body));data=b'<p id="out">Hello Rook</p>';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(data)));self.end_headers();self.wfile.write(data)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin='http://127.0.0.1:'+str(server.server_port);c=McpClient([str(Path(sys.argv[1]).resolve()),'mcp','--allow-loopback-origin',origin])
    def tool(name,**values):return json.loads(c.tool('rook_'+name,values))
    def ref(page,id):return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
    try:
        c.initialize();sid=tool('session_create')['session'];page=tool('navigate',session=sid,url=origin+'/url-builder.html');page=tool('fill',session=sid,ref=ref(page,'name'),value='Rook');page=tool('click',session=sid,ref=ref(page,'next'));state=tool('evaluate',session=sid,source='JSON.stringify([location.pathname,history.state.name,urlBuilderTarget.searchParams.get("from")])')['page']['result']
        if json.loads(state)!=['/url-builder/review','Rook','AI & Rust']:raise RuntimeError(state)
        page=tool('snapshot',session=sid);tool('click',session=sid,ref=ref(page,'send'))
        if hits!=[('/url-builder/save','name=Rook')]:raise RuntimeError(hits)
        text=tool('evaluate',session=sid,source='document.getElementById("out").textContent')['page']['result']
        if text!='Hello Rook':raise RuntimeError(text)
        tool('session_close',session=sid);print(text)
    finally:c.close();server.shutdown();server.server_close();thread.join(timeout=2)
if __name__=='__main__':main()
