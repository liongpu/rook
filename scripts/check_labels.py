#!/usr/bin/env python3
"""Native label associations/defaults against fresh isolated Chrome DOM actions."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json
from pathlib import Path
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
def cases():
 out=[]
 def add(name,html,expected,action='',view='[document.getElementById("l").control?.id??null,document.getElementById("l").form?.id??null]'):
  out.append(dict(name=name,html=html,action=action,view=view,expected=expected))
 for name,html,want in [
  ('explicit','<label id=l for=x>Label</label><form id=f><input id=x></form>',['x','f']),
  ('implicit','<form id=f><label id=l><span>Label</span><input id=x></label></form>',['x','f']),
  ('missing','<label id=l for=missing><input id=x></label>',[None,None]),
  ('empty','<label id=l for=""><input id=x></label>',[None,None]),
  ('first-duplicate-blocks','<label id=l for=x></label><div id=x></div><input id=x>',[None,None]),
  ('hidden-not-labelable','<label id=l><input type=hidden><input id=x></label>',['x',None]),
  ('for-over-descendant','<label id=l for=y><input id=x></label><input id=y>',['y',None]),
  ('external-form-owner','<form id=f></form><label id=l><input id=x form=f></label>',['x','f']),
  ('disabled-still-associated','<label id=l for=x></label><input id=x disabled>',['x',None])]:add(name,html,want)
 for tag in ['button','meter','output','progress','select','textarea']:
  add('labelable-'+tag,'<label id=l><'+tag+' id=x></'+tag+'></label>',['x',None])
 base='<label id=l for=x>Label</label><input id=x><input id=y>'
 for name,action,want in [('retarget','document.getElementById("l").htmlFor="y"',['y',None]),('type-hidden','document.getElementById("x").type="hidden"',[None,None]),('ID-mutation','document.getElementById("x").id="old"',[None,None])]:add(name,base,want,action)
 add('interface',base,[True,'[object HTMLLabelElement]','x'],'','[document.getElementById("l") instanceof HTMLLabelElement,Object.prototype.toString.call(document.getElementById("l")),document.getElementById("l").htmlFor]')
 add('illegal-receiver',base,'TypeError','','(()=>{try{Object.getOwnPropertyDescriptor(HTMLLabelElement.prototype,"control").get.call(document.body)}catch(e){return e.name}})()')
 view='[document.activeElement.id,document.getElementById("x").checked,globalThis.trace]'
 setup='globalThis.trace=[];for(const t of ["click","focus","input","change"])document.addEventListener(t,e=>trace.push([e.type,e.target.id]),true);'
 trace=[['click','l'],['focus','x'],['click','x'],['input','x'],['change','x']]
 def activate(name,html,expected,prepare='',target='l'):
  add(name,html,expected,setup+prepare+'document.getElementById('+json.dumps(target)+').click()',view)
 checkbox='<label id=l for=x>Label</label><input id=x type=checkbox>'
 activate('checkbox-label-click',checkbox,['x',True,trace])
 activate('nested-text-click','<label id=l>Label<input id=x type=checkbox><span id=s>text</span></label>',['x',True,[['click','s'],*trace[1:]]],target='s')
 activate('label-cancelled',checkbox,['',False,[['click','l']]],'document.getElementById("l").onclick=e=>e.preventDefault();')
 activate('control-cancelled',checkbox,['x',False,[['click','l'],['focus','x'],['click','x']]],'document.getElementById("x").onclick=e=>e.preventDefault();')
 activate('label-stop-propagation',checkbox,['x',True,trace],'document.getElementById("l").onclick=e=>e.stopPropagation();')
 activate('direct-control-no-double-activation','<label id=l><input id=x type=checkbox></label>',['',True,[['click','x'],['input','x'],['change','x']]],target='x')
 activate('interactive-button-does-not-forward','<label id=l for=x><button id=b type=button><span id=s>Go</span></button></label><input id=x type=checkbox>',['',False,[['click','s']]],target='s')
 activate('anchor-without-href-forwards','<label id=l for=x><a id=s>Text</a></label><input id=x type=checkbox>',['x',True,[['click','s'],*trace[1:]]],target='s')
 activate('disabled-control-no-forward',checkbox.replace('type=checkbox','type=checkbox disabled'),['',False,[['click','l']]])
 activate('handler-disables-control',checkbox,['',False,[['click','l']]],'document.getElementById("l").onclick=()=>document.getElementById("x").disabled=true;')
 activate('handler-hides-type',checkbox,['',False,[['click','l']]],'document.getElementById("l").onclick=()=>document.getElementById("x").type="hidden";')
 activate('reentrant-label-click',checkbox,['x',True,trace],'document.getElementById("x").onclick=()=>document.getElementById("l").click();')
 add('handler-retargets-control',checkbox+'<input id=y type=checkbox>', ['y',False,True], 'document.getElementById("l").onclick=()=>document.getElementById("l").htmlFor="y";document.getElementById("l").click()', '[document.activeElement.id,document.getElementById("x").checked,document.getElementById("y").checked]')
 return out

def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/labels-correctness.json');corpus=cases();rows=[];client=McpClient([str(binary),'mcp']);c=ChromePipe();ctx=None
 paths=[Path(__file__),R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 try:
  client.initialize();sid=tool('session_create')['session']
  for case in corpus:
   tool('load',session=sid,html=case['html']);s,ctx=c.create(case['html'])
   if case['action']:tool('evaluate',session=sid,source=case['action']);c.evaluate(s,case['action'])
   a=json.loads(tool('evaluate',session=sid,source='JSON.stringify('+case['view']+')')['page']['result']);b=c.evaluate(s,case['view']);row=dict(name=case['name'],native=a,chrome=b,expected=case['expected'],correct=a==b==case['expected']);rows.append(row);print(json.dumps(row),flush=True);c.call('Target.disposeBrowserContext',dict(browserContextId=ctx));ctx=None
  tool('session_close',session=sid)
 finally:
  client.close()
  if ctx:c.call('Target.disposeBrowserContext',dict(browserContextId=ctx))
  c.close()
 assert pins()==before;output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned native HTMLLabelElement current control/form/htmlFor and cancellable semantic click defaults against fresh isolated Chrome. No full label NodeList/accessibility/shadow/custom-elements/trusted pointer/platform claim; actual AI point transport is a separate authority gate.',input_sha256=before,inputs_unchanged=True,chrome=c.version,chrome_returncode=c.proc.returncode,corpus=corpus,results=rows),indent=2)+'\n');assert all(r['correct'] for r in rows) and c.proc.returncode==0
if __name__=='__main__':main()
