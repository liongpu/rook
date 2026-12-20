"""AI POST requires independently decoded legacy script and imported CSS."""
import sys
sys.dont_write_bytecode=True
import base64,hashlib,json,threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
from mcp_client import McpClient
SCRIPT=b'globalThis.assetReady="\xe6";';SRI='sha256-'+base64.b64encode(hashlib.sha256(SCRIPT).digest()).decode();hits=[]
class Handler(BaseHTTPRequestHandler):
    def log_message(self,*args):pass
    def reply(self,body,mime):
        self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    def do_GET(self):
        hits.append(('GET',self.path))
        if self.path=='/check.js':self.reply(SCRIPT,'text/javascript')
        elif self.path=='/theme.css':self.reply(b'@charset "windows-1251";@import "import.css";','text/css')
        elif self.path=='/import.css':self.reply(b'#name{--asset-ready:"\xe6"}','text/css')
        else:
            body='<!doctype html><link rel=stylesheet href=/theme.css><script charset=windows-1251 src=/check.js integrity="'+SRI+'"></script><form id=f action=/receipt method=post accept-charset=UTF-8><input id=name name=name><button id=go>Send</button></form><script>document.getElementById("f").addEventListener("submit",e=>{if(assetReady!=="\\u0436"||getComputedStyle(document.getElementById("name")).getPropertyValue("--asset-ready")!==\'"\\u0436"\')e.preventDefault()});document.documentElement.setAttribute("data-assets","")</script>'
            self.reply(body.encode(),'text/html;charset=utf-8')
    def do_POST(self):
        length=int(self.headers.get('Content-Length','0'))
        if length>1024:self.send_error(413);return
        data=self.rfile.read(length);hits.append(('POST',self.path,data.decode('ascii')));self.reply(b'<!doctype html><p id=done>Hello Rook</p>','text/html;charset=utf-8')
server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(Path(sys.argv[1] if len(sys.argv)>1 else 'artifacts/rook').resolve()),'mcp','--allow-loopback-origin',origin])
def tool(name,**kw):return json.loads(client.tool('rook_'+name,kw))
def ref(page,id):return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
def require(ok,message):
    if not ok:raise RuntimeError(message)
try:
    client.initialize();sid=tool('session_create')['session'];tool('navigate',session=sid,url=origin+'/');require(tool('wait',session=sid,selector='[data-assets]',timeout_ms=2000)['condition_met'],'Assets did not complete');page=tool('snapshot',session=sid);tool('fill',session=sid,ref=ref(page,'name'),value='Rook');page=tool('snapshot',session=sid);tool('click',session=sid,ref=ref(page,'go'))
    require(hits[-1]==('POST','/receipt','name=Rook'),'Native AI POST bytes');require(all(('GET',path) in hits for path in ['/check.js','/theme.css','/import.css']),'Actual legacy asset requests');require(json.loads(tool('extract',session=sid,selector='#done')['page']['result'])==['Hello Rook'],'Receipt');tool('session_close',session=sid);print('Hello Rook')
finally:client.close();server.shutdown();server.server_close();thread.join()
