#!/usr/bin/env python3
"""Actual native focus/ref/modifier/override/quota probes; not a security audit."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json
from pathlib import Path
from mcp_client import McpClient
from png_capture import capture_png
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();paths=[Path(__file__),R/'scripts/mcp_client.py',R/'scripts/png_capture.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();rows=[];c=McpClient([str(binary),'mcp'])
 def tool(n,**kw):return json.loads(c.tool('rook_'+n,kw))
 def check(n,ok,actual=None):rows.append(dict(name=n,correct=bool(ok),actual=actual));print(n,bool(ok),flush=True);assert ok,rows[-1]
 def reject(n,op,expected='',**kw):
  error=''
  try:tool(op,**kw)
  except Exception as e:error=str(e)
  check(n,bool(error) and expected in error,error)
 try:
  catalog=c.initialize()['tools'];schema=next(t['inputSchema'] for t in catalog if t['name']=='rook_press_key');check('current-focus-key-schema-and-bounded-distinct-modifiers',set(schema['required'])=={'session','key'} and schema['properties']['modifiers']['maxItems']==4 and schema['properties']['modifiers']['uniqueItems'])
  sid=tool('session_create')['session'];other=tool('session_create')['session']
  def load(html='<input id=a><input id=b>'):return tool('load',session=sid,html=html)
  def ev(source):return tool('evaluate',session=sid,source=source)['page']['result']
  def ref(page,id):return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
  p=load();old=ref(p,'a');tool('press_key',session=sid,key='Tab');check('no-ref-Tab-enters-native-document-focus',ev('document.activeElement.id')=='a');reject('Tab-revokes-prior-semantic-ref','press_key','stale',session=sid,ref=old,key='Enter')
  tool('press_key',session=sid,key='Tab');tool('press_key',session=sid,key='Tab',modifiers=['Shift']);tool('press_key',session=sid,key='Tab');check('modifiers-are-not-sticky',ev('document.activeElement.id')=='b')
  tool('load',session=other,html='<input id=c>');tool('press_key',session=other,key='Tab');check('current-focus-is-session-private',ev('document.activeElement.id')=='b')
  for label,kw in [('duplicate',dict(modifiers=['Shift','Shift'])),('unknown',dict(modifiers=['Hyper'])),('number',dict(modifiers=1)),('null',dict(modifiers=None)),('string',dict(modifiers='Shift')),('boolean-key',dict(key=True))]:reject('reject-'+label,'press_key',session=sid,**(dict(key='Tab')|kw))
  load('<input id=a><input id=b><input id=hidden style="display:none">');ev('HTMLElement.prototype.focus=()=>{};document.querySelectorAll=()=>[];globalThis.getComputedStyle=()=>({display:"none"});JSON.stringify=()=>"forged";Object.defineProperty(Object.prototype,"shiftKey",{get:()=>true,configurable:true})');tool('press_key',session=sid,key='Tab');tool('press_key',session=sid,key='Tab');check('native-order-and-modifiers-ignore-page-overrides',ev('document.activeElement.id')=='b')
  p=load('<input id=x style="display:none">');reject('reference-focus-CSS-hidden-target','focus','invalid focus target',session=sid,ref=ref(p,'x'))
  load();ev('document.dispatchEvent(new KeyboardEvent("keydown",{key:"Tab",bubbles:true,cancelable:true}))');check('page-synthetic-Tab-grants-no-controller-default',ev('document.activeElement.id')=='')
  load('<style>body{margin:0}div{width:40px;height:40px;background-color:blue}</style><div id=a tabindex=0>A</div><div id=b tabindex=0>B</div>');meta,_=capture_png(tool,sid);tool('press_key',session=sid,key='Tab');reject('focus-change-revokes-old-PNG-activation','click_at','stale PNG frame revision',session=sid,frame=meta['frame'],x=10,y=10)
  load('<div tabindex=0 id=a>A</div>');error=''
  for i in range(4097):
   try:tool('press_key',session=sid,key='Tab')
   except Exception as e:error=str(e);break
  check('document-focus-credit-specific-rejection',i==4096 and 'sequential focus work budget exceeded' in error,error);load();tool('press_key',session=sid,key='Tab');check('new-document-recovers-focus-credit',ev('document.activeElement.id')=='a');tool('session_close',session=other);tool('session_close',session=sid)
 finally:c.close()
 assert pins()==before;(R/'reports/latest/focus-isolation.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned actual current-focus/native order/modifier/ref/frame/session/overrides/synthetic-event/quota/recovery probes; not full focus/platform/OS shortcuts, hard resource isolation or independent security audit',input_sha256=before,inputs_unchanged=True,results=rows),indent=2)+'\n');print(dict(checks=len(rows),correct=sum(r['correct'] for r in rows)))
if __name__=='__main__':main()
