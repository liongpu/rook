#!/usr/bin/env python3
"""Owned form/radio/select collection contracts against fresh Chrome contexts."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json
from pathlib import Path
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
def cases():
 out=[];base='<input id=external name=ext form=f><form id=f name=main><input id=a name=g type=radio value=a checked><input id=b name=g type=radio value=b><input id=t name=text value=old><select id=s name=choice><option id=oa value=a>A</option><optgroup id=og label=Group><option id=ob value=b>B</option></optgroup></select><button id=go>Go</button></form><form id=other></form>'
 def add(name,source,want,html=base,chrome=None,note=None):
  row=dict(name=name,html=html,source=source,expected=want)
  if chrome is not None:row.update(expected_chrome=chrome,reference_note=note)
  out.append(row)
 add('interface-shape','const f=document.forms[0],s=document.getElementById("s");return [document.forms instanceof HTMLCollection,f.elements instanceof HTMLFormControlsCollection,f.elements instanceof HTMLCollection,f.elements.g instanceof RadioNodeList,f.elements.g instanceof NodeList,s.options instanceof HTMLOptionsCollection,s.options instanceof HTMLCollection,s.selectedOptions instanceof HTMLCollection,Array.isArray(f.elements),typeof s.options.forEach]',[True]*8+[False,'undefined'])
 add('same-object-views','const f=document.forms[0],s=document.getElementById("s");return [document.forms===document.forms,f.elements===f.elements,f.elements.g===f.elements.namedItem("g"),f.elements.g===f.elements.g,s.options===s.options,s.selectedOptions===s.selectedOptions]',[True]*6)
 add('document-forms-live','const v=document.forms;const f=document.createElement("form");f.id="new";document.body.append(f);document.getElementById("other").remove();return [v.length,Array.from(v).map(x=>x.id),v.namedItem("new")===f,v.main.id]',[2,['f','new'],True,'f'])
 add('controls-order-and-ownership','const f=document.forms[0],v=f.elements;document.getElementById("external").setAttribute("form","other");document.getElementById("t").setAttribute("form","other");return [v.length,Array.from(v).map(x=>x.id),v.namedItem("text"),document.forms[1].elements.length]',[4,['a','b','s','go'],None,2])
 add('controls-listed-filter','return Array.from(document.forms[0].elements).map(x=>x.localName)',['fieldset','input','output','select','textarea','button'],html='<form><fieldset></fieldset><input><input type=image><output></output><select></select><textarea></textarea><button></button><meter></meter><progress></progress></form>')
 add('controls-empty-name','const e=document.forms[0].elements;return [e.namedItem(""),e.namedItem("missing"),e.namedItem(undefined),e.namedItem(null)]',[None]*4)
 add('radio-value-native','const e=document.forms[0].elements,r=e.g;let count=0;document.getElementById("b").onchange=()=>count++;r.value="b";return [r.value,e.a.checked,e.b.checked,count]', ['b',False,True,0])
 add('radio-no-match-and-nonradio','const r=document.forms[0].elements.g;const x=document.createElement("input");x.name="g";x.value="z";document.forms[0].append(x);r.value="z";return [r.length,r.value,document.getElementById("a").checked]',[3,'a',True])
 add('radio-retained-live','const e=document.forms[0].elements,r=e.g;document.getElementById("a").remove();const one=e.namedItem("g");document.getElementById("b").remove();return [r.length,r.value,one.id,e.namedItem("g")]',[0,'','b',None])
 add('radio-first-matching-value','const r=document.forms[0].elements.g;document.getElementById("a").value="b";r.value="b";return [document.getElementById("a").checked,document.getElementById("b").checked]',[True,False])
 add('controls-name-id-dedup','const e=document.forms[0].elements;return [e.g.length,Array.from(e.g).map(x=>x.id),e.namedItem("a").id]',[2,['g','a'],'a'],html='<form><input id=g name=g><input id=a name=g></form>')
 add('collection-brand-errors','const r=[];for(const f of [()=>new HTMLFormControlsCollection(),()=>new RadioNodeList(),()=>new HTMLOptionsCollection(),()=>HTMLFormControlsCollection.prototype.namedItem.call(document.forms,"x"),()=>Object.getOwnPropertyDescriptor(RadioNodeList.prototype,"value").get.call(document.querySelectorAll("input")),()=>Object.getOwnPropertyDescriptor(HTMLOptionsCollection.prototype,"length").get.call(document.forms)])try{f();r.push("ok")}catch(e){r.push(e.name)}return r',['TypeError']*6)
 add('options-iteration-and-names','const s=document.getElementById("s"),v=s.options;return [Array.from(v).map(x=>x.id),v.namedItem("ob").index,s.item(1)===v[1],s.namedItem("ob")===v[1],s[0]===v[0],s.ob===undefined,Object.keys(v)]',[['oa','ob'],1,True,True,True,True,['0','1','oa','ob']])
 add('selected-options-live','const s=document.getElementById("s"),v=s.selectedOptions;s.selectedIndex=1;const before=v[0].id;s.selectedIndex=-1;return [before,v.length,v.item(0)]',['ob',0,None])
 add('option-constructor','const a=new Option("One"),b=new Option("Two","v",true,false);return [a.text,a.value,a.getAttribute("value"),b.defaultSelected,b.selected,b.value,Option.length,Option.prototype===HTMLOptionElement.prototype,a instanceof Option]', ['One','One',None,True,False,'v',0,True,True])
 add('option-argument-conversion','const a=new Option(undefined,undefined),b=new Option(null,null);let e;try{Option("x")}catch(x){e=x.name}return [a.text,a.getAttribute("value"),b.text,b.value,e]',['',None,'null','null','TypeError'])
 add('option-default-selected-not-dirty','const a=new Option("A");a.defaultSelected=true;const b=a.selected;a.defaultSelected=false;return [b,a.selected]',[True,False])
 add('option-text-normalization',r'const o=new Option(" \t A\n B\f C\r ");o.label="";return [o.text,o.value,o.textContent,o.label]', ['A B C','A B C',' \t A\n B\f C\r ',''])
 add('option-script-text-excluded','const o=new Option("A"),s=document.createElement("script");s.textContent="hidden";o.append(s," B");return [o.text,o.value,o.textContent]', ['A B','A B','Ahidden B'])
 add('option-index-form','const s=document.getElementById("s"),o=s.options[1];return [o.index,o.form===document.forms[0],new Option("x").index,new Option("x").form]',[1,True,0,None])
 add('options-grow','const s=document.getElementById("s");s.options.length=4;return [s.length,Array.from(s.options).map(x=>x.text),s.options[3].hasAttribute("value"),s.value]',[4,['A','B','',''],False,'a'])
 add('options-shrink','const s=document.getElementById("s"),v=s.options,old=v[1];v.selectedIndex=1;v.length=1;return [s.length,s.value,s.selectedIndex,old.isConnected,v[1]===undefined]',[1,'a',0,False,True])
 add('options-same-length-keeps-empty-selection','const s=document.getElementById("s");s.selectedIndex=-1;s.length=s.length;return [s.selectedIndex,s.value]',[-1,''])
 add('options-zero','const s=document.getElementById("s");s.options.length=0;return [s.length,s.selectedIndex,s.value,s.selectedOptions.length]',[0,-1,'',0])
 add('options-add-selected','const s=document.getElementById("s");s.add(new Option("C","c",false,true));return [s.length,s.value,s.selectedIndex,Array.from(s.selectedOptions).map(x=>x.text)]',[3,'c',2,['C']])
 add('options-add-before-index','const s=document.getElementById("s");s.options.add(new Option("X"),1);return [Array.from(s.options).map(x=>x.text),s.options[1].parentElement.id]',[['A','X','B'],'og'])
 add('options-add-before-optgroup','const s=document.getElementById("s");s.add(new Option("X"),document.getElementById("og"));return [Array.from(s.options).map(x=>x.text),s.options[1].parentElement.id]',[['A','X','B'],'s'])
 add('options-add-group','const s=document.getElementById("s"),g=document.createElement("optgroup");g.append(new Option("C","c",false,true));s.options.add(g);return [g instanceof HTMLOptGroupElement,s.length,s.value]',[True,3,'c'])
 add('options-move-between-selects','const a=document.getElementById("s"),b=document.createElement("select");document.body.append(b);b.add(a.options[0]);return [a.length,a.value,b.length,b.value,b.options[0].form]',[1,'b',1,'a',None])
 add('options-index-assignment-pad','const s=document.getElementById("s");s[4]=new Option("X","x",false,true);return [s.length,Array.from(s.options).map(x=>x.text),s.value,s[4].index]',[5,['A','B','','','X'],'x',4])
 add('options-index-replace','const s=document.getElementById("s"),old=s.options[1];s.options[1]=new Option("X","x",false,true);return [s.length,s.value,s[1].text,old.isConnected]',[2,'x','X',False])
 add('options-index-existing-move','const s=document.getElementById("s");s.options[0]=s.options[1];return [s.length,s.value,Array.from(s.options).map(x=>x.text)]',[1,'b',['B']],html='<select id=s><option value=a>A</option><option value=b>B</option></select>')
 add('options-grouped-replacement-reference-difference','const s=document.getElementById("s");let error="";try{s.options[0]=s.options[1]}catch(e){error=e.name}return [error,s.length,s.value,Array.from(s.options).map(x=>x.text)]',['',1,'b',['B']],chrome=['NotFoundError',1,'b',['B']],note='HTML indexed setter requires DOM replacement. Chrome159 throws NotFoundError after removing the old root option when its following sibling is an optgroup; Rook completes replacement. Isolated flat sibling case matches both.')
 add('options-index-null-removes','const s=document.getElementById("s");s[0]=undefined;s.options[1000000]=null;return [s.length,s.value,s[0].id]',[1,'b','ob'])
 add('options-invalid-types','const s=document.getElementById("s"),r=[];for(const f of [()=>s.add(),()=>s.options.remove(),()=>s.add(document.createElement("div")),()=>s.options[0]={},()=>s.add(new Option("X"),document.body)])try{f();r.push("ok")}catch(e){r.push(e.name)}return [r,s.length]',[['TypeError','TypeError','TypeError','TypeError','NotFoundError'],2])
 add('options-missing-remove-vs-select-remove','const s=document.getElementById("s");s.options.remove(undefined);const a=s.length;s.remove();return [a,s.isConnected]',[1,False])
 add('options-invalid-index-no-op','const s=document.getElementById("s");s.remove(-1);s.remove(999);s.options.remove(-1);return [s.length,s.value]',[2,'a'])
 add('options-unsigned-conversion','const s=document.getElementById("s");s.options.length=4294967297;return [s.length,s.value]',[1,'a'])
 add('options-empty-selection-reset-after-add','const s=document.getElementById("s");s.selectedIndex=-1;s.add(new Option("X"));return [s.selectedIndex,s.value]',[0,'a'])
 add('select-mirror-bypasses-public-options','const s=document.getElementById("s");Object.defineProperty(s,"options",{value:["forged"]});s[1]=new Option("X","x");return [s[1].text,s.length,s.item(1).value]', ['X',2,'x'])
 add('select-proxy-event-brand','const s=document.getElementById("s");let n=0;s.addEventListener("own",e=>{if(e.target===s)n++});s.dispatchEvent(new Event("own"));return [n,s instanceof Node,s instanceof EventTarget]',[1,True,True])
 note='Proxy facade rejects explicitly nonconfigurable indexed definitions to preserve proxy invariants; Chrome native legacy-platform interceptor accepts the value and ignores descriptor flags. Full WebIDL internal methods remain open.'
 add('options-define-nonconfigurable','const s=document.getElementById("s");const ok=Reflect.defineProperty(s.options,"2",{value:new Option("X"),configurable:false});return [ok,s.options[2]?.text??null]',[False,None],chrome=[True,'X'],note=note)
 return out

def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/form-collections-correctness.json');corpus=cases();rows=[];chrome=ChromePipe();client=McpClient([str(binary),'mcp']);ctx=None
 paths=[Path(__file__),R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 try:
  client.initialize();sid=tool('session_create')['session']
  for case in corpus:
   tool('load',session=sid,html=case['html']);session,ctx=chrome.create(case['html']);source='JSON.stringify((()=>{'+case['source']+'})())'
   try:a=json.loads(tool('evaluate',session=sid,source=source)['page']['result'])
   except Exception as e:a={'exception':str(e)}
   try:b=json.loads(chrome.evaluate(session,source))
   except Exception as e:b={'exception':str(e)}
   expected_chrome=case.get('expected_chrome',case['expected']);row=dict(name=case['name'],native=a,chrome=b,expected=case['expected'],expected_chrome=expected_chrome,reference_note=case.get('reference_note'),shared_expectation=case['expected']==expected_chrome,correct=a==case['expected'] and b==expected_chrome);rows.append(row);print(json.dumps(row),flush=True);chrome.call('Target.disposeBrowserContext',dict(browserContextId=ctx));ctx=None
  tool('session_close',session=sid)
 finally:
  client.close()
  if ctx:chrome.call('Target.disposeBrowserContext',dict(browserContextId=ctx))
  chrome.close()
 assert pins()==before;output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned document.forms/form.elements/RadioNodeList/select options/selectedOptions/index mirror and specialized mutation contracts against isolated Chrome. Two declared differences: nonconfigurable indexed descriptor and grouped DOM replacement exception. Not full legacy form named properties/past names, arbitrary DOM selectedness, all WebIDL/WPT or browser parity.',input_sha256=before,inputs_unchanged=True,chrome=chrome.version,chrome_returncode=chrome.proc.returncode,corpus=corpus,results=rows),indent=2)+'\n');assert all(r['correct'] for r in rows) and chrome.proc.returncode==0
if __name__=='__main__':main()
