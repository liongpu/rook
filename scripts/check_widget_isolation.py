#!/usr/bin/env python3
"""Owned actual widget pixels/native state/privacy/authority and bounded recovery."""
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
 def reject(n,op,expected,**kw):
  error=''
  try:tool(op,**kw)
  except Exception as e:error=str(e)
  check(n,bool(error) and expected in error,error)
 try:
  c.initialize();sid=tool('session_create')['session'];tool('load',session=sid,html='<p>Owned</p>');tool('set_viewport',session=sid,width=320,height=200)
  def load(html):return tool('load',session=sid,html='<style>body{margin:0}input{display:block;width:120px;height:32px;padding:2px;font:16px/24px "Noto Sans"}</style>'+html)
  def ev(s):return tool('evaluate',session=sid,source=s)['page']['result']
  load('<input id=x type=password value=alpha_secret>');a,png=capture_png(tool,sid);load('<input id=x type=password value=bravo_secret>');b,other=capture_png(tool,sid);check('same-length-passwords-have-identical-masked-pixels',png==other)
  p=load('<input id=x value=Before>');meta,data=capture_png(tool,sid);ev('Object.defineProperty(document.getElementById("x"),"value",{get:()=>"FORGED"});Element.prototype.getBoundingClientRect=()=>({x:999,y:999,width:999,height:999});globalThis.getComputedStyle=()=>({color:"red"});JSON.stringify=()=>"forged"');fresh,again=capture_png(tool,sid);check('widget-pixels-ignore-page-value-style-geometry-JSON-overrides',data==again)
  ev('document.getElementById("x").setAttribute("value","After")');reject('value-revision-revokes-old-frame-activation','click_at','stale PNG frame revision',session=sid,frame=fresh['frame'],x=10,y=10);fresh,updated=capture_png(tool,sid);check('native-widget-rebuild-reflects-current-DOM-value',updated!=data)
  tool('click_at',session=sid,frame=fresh['frame'],x=10,y=10);check('native-point-focuses-visible-text-entry',ev('document.activeElement.id')=='x');typed=tool('press_key',session=sid,key='Z');value=next(n['value'] for n in typed['page']['snapshot']['nodes'] if n['attributes'].get('id')=='x');check('native-current-focus-key-edits-control-state',value.replace('Z','')=='After' and len(value)==6,value);after,_=capture_png(tool,sid);check('native-edit-rebuilds-current-widget-frame',after['revision']>fresh['revision'])
  load('<input id=x type=checkbox>');a,png=capture_png(tool,sid);tool('click_at',session=sid,frame=a['frame'],x=10,y=10);b,checked=capture_png(tool,sid);check('native-checkbox-click-changes-pixels-and-current-checked-state',png!=checked and ev('String(document.getElementById("x").checked)')=='true');tool('press_key',session=sid,key=' ');check('Space-default-toggles-native-focused-checkbox',ev('String(document.getElementById("x").checked)')=='false')
  for n,html,error in [('file','<input type=file>','specialized form widget'),('listbox','<select multiple><option>A</option></select>','form listbox'),('large-text','<input value="'+('A'*4097)+'">','form widget text budget')]:
   load(html);reject(n+'-specific-rejection','render_png',error,session=sid);load('<input value=Fresh>');meta,_=capture_png(tool,sid);check(n+'-fresh-document-recovers',meta['mime']=='image/png')
  reject('passive-SVG-export-does-not-embed-widget-data','render_svg','passive SVG form widgets',session=sid);tool('session_close',session=sid)
 finally:c.close()
 assert before==pins();(R/'reports/latest/widget-isolation.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned actual native widget masking, page override/frame revision/point focus/edit/checkbox Space/explicit unsupported/quota/recovery probes. No full widget appearance/selection/caret/editing/platform/hard isolation or independent audit claim.',input_sha256=before,inputs_unchanged=True,results=rows),indent=2)+'\n');print(dict(checks=len(rows),correct=sum(r['correct'] for r in rows)))
if __name__=='__main__':main()
