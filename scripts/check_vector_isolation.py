#!/usr/bin/env python3
"""Owned native SVG/path/layer/ref/IO quota probes, not an independent audit."""
import datetime,hashlib,json,sys,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
from mcp_client import McpClient
from png_capture import capture_png,decode_png
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();paths=[Path(__file__),R/'scripts/mcp_client.py',R/'scripts/png_capture.py',R/'benchmarks/vector-unsupported.json',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();rows=[];requests=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*a):pass
  def do_GET(self):
   requests.append(self.path);mime='text/css';source='rect{fill:blue}'
   if self.path=='/policy.html':source='<svg width="100" height="100"><style>@import "denied.css";</style><rect width="100" height="100"/></svg>';mime='text/html'
   data=source.encode();self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(data)))
   if self.path=='/policy.html':self.send_header('Content-Security-Policy',"default-src 'none'")
   self.end_headers();self.wfile.write(data)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 def check(n,ok,actual=None):rows.append(dict(name=n,correct=bool(ok),actual=actual));print(n,bool(ok),flush=True);assert ok,rows[-1]
 def fail(n,operation,expected,**kw):
  error=''
  try:tool(operation,**kw)
  except Exception as e:error=str(e)
  check(n,bool(error) and expected in error,error)
 base='<style>body{margin:0}</style><svg width="100" height="100"><path id="x" fill="blue" fill-rule="evenodd" d="M0 0H100V100H0Z M30 30H70V70H30Z" onclick="globalThis.clicked=(globalThis.clicked||0)+1"/></svg>'
 try:
  client.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session']
  def load(html=base):return tool('load',session=sid,url=origin+'/index.html',html=html)
  def evaluate(source):return tool('evaluate',session=sid,source=source)['page']['result']
  def pixel(data,x,y):return list(decode_png(data,reconstruct=True)['rgba'][(y*160+x)*4:(y*160+x)*4+4])
  load();tool('set_viewport',session=sid,width=160,height=120);meta,data=capture_png(tool,sid);check('native-hole-pixels-are-not-filled',pixel(data,10,10)==[0,0,255,255] and pixel(data,50,50)==[255,255,255,255]);tool('click_at',session=sid,frame=meta['frame'],x=50,y=50);check('bounding-box-hole-does-not-activate-path',evaluate('String(globalThis.clicked||0)')=='0');tool('click_at',session=sid,frame=meta['frame'],x=10,y=10);check('actual-fill-hit-activates-path',evaluate('String(clicked)')=='1')
  fail('shape-frame-is-session-private','click_at','foreign',session=other,frame=meta['frame'],x=10,y=10)
  load();meta,data=capture_png(tool,sid);evaluate('Element.prototype.getBoundingClientRect=()=>({x:999,y:999,width:999,height:999});document.elementFromPoint=()=>document.body;JSON.stringify=()=>"forged";globalThis.getComputedStyle=()=>({fill:"forged"})');fresh,again=capture_png(tool,sid);check('native-path-pixels-ignore-page-geometry-CSS-JSON-overrides',data==again);tool('click_at',session=sid,frame=fresh['frame'],x=10,y=10);check('native-path-hit-ignores-page-overrides',evaluate('String(clicked)')=='1')
  load();meta,data=capture_png(tool,sid);evaluate('document.getElementById("x").setAttribute("fill","red")');fail('paint-attribute-revokes-old-frame-activation','click_at','stale PNG frame revision',session=sid,frame=meta['frame'],x=10,y=10);immutable=json.loads(tool('read_png',session=sid,frame=meta['frame'],offset=0,length=1)['page']['result']);check('old-vector-frame-is-readable-as-immutable-history',immutable['revision']==meta['revision']);fresh,changed=capture_png(tool,sid);check('fresh-native-paint-reflects-source-mutation',pixel(changed,10,10)==[255,0,0,255] and changed!=data)
  evaluate('document.getElementById("x").setAttribute("d","M80 0H100V20H80Z")');fail('path-mutation-revokes-frame-activation','click_at','stale PNG frame revision',session=sid,frame=fresh['frame'],x=10,y=10);fresh,changed=capture_png(tool,sid);tool('click_at',session=sid,frame=fresh['frame'],x=10,y=10);check('native-hit-rebuild-drops-old-shape',evaluate('String(globalThis.clicked||0)')=='0');tool('click_at',session=sid,frame=fresh['frame'],x=90,y=10);check('native-hit-rebuild-uses-new-shape',evaluate('String(clicked)')=='1')
  load('<style>body{margin:0}</style><svg width="100" height="100"><defs><rect id="q" width="100" height="100"/></defs><use id="x" href="#q" fill="blue" onclick="globalThis.target=event.target.id"/></svg>');meta,_=capture_png(tool,sid);tool('click_at',session=sid,frame=meta['frame'],x=10,y=10);check('local-use-activation-retargets-instance-owner',evaluate('target')=='x')
  for n,wrapper in [('inert','<div inert>'),('disabled-button','<button disabled style="padding:0;border:0">')]:
   load('<style>body{margin:0}</style>'+wrapper+'<svg width="100" height="100"><rect id="x" width="100" height="100" onclick="globalThis.clicked=1"/></svg></'+('div' if n=='inert' else 'button')+'>');meta,_=capture_png(tool,sid);fail(n+'-ancestor-denies-native-shape-action','click_at','disabled/detached/hidden/inert',session=sid,frame=meta['frame'],x=10,y=10);check(n+'-ancestor-has-no-action-side-effect',evaluate('String(globalThis.clicked||0)')=='0')
  start=len(requests);load('<style>body{margin:0}</style><svg width="100" height="100"><style>@import "vector.css";</style><rect width="100" height="100"/></svg>');meta,data=capture_png(tool,sid);check('SVG-style-import-uses-actual-typed-CSS-broker',requests[start:]==['/vector.css'] and pixel(data,10,10)==[0,0,255,255],requests[start:]);start=len(requests);tool('navigate',session=sid,url=origin+'/policy.html');check('broker-header-CSP-denies-SVG-CSS-import-before-network',requests[start:]==['/policy.html'],requests[start:])
  start=len(requests)
  for name,html,error in [
   ('external-use','<svg><use href="'+origin+'/forbidden.svg#q"/></svg>','external use'),
   ('external-gradient','<svg><defs><linearGradient id="g" href="'+origin+'/forbidden.svg#g"/></defs><rect width="10" height="10" fill="url(#g)"/></svg>','external gradient'),
   ('external-mask','<svg><rect width="10" height="10" mask="url('+origin+'/forbidden.svg#m)"/></svg>','non-local effect'),
   ('mask-cycle','<svg><defs><mask id="m"><rect width="10" height="10" mask="url(#m)"/></mask></defs><rect width="10" height="10" mask="url(#m)"/></svg>','effect reference cycle'),
   ('gradient-stops','<svg><defs><linearGradient id="g">'+('<stop offset="1"/>'*65)+'</linearGradient></defs><rect width="10" height="10" fill="url(#g)"/></svg>','gradient stop budget'),
   ('dash-pattern-count','<svg><path d="M0 20H40" stroke="red" stroke-dasharray="'+('1 '*65)+'"/></svg>','dash pattern length budget'),
   ('dash-expansion','<svg><path d="M0 20H40" stroke="red" stroke-dasharray=".001 .001"/></svg>','dash expansion budget'),
   ('use-cycle','<svg><defs><g id="q"><use href="#q"/></g></defs><use href="#q"/></svg>','cycle'),
   ('nested-viewport','<svg><svg><rect width="1" height="1"/></svg></svg>','nested viewport'),
   ('unsupported-text','<svg><text>Unimplemented</text></svg>','SVG element'),
   ('malformed-path','<svg><path d="M0 0 LNaN 1"/></svg>','SVG'),
   ('source-nodes','<svg>'+('<rect width="1" height="1"/>'*513)+'</svg>','source node budget'),
   ('nested-group-depth','<svg>'+('<g>'*34)+'<rect width="1" height="1"/>'+('</g>'*34)+'</svg>','expansion/depth budget'),
   ('path-source','<svg><path d="M0 0'+(' '*65536)+'"/></svg>','path source budget'),
   ('path-segments','<svg><path d="M0 0'+('L1 1'*8193)+'"/></svg>','segment budget'),
   ('stroke-width','<svg><path d="M0 0L1 1" stroke="blue" stroke-width="5000"/></svg>','stroke width'),
   ('layer-depth','<style>body{margin:0}</style>'+('<div style="opacity:.5">'*10)+'x'+('</div>'*10),'layer budget'),
  ]+[(c['name'],c['html'],c['expected_error']) for c in json.loads((R/'benchmarks/vector-unsupported.json').read_text())]:
   load(html);fail(name+'-specific-rejection','render_png',error,session=sid);load();meta,_=capture_png(tool,sid);check(name+'-fresh-document-recovers',meta['mime']=='image/png')
  check('rejected-SVG-reference-paths-grant-no-IO',len(requests)==start,requests[start:]);load();fail('passive-SVG-export-rejects-native-vector-scene','render_svg','passive SVG nested vector export',session=sid)
  tool('session_close',session=other);tool('session_close',session=sid)
 finally:client.close();server.shutdown();server.server_close();thread.join()
 assert before==pins();(R/'reports/latest/vector-isolation.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned actual native SVG fill/path/instance hit, immutable-vs-current frame, overrides, disabled/inert ancestor, typed HTTP CSS/CSP/no-IO, expansion/path/layer guards and recovery. Not full SVG/CSS/WebIDL/platform, hard RSS/CPU cap, sustained fuzz or independent security audit.',input_sha256=before,inputs_unchanged=True,actual_HTTP_requests=requests,results=rows),indent=2)+'\n');print(dict(checks=len(rows),correct=sum(r['correct'] for r in rows)))
if __name__=='__main__':main()
