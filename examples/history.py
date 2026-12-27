"""Native AI fill/click changes a same-document route, then sends a real POST."""
import sys
sys.dont_write_bytecode=True
import json,threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
R=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(R/'scripts'))
from mcp_client import McpClient
hits=[]
class Handler(BaseHTTPRequestHandler):
    def log_message(self,*_):pass
    def reply(self,data):
        self.send_response(200);self.send_header('Content-Type','text/html; charset=utf-8');self.send_header('Content-Length',str(len(data)));self.end_headers();self.wfile.write(data)
    def do_GET(self):self.reply((R/'benchmarks/fixtures/history-router.html').read_bytes())
    def do_POST(self):
        length=int(self.headers.get('Content-Length','0'))
        if length>1024:self.send_error(413);return
        hits.append((self.path,self.rfile.read(length).decode('ascii')));self.reply(b'<!doctype html><p id="done">Hello Rook</p>')
def require(ok,message):
    if not ok:raise RuntimeError(message)
server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin='http://127.0.0.1:'+str(server.server_port);client=McpClient([str(Path(sys.argv[1] if len(sys.argv)>1 else R/'artifacts/rook').resolve()),'mcp','--allow-loopback-origin',origin])
def tool(name,**params):return json.loads(client.tool('rook_'+name,params))
def ref(page,id):return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
try:
    client.initialize();sid=tool('session_create')['session'];page=tool('navigate',session=sid,url=origin+'/');generation=page['document'];page=tool('fill',session=sid,ref=ref(page,'name'),value='Rook');page=tool('click',session=sid,ref=ref(page,'next'));require(page['document']==generation,'History route replaced realm')
    result=tool('evaluate',session=sid,source='JSON.stringify([history.state.label,history.state.nested.count,location.pathname,document.getElementById("route").textContent])');require(json.loads(result['page']['result'])==['Rook',2,'/history-router/two','Rook'],'Native cloned route state and DOM')
    page=tool('snapshot',session=sid);tool('click',session=sid,ref=ref(page,'send'));require(hits==[('/history-router/save','name=Rook')],'Route-relative POST bytes');require(json.loads(tool('extract',session=sid,selector='#done')['page']['result'])==['Hello Rook'],'Native POST receipt');tool('session_close',session=sid);print('Hello Rook')
finally:client.close();server.shutdown();server.server_close();thread.join()
