#!/usr/bin/env python3
"""Actual AI fill/radio click/timer/live form collections and verified POST."""
import sys
sys.dont_write_bytecode=True
import json,threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
from mcp_client import McpClient
HTML='''<form id=f method=post action=/done><label for=person>Name</label><input id=person name=person><input id=a name=g type=radio value=a checked><input id=b name=g type=radio value=b><select id=s name=choice><option value=a>A</option><option value=b>B</option></select><button id=go type=button>Prepare</button></form><p id=out>Waiting</p><script>
const forms=document.forms,form=forms.namedItem('f'),controls=form.elements,radios=controls.namedItem('g'),options=controls.namedItem('choice').options,selected=controls.namedItem('choice').selectedOptions;
document.getElementById('go').onclick=()=>setTimeout(()=>{
 options.add(new Option('C','c',false,true));
 const button=document.createElement('button');button.id='added';button.type='submit';button.textContent='Send';form.append(button);
 if(forms.length!==1||controls.length!==6||radios.length!==2||radios.value!=='b'||options.length!==3||selected[0].value!=='c'||controls.namedItem('added')!==button)throw Error('Form collection contract failed');
 document.getElementById('out').textContent='Ready';document.getElementById('out').setAttribute('data-ready','');
},25);
</script>'''

def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else 'artifacts/rook').resolve();hits=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):
   hits.append(['GET',self.path]);body=HTML.encode();self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
  def do_POST(self):
   size=int(self.headers['Content-Length']);assert size<=4096;body=self.rfile.read(size).decode();hits.append(['POST',self.path,body]);reply=b'<p>Hello Rook</p>';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(reply)));self.end_headers();self.wfile.write(reply)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';c=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
 def tool(n,**kw):return json.loads(c.tool('rook_'+n,kw))
 def ref(p,name):return next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')==name)
 try:
  c.initialize();sid=tool('session_create')['session'];p=tool('navigate',session=sid,url=origin+'/');p=tool('fill',session=sid,ref=ref(p,'person'),value='Rook');p=tool('click',session=sid,ref=ref(p,'b'));tool('click',session=sid,ref=ref(p,'go'))
  ready=tool('wait',session=sid,selector='[data-ready]',timeout_ms=1000);assert ready['condition_met'];p=tool('snapshot',session=sid);p=tool('click',session=sid,ref=ref(p,'added'));assert p['page']['snapshot']['text']=='Hello Rook';assert hits==[['GET','/'],['POST','/done','person=Rook&g=b&choice=c']],hits;tool('session_close',session=sid);print('Hello Rook')
 finally:c.close();server.shutdown();server.server_close();thread.join()
if __name__=='__main__':main()
