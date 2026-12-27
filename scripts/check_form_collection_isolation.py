#!/usr/bin/env python3
"""Actual native form collection authority, factory branding and policy gates."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json
from pathlib import Path
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/form-collection-isolation.json');rows=[];c=McpClient([str(binary),'mcp'])
 paths=[Path(__file__),R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(c.tool('rook_'+n,kw))
 def check(n,a,b=True):
  row=dict(name=n,actual=a,expected=b,correct=a==b);rows.append(row);print(n,row['correct'],flush=True);assert row['correct'],row
 def ev(src,session=None):return tool('evaluate',session=sid if session is None else session,source=src)['page']['result']
 def load(html=None):return tool('load',session=sid,html=base if html is None else html)
 def ref(p,name):return next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')==name)
 def reject(name,src,fragment):
  try:ev(src)
  except McpToolError as e:check(name,fragment in str(e));return
  raise AssertionError('Expected rejection '+name)
 base='<form id=f><input id=a name=g type=radio value=a checked><input id=b name=g type=radio value=b><select id=s name=choice><option>A</option><option>B</option></select><button id=go>Go</button></form>'
 try:
  c.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session'];tool('load',session=other,html=base)
  for cls,expr in [('HTMLInputElement','document.createElement("input")'),('CharacterData','new Text("x")'),('Node','new DocumentFragment()'),('HTMLFormControlsCollection','document.forms[0].elements'),('HTMLOptionsCollection','document.getElementById("s").options'),('RadioNodeList','document.forms[0].elements.g')]:
   load();src='let called=0,observed="undefined";Object.setPrototypeOf('+cls+',class{constructor(token){called++;observed=typeof token;return {}}});void ('+expr+');JSON.stringify([called,observed])';check('factory-does-not-forward-private-token-'+cls,json.loads(ev(src)),[0,'undefined'])
  load();check('untrusted-node-and-collection-construction-rejected',json.loads(ev('JSON.stringify([(()=>{try{return new Node({},0).nodeType}catch(e){return e.name}})(),(()=>{try{return new HTMLCollection({})}catch(e){return e.name}})()])')),['TypeError','TypeError'])
  check('public-node-construction-and-subclass-event-brands',json.loads(ev('JSON.stringify((()=>{class T extends Text{}class C extends Comment{}class F extends DocumentFragment{}const a=new T("A"),b=new C("B"),f=new F();let n=0;f.addEventListener("x",()=>n++);f.dispatchEvent(new Event("x"));f.append(a,b);return [a instanceof T,b instanceof C,f instanceof F,n,f.childNodes.length,f.textContent]})())')),[True,True,True,1,2,'A'])
  load();ev('const e=document.forms[0].elements,r=e.g;r.value="b";document.getElementById("s").options[3]=new Option("X","x",false,true);if(Reflect.defineProperty(e,"g",{value:"forged"}))throw Error("readonly group changed");HTMLFormControlsCollection.prototype.namedItem=()=>"forged";Object.defineProperty(document.getElementById("s"),"options",{value:[]});')
  p=tool('snapshot',session=sid);nodes=p['page']['snapshot']['nodes'];check('page-overrides-cannot-retarget-native-checked-state',[(n['attributes']['id'],n['checked']) for n in nodes if n['attributes'].get('id') in ['a','b']],[('a',False),('b',True)])
  check('other-session-native-state-is-separate',ev('document.getElementById("s").value',other),'A')
  load();p=tool('snapshot',session=sid);old=ref(p,'go');ev('document.getElementById("s").options.length=0')
  try:tool('click',session=sid,ref=old);raise AssertionError('stale accepted')
  except McpToolError as e:check('native-option-edit-revokes-old-ref','stale' in str(e))
  load();check('inserted-optgroup-runs-connected-script-once',ev('const g=document.createElement("optgroup"),x=document.createElement("script");x.textContent="globalThis.optionScriptCount=(globalThis.optionScriptCount||0)+1";g.append(x);document.getElementById("s").add(g);document.getElementById("s").add(g);String(optionScriptCount)'),'1')
  load();p=tool('evaluate',session=sid,source='const g=document.createElement("optgroup"),m=document.createElement("meta"),x=document.createElement("script");m.setAttribute("http-equiv","content-security-policy");m.setAttribute("content","script-src \'none\'");x.textContent="globalThis.policyBypassed=1";g.append(m,x);document.getElementById("s").add(g);String(typeof policyBypassed)');check('inserted-optgroup-CSP-blocks-script',p['page']['result'],'undefined');check('inserted-optgroup-CSP-is-observable',any('CSP present' in w for w in p['page']['warnings']))
  for name,src,error in [('length','document.getElementById("s").length=4097','length limit'),('index','document.getElementById("s")[4294967294]=new Option("X")','index limit')]:
   load();reject('option-'+name+'-native-bound',src,error);load();check('option-'+name+'-fresh-document-recovers',ev('String(document.getElementById("s").length)'),'2')
  load();ev('globalThis.retainedRadio=document.forms[0].elements.g');load();check('reload-clears-private-collection-world',ev('typeof retainedRadio'),'undefined')
  tool('session_close',session=sid);tool('session_close',session=other)
 finally:c.close()
 assert before==pins();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual MCP native form/radio/options state, fresh sessions/reload, stale refs, independent option bounds and recovery, connected inserted script/CSP policy and constructor-superclass token nonforwarding regressions. A baseline0.35 forged DOM brand was demonstrated, not an OS sandbox/broker escape. No full WebIDL/sustained fuzz/hard CPU RSS/independent audit claim.',input_sha256=before,inputs_unchanged=True,results=rows),indent=2)+'\n');print({'checks':len(rows)})
if __name__=='__main__':main()
