"""AI opens a legacy-encoded HTTP form and submits exact legacy/NCR bytes."""
import sys
sys.dont_write_bytecode=True
import json,threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
from mcp_client import McpClient
hits=[]
class Handler(BaseHTTPRequestHandler):
    def log_message(self,*args):pass
    def reply(self,body,charset):
        self.send_response(200);self.send_header('Content-Type','text/html;charset='+charset);self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    def do_GET(self):
        self.reply(b'<!doctype html><form action=/receipt method=post><label>Nom: caf\xe9<input id=name name=name></label><input type=hidden name=_charset_><button id=go>Send</button></form>','windows-1252')
    def do_POST(self):
        length=int(self.headers.get('Content-Length','0'))
        if length>1024:self.send_error(413);return
        hits.append(self.rfile.read(length));self.reply(b'<!doctype html><p id=done>Hello Rook</p>','utf-8')
server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(Path(sys.argv[1] if len(sys.argv)>1 else 'artifacts/rook').resolve()),'mcp','--allow-loopback-origin',origin])
def tool(name,**kw):return json.loads(client.tool('rook_'+name,kw))
def ref(page,id):return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
def require(ok,message):
    if not ok:raise RuntimeError(message)
try:
    client.initialize();sid=tool('session_create')['session'];page=tool('navigate',session=sid,url=origin+'/')
    require(tool('evaluate',session=sid,source='document.characterSet')['page']['result']=='windows-1252','Legacy document encoding')
    page=tool('snapshot',session=sid);tool('fill',session=sid,ref=ref(page,'name'),value='Rook é 😀');page=tool('snapshot',session=sid);tool('click',session=sid,ref=ref(page,'go'))
    require(hits==[b'name=Rook+%E9+%26%23128512%3B&_charset_=windows-1252'],'Actual legacy POST wire bytes')
    require(json.loads(tool('extract',session=sid,selector='#done')['page']['result'])==['Hello Rook'],'Fresh UTF-8 receipt');tool('session_close',session=sid);print('Hello Rook')
finally:client.close();server.shutdown();server.server_close();thread.join()
