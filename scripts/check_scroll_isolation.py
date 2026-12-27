#!/usr/bin/env python3
"""Native scroll/session/ref/frame/camera/clip/promise/event/quotas and override probes."""
import datetime,hashlib,json,sys,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
from mcp_client import McpClient
from png_capture import capture_png,decode_png
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();paths=[Path(__file__),R/'scripts/mcp_client.py',R/'scripts/png_capture.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();rows=[];hits=[];done=threading.Event()
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*a):pass
  def do_GET(self):
   hits.append(self.path);self.send_response(200);self.send_header('Content-Length','2');self.end_headers();self.wfile.write(b'OK')
   if self.path=='/done':done.set()
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 def check(name,condition,actual=None):rows.append(dict(name=name,correct=bool(condition),actual=actual));print(name,bool(condition),flush=True);assert condition,rows[-1]
 def reject(name,n,**kw):
  try:tool(n,**kw)
  except Exception as e:check(name,True,str(e));return
  raise AssertionError('expected native rejection '+name)
 base='<style>body{margin:0}button{display:block;padding:0;border:0;width:100px;height:40px;background-color:blue}#lead{height:300px}#tail{height:700px}</style><div id=lead></div><button id=go onclick="globalThis.clicked=(globalThis.clicked||0)+1">Go</button><div id=tail></div>'
 try:
  catalog=client.initialize()['tools'];schema=next(t['inputSchema'] for t in catalog if t['name']=='rook_scroll');check('strict-scroll-schema',schema['additionalProperties'] is False and set(schema['required'])=={'session','x','y'} and schema['properties']['relative']['type']=='boolean')
  sid=tool('session_create')['session'];other=tool('session_create')['session'];tool('load',session=sid,html=base);tool('set_viewport',session=sid,width=320,height=240)
  def load(html=base):return tool('load',session=sid,html=html)
  def evaluate(s):return tool('evaluate',session=sid,source=s)['page']['result']
  def ref(page,id):return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
  for name,extra in [('boolean',dict(x=True)),('string',dict(y='1')),('too-positive',dict(y=10000001)),('too-negative',dict(x=-10000001)),('relative-type',dict(relative=1)),('unknown-field',dict(path='/tmp/rook-scroll'))]:reject('reject-'+name,'scroll',**dict(session=sid,x=0,y=0,**{} )|extra)
  meta,png=capture_png(tool,sid);scrolled=tool('scroll',session=sid,x=0,y=300);info=json.loads(scrolled['page']['result']);check('native-root-scroll-metrics',info['top']==300 and info['height']>=1040,info)
  reject('same-DOM-frame-point-is-stale-after-camera-moves','click_at',session=sid,frame=meta['frame'],x=20,y=20)
  chunk=json.loads(tool('read_png',session=sid,frame=meta['frame'],offset=0,length=1)['page']['result']);check('old-frame-remains-immutable-after-scroll',chunk['data']=='iQ==' and chunk['revision']==meta['revision'])
  now,data=capture_png(tool,sid);check('scroll-does-not-manufacture-DOM-revision',now['revision']==meta['revision']);image=decode_png(data,now,reconstruct=True);at=(20*320+20)*4;check('native-camera-PNG-shows-scrolled-blue-button',list(image['rgba'][at:at+4])==[0,0,255,255]);tool('click_at',session=sid,frame=now['frame'],x=20,y=20);check('native-scrolled-point-activates-current-target',evaluate('String(clicked)')=='1')
  reject('point-focus-invalidates-pre-focus-frame','click_at',session=sid,frame=now['frame'],x=20,y=20);now,_=capture_png(tool,sid);tool('scroll',session=sid,x=0,y=300);tool('click_at',session=sid,frame=now['frame'],x=20,y=20);check('no-op-scroll-keeps-current-frame-activation',evaluate('String(clicked)')=='2')
  evaluate('scrollTo(0,0)');reject('public-scroll-invalidates-native-frame-point','click_at',session=sid,frame=now['frame'],x=20,y=20)
  load();evaluate('window.scrollTo=()=>{throw Error("forged")};Object.defineProperty(window,"scrollY",{get:()=>999999});Element.prototype.scrollTo=()=>{throw Error("forged")};Element.prototype.getBoundingClientRect=()=>({x:999,y:999,width:999,height:999});document.elementFromPoint=()=>document.body;JSON.stringify=()=>"forged"');info=json.loads(tool('scroll',session=sid,x=0,y=300)['page']['result']);check('native-AI-scroll-bypasses-page-overrides',info['top']==300);meta,_=capture_png(tool,sid);tool('click_at',session=sid,frame=meta['frame'],x=20,y=20);check('native-scrolled-pixels-and-hit-ignore-page-geometry-overrides',evaluate('String(clicked)')=='1')
  nested='<style>body{margin:0}#p{width:100px;height:40px;overflow:hidden}#lead{height:80px}button{padding:0;border:0;width:100px;height:40px;display:block;background-color:blue}</style><div id=p><div id=lead></div><button id=go onclick="globalThis.clicked=(globalThis.clicked||0)+1">Go</button></div>'
  page=load(nested);old=ref(page,'p');tool('load',session=other,html=nested);reject('foreign-session-scroll-ref','scroll',session=other,ref=old,x=0,y=80);meta,_=capture_png(tool,sid);tool('click_at',session=sid,frame=meta['frame'],x=20,y=90);check('clipped-descendant-cannot-receive-point-outside-port',evaluate('String(globalThis.clicked||0)')=='0');page=tool('snapshot',session=sid);tool('scroll',session=sid,ref=ref(page,'p'),x=0,y=80);reject('old-ref-is-invalid-after-scroll-snapshot','scroll',session=sid,ref=old,x=0,y=0);meta,_=capture_png(tool,sid);tool('click_at',session=sid,frame=meta['frame'],x=20,y=20);check('scrolled-inner-port-hit-becomes-visible',evaluate('String(clicked)')=='1')
  page=load(nested);old=ref(page,'p');load(nested);reject('navigation-generation-scroll-ref','scroll',session=sid,ref=old,x=0,y=0)
  load();
  for i in range(140):tool('scroll',session=sid,x=0,y=i+1)
  check('140-scrolls-reuse-the-original-layout-scene',evaluate('String(scrollY)')=='140')
  evaluate('document.getElementById("tail").remove();document.getElementById("lead").remove()');check('content-shrink-clamps-native-camera',evaluate('String(scrollY)')=='0')
  load();evaluate('globalThis.events=[];document.addEventListener("scroll",e=>events.push([e.target===document,e.bubbles,e.cancelable]));scrollTo(0,20);scrollTo(0,30)');check('root-events-are-native-coalesced-document-bubbling-events',evaluate('JSON.stringify(events)')=='[[true,true,false]]')
  load(nested);evaluate('globalThis.events=[];document.addEventListener("scroll",()=>events.push("bubble"));document.getElementById("p").addEventListener("scroll",e=>events.push([e.bubbles,e.cancelable]));document.getElementById("p").scrollTop=10');check('element-scroll-event-does-not-bubble',evaluate('JSON.stringify(events)')=='[[false,false]]')
  tool('load',session=sid,url=origin+'/',html=base);evaluate('(async()=>{for(let i=1;i<=8;i++)await scrollTo(0,i*10);await fetch("/done")})()');idle_done=done.wait(timeout=2);check('awaited-scrolls-progress-to-actual-HTTP-with-no-next-RPC',idle_done and hits==['/done'],hits[:])
  load();evaluate('globalThis.promiseResults=[];const a=scrollTo(0,10);Map.prototype.delete=()=>{throw Error("forged")};a.then(r=>promiseResults.push(r.interrupted))');check('private-promise-bookkeeping-ignores-Map-prototype-overrides',evaluate('JSON.stringify(promiseResults)')=='[false]')
  load();evaluate('globalThis.promiseResults=[];for(let i=1;i<=130;i++)scrollTo(0,i).then(r=>promiseResults.push(r.interrupted),e=>promiseResults.push(e.name))');value=json.loads(evaluate('JSON.stringify(promiseResults)'));check('bounded-scroll-promises-settle-and-reject-at-live-credit',len(value)==130 and value.count(False)==128 and value.count('RangeError')==2)
  load();evaluate('globalThis.smoothError="";scrollTo({top:10,behavior:"smooth"}).catch(e=>smoothError=e.name)');check('smooth-scroll-fails-explicitly-before-moving',evaluate('JSON.stringify([smoothError,scrollY])')=='["NotSupportedError",0]')
  load('<style>html{direction:rtl}body{margin:0}div{width:600px;height:1000px}</style><div></div>');reject('unimplemented-RTL-origin-is-explicit','scroll',session=sid,x=10,y=20);load();check('new-document-recovers-from-origin-rejection',json.loads(tool('scroll',session=sid,x=0,y=10)['page']['result'])['top']==10)
  tool('session_close',session=other);tool('session_close',session=sid)
 finally:client.close();server.shutdown();server.server_close();thread.join()
 assert pins()==before;(R/'reports/latest/scroll-isolation.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual native scroll/ref/session/camera/frame/read-vs-activation/clipped-hit/override/cache/events/promise/quota/recovery probes, not full scrolling/platform/security audit',input_sha256=before,inputs_unchanged=True,actual_idle_HTTP_requests=hits,results=rows),indent=2)+'\n');print(dict(checks=len(rows),correct=sum(r['correct'] for r in rows)))
if __name__=='__main__':main()
