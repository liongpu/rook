#!/usr/bin/env python3
"""Owned live/static DOM collection contracts against fresh isolated Chrome."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json
from pathlib import Path
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
def cases():
 out=[];base='<div id=p><b id=a></b><i id=b></i><u id=c></u></div>'
 def add(name,source,want,html=base,chrome=None,note=None):
  row=dict(name=name,html=html,source=source,expected=want)
  if chrome is not None:row.update(expected_chrome=chrome,reference_note=note)
  out.append(row)
 add('id-order-after-move','const p=document.getElementById("p"),a=p.firstChild,b=p.lastChild;a.id=b.id="dup";const first=document.getElementById("dup");p.prepend(b);const second=document.getElementById("dup");b.id="";return [first===a,second===b,document.getElementById("dup")===a,document.getElementById("")]',[True,True,True,None])
 add('id-fragment-scope','const f=document.createDocumentFragment(),p=document.getElementById("p"),a=p.firstChild;f.append(p);const before=[document.getElementById("a"),f.getElementById("a")===a];document.body.append(f);return [...before,f.getElementById("a"),document.getElementById("a")===a]',[None,True,None,True])
 add('id-shadow-template','const p=document.getElementById("p"),r=p.attachShadow({mode:"open"});r.innerHTML="<em id=z></em>";p.innerHTML="<template><i id=z></i></template>";return [r.getElementById("z").localName,p.firstChild.content.getElementById("z").localName,document.getElementById("z")]',["em","i",None])
 add('id-null-namespace','const p=document.getElementById("p"),x=document.createElementNS("urn:items","x:Thing");p.prepend(x);x.setAttributeNS("urn:items","x:id","A");const before=document.getElementById("A");x.setAttributeNS(null,"id","A");return [before,document.getElementById("A")===x,document.getElementById("a")===p.children[1]]',[None,True,True])
 add('id-conversion-before-lookup','const p=document.getElementById("p"),a=p.firstChild;return document.getElementById({toString(){a.id="new";return "new"}})===a',True)
 add('NodeList-shape','const n=document.getElementById("p").childNodes;return [Array.isArray(n),n instanceof NodeList,Object.prototype.toString.call(n),typeof n.at,typeof n.map,typeof n.item,typeof n.forEach]',[False,True,'[object NodeList]','undefined','undefined','function','function'])
 add('same-object','const p=document.getElementById("p");return [p.childNodes===p.childNodes,p.children===p.children,document.querySelectorAll("b")!==document.querySelectorAll("b")]',[True,True,True])
 add('live-append','const p=document.getElementById("p"),n=p.childNodes,h=p.children;const t=document.createTextNode("T");p.append(t);const x=document.createElement("em");x.id="d";p.append(x);return [n.length,h.length,n[3].nodeName,h[3].id]',[5,4,'#text','d'])
 add('live-remove','const p=document.getElementById("p"),n=p.childNodes,h=p.children;p.firstChild.remove();return [n.length,h.length,n[0].id,h.item(1).id]',[2,2,'b','c'])
 add('replace-children','const p=document.getElementById("p"),n=p.childNodes,h=p.children;p.replaceChildren("text");return [n.length,n[0].nodeType,h.length,n[1]===undefined,n.item(1)]',[1,3,0,True,None])
 add('static-query-keeps-detached','const p=document.getElementById("p"),n=p.querySelectorAll("*");p.firstChild.remove();p.innerHTML="<em id=d></em>";return [n.length,Array.from(n).map(x=>x.id),Array.from(n).map(x=>x.isConnected),p.querySelectorAll("*").length]',[3,['a','b','c'],[False,False,False],1])
 add('iteration-surface','const n=document.getElementById("p").childNodes;return [Array.from(n.keys()),Array.from(n.entries()).map(x=>[x[0],x[1].id]),Array.from(n.values()).map(x=>x.id),Object.prototype.toString.call(n.values()),NodeList.prototype.forEach===Array.prototype.forEach,NodeList.prototype.values===Array.prototype.values]',[[0,1,2],[[0,'a'],[1,'b'],[2,'c']],['a','b','c'],'[object Array Iterator]',True,True])
 add('forEach-live-removal','const p=document.getElementById("p"),n=p.childNodes,r=[];n.forEach((x,i,c)=>{r.push([x.id,i,c===n]);if(i===0)p.lastChild.remove()});return r',[['a',0,True],['b',1,True]])
 add('iterator-sees-append','const p=document.getElementById("p"),it=p.childNodes.values();const a=it.next().value.id;const e=document.createElement("s");e.id="d";p.append(e);return [a,Array.from(it).map(x=>x.id)]',['a',['b','c','d']])
 add('generic-iterable-methods','const r=[];NodeList.prototype.forEach.call({0:42,length:1},v=>r.push(v));return [r,Array.from(NodeList.prototype.values.call({0:42,length:1}))]',[[42],[42]])
 add('item-conversion','const n=document.getElementById("p").childNodes;return [n.item(undefined).id,n.item(null).id,n.item(4294967296).id,n.item(-1),n.item(1.9).id,n["01"]===undefined,n["-1"]===undefined]',['a','a','a',None,'b',True,True])
 add('item-conversion-mutation','const p=document.getElementById("p"),n=p.childNodes;return n.item({valueOf(){p.firstChild.remove();return 0}}).id','b')
 add('argument-and-brand-errors','const n=document.getElementById("p").childNodes,r=[];for(const f of [()=>n.item(),()=>n.item(Symbol()),()=>NodeList.prototype.item.call({}),()=>Object.getOwnPropertyDescriptor(NodeList.prototype,"length").get.call({}),()=>new NodeList(),()=>new HTMLCollection()])try{f();r.push("ok")}catch(e){r.push(e.name)}return r',['TypeError']*6)
 add('readonly-strict','const n=document.getElementById("p").childNodes;let e;try{(()=>{"use strict";n[0]=42})()}catch(x){e=x.name}return [e,n[0].id,delete n[0]]',['TypeError','a',False])
 note='JavaScript Proxy view preserves readonly values/strict errors; Chrome159 native interceptors report true for Reflect writes/definitions that do not modify indexed/named values. Full legacy-platform internal methods remain open.'
 for name,expr in [('reflect-set','Reflect.set(n,"0",42)'),('reflect-define','Reflect.defineProperty(n,"0",{value:42})')]:add(name,'const n=document.getElementById("p").childNodes;return ['+expr+',n[0].id]',[False,'a'],chrome=[True,'a'],note=note)
 add('expando','const n=document.getElementById("p").childNodes;n.extra=42;n["01"]=7;return [n.extra,n["01"],Object.keys(n)]',[42,7,['0','1','2','extra','01']])
 add('prevent-extensions','const n=document.getElementById("p").childNodes;let e;try{Object.freeze(n)}catch(x){e=x.name}return [Reflect.preventExtensions(n),Object.isExtensible(n),e]',[False,True,'TypeError'])
 add('childNodes-includes-text-comments','const n=document.getElementById("p").childNodes;return [Array.from(n).map(x=>x.nodeType),document.getElementById("p").children.length]',[[3,8,1],1],html='<div id=p>T<!--C--><b></b></div>')
 add('ParentNode-applicability','const t=document.createTextNode("T"),f=document.createDocumentFragment();const n=f.childNodes,h=f.children;f.append("T",document.createElement("b"));return [typeof t.children,typeof t.querySelectorAll,n.length,h.length,f.firstElementChild.localName,f.lastElementChild.localName]', ['undefined','undefined',2,1,'b','b'])
 add('ParentNode-brand','const t=document.createTextNode("T"),r=[];for(const f of [()=>Element.prototype.querySelectorAll.call(t,"*"),()=>Object.getOwnPropertyDescriptor(Element.prototype,"children").get.call(t),()=>document.querySelectorAll(),()=>document.querySelector()])try{f();r.push("ok")}catch(e){r.push(e.name)}return r',['TypeError']*4)
 add('native-siblings-ignore-public-childNodes','const p=document.getElementById("p"),b=p.children[1];Object.defineProperty(p,"childNodes",{value:[]});return [b.previousSibling.id,b.nextSibling.id,p.firstChild.id,p.lastChild.id]',['a','c','a','c'])
 names='<div id=p><i id=x name=n></i><b id=item></b><u id="-1"></u><i id="01"></i></div>'
 add('HTMLCollection-shape','const h=document.getElementById("p").children;return [Array.isArray(h),h instanceof HTMLCollection,Object.prototype.toString.call(h),typeof h.values,typeof h.forEach,Array.from(h).map(x=>x.id)]',[False,True,'[object HTMLCollection]','undefined','undefined',['x','item','-1','01']],html=names)
 add('HTMLCollection-names','const h=document.getElementById("p").children;return [h.x.id,h.n.id,h["-1"].id,h["01"].id,typeof h.item,h.namedItem("item").id,h.namedItem("")]', ['x','x','-1','01','function','item',None],html=names)
 add('HTMLCollection-own-keys','const h=document.getElementById("p").children;return [Object.keys(h),Reflect.ownKeys(h),Object.getOwnPropertyDescriptor(h,"x").enumerable,Object.getOwnPropertyDescriptor(h,"item")===undefined]',[['0','1','2','3'],['0','1','2','3','x','n','item','-1','01'],False,True],html=names)
 add('named-lookup-order','const h=document.getElementById("p").children;return [h.namedItem("dup").localName,h.dup.localName]', ['b','b'],html='<div id=p><b name=dup></b><i id=dup></i></div>',chrome=['i','i'],note='DOM namedItem specifies first matching ID or HTML name in tree order; Chrome159 prioritizes the later ID match. Rook follows the DOM algorithm.')
 add('names-live-mutation','const p=document.getElementById("p"),h=p.children;p.firstChild.id="z";p.firstChild.setAttribute("name","m");return [h.x===undefined,h.n===undefined,h.z.id,h.m.id]',[True,True,'z','z'],html=names)
 add('named-argument-conversion','const p=document.getElementById("p"),h=p.children;return h.namedItem({toString(){p.firstChild.id="z";return "z"}}).id','z',html=names)
 add('named-readonly-strict','const h=document.getElementById("p").children;let e;try{(()=>{"use strict";h.x=42})()}catch(x){e=x.name}return [e,h.x.id,delete h.x]',['TypeError','x',False],html=names)
 add('named-reflect','const h=document.getElementById("p").children;return [Reflect.set(h,"x",42),Reflect.defineProperty(h,"x",{value:42}),h.x.id]',[False,False,'x'],html=names,chrome=[True,True,'x'],note=note)
 add('null-prototype','const h=document.getElementById("p").children;Object.setPrototypeOf(h,null);return [h[0].id,h.x.id]',['x','x'],html=names)
 add('expando-precedes-new-name','const p=document.getElementById("p"),h=p.children;Object.defineProperty(h,"z",{value:42});p.firstChild.id="z";return [h.z,HTMLCollection.prototype.namedItem.call(h,"z").localName,Reflect.ownKeys(h).filter(x=>x==="z").length]',[42,'b',1])
 add('namespace-name-rule','const h=document.getElementById("p").children;return [h.namedItem("svgid").namespaceURI,h.namedItem("foreign"),h.namedItem("htmlname").localName]',['http://www.w3.org/2000/svg',None,'b'],html='<div id=p><svg id=svgid name=foreign></svg><b name=htmlname></b></div>')
 labels='<label id=a for=x>A</label><label id=b>B<input id=x></label><label id=c for=x>C</label>'
 add('labels-order-and-interface','const x=document.getElementById("x"),n=x.labels;return [n instanceof NodeList,n===x.labels,Array.from(n).map(x=>x.id)]',[True,True,['a','b','c']],html=labels)
 add('labels-mutation','const x=document.getElementById("x"),n=x.labels;document.getElementById("a").remove();document.getElementById("c").htmlFor="other";return Array.from(n).map(x=>x.id)',['b'],html=labels)
 add('labels-reorder','const x=document.getElementById("x"),n=x.labels;document.body.insertBefore(document.getElementById("c"),document.getElementById("a"));return Array.from(n).map(x=>x.id)',['c','a','b'],html=labels)
 add('labels-hidden-revives-same-view','const x=document.getElementById("x"),n=x.labels;x.type="hidden";const hidden=[x.labels,n.length];x.type="text";return [hidden,n===x.labels,n.length]',[[None,0],True,3],html=labels)
 add('labels-first-ID-blocks','const x=document.querySelector("input");return [x.labels.length,document.querySelector("label").control]',[0,None],html='<div id=x></div><input id=x><label for=x></label>')
 add('labels-empty-for','return document.getElementById("x").labels.length',0,html='<label for=""><input id=x></label>')
 add('labels-detached-tree','const f=document.createDocumentFragment(),l=document.createElement("label"),x=document.createElement("input");l.htmlFor="x";x.id="x";f.append(l,x);return [x.labels.length,x.labels[0]===l,l.control===x]',[1,True,True],html='<div id=x></div>',chrome=[0,False,False],note='HTML label association uses the same tree including a DocumentFragment; Chrome159 does not resolve explicit for in this detached fragment. Rook preserves same-tree association.')
 for tag in ['input','textarea','button','select','meter','progress','output']:
  add('labels-built-in-'+tag,'const x=document.getElementById("x");return [x.labels.length,x.labels[0].localName]',[1,'label'],html='<label for=x>L</label><'+tag+' id=x></'+tag+'>')
 add('Array-prototype-cannot-supply-out-of-range-nodes','const p=document.getElementById("p"),n=p.childNodes,h=p.children;Array.prototype[999]=0;Array.prototype[-1]=0;const r=[n[999]===undefined,n.item(999),h[999]===undefined,h.item(999),p.firstChild.previousSibling,p.lastChild.nextSibling];delete Array.prototype[999];delete Array.prototype[-1];return r',[True,None,True,None,None,None])
 add('Array-prototype-cannot-populate-empty-views','const p=document.getElementById("p"),n=p.childNodes,h=p.children;Array.prototype[0]=0;const r=[n[0]===undefined,n.item(0),h[0]===undefined,h.item(0),p.firstChild,p.lastChild,p.firstElementChild,p.lastElementChild,p.querySelector("missing")];delete Array.prototype[0];return r',[True,None,True,None,None,None,None,None,None],html='<div id=p></div>')
 classes='<!doctype html><div class="a" id=p>text<!--x--><b class="a b c d e" id=one></b><i class="a b" id=two></i><svg><g class="a b c" id=three></g></svg></div>'
 add('class-live-reorder','const p=document.getElementById("p"),h=p.getElementsByClassName(" a  b a ");const ids=()=>Array.from(h,n=>n.id);const old=ids();p.prepend(h[1]);h[1].className="c";return [old,ids(),h.namedItem("one")]',[['one','two','three'],['two','three'],None],html=classes)
 add('class-tokens','return ["","   ","A","a","a b c d","d c b a e e","a b c d f"].map(q=>document.getElementsByClassName(q).length)',[0,0,0,4,1,1,0],html=classes)
 add('class-token-boundaries','const n=document.createElement("i");document.body.append(n);n.className="a\\tb\\fc\\u00a0d";return ["a b","c d","c\\u00a0d","ab"].map(q=>document.getElementsByClassName(q).length)',[1,0,1,0])
 add('class-excludes-shadow-and-template','const p=document.getElementById("p"),h=p.getElementsByClassName("x");p.attachShadow({mode:"open"}).innerHTML="<b class=x></b>";p.innerHTML="<template><b class=x></b></template><i class=x></i>";return [h.length,h[0].localName]',[1,'i'])
 add('tag-prefix-namespace','const p=document.getElementById("p"),x=document.createElementNS("urn:items","x:Thing");p.append(x);return [p.getElementsByTagName("x:Thing").length,p.getElementsByTagName("x:thing").length,p.getElementsByTagName("Thing").length,p.getElementsByTagNameNS("urn:items","Thing").length,p.getElementsByTagNameNS("*","Thing").length,p.getElementsByTagName("B").length]',[1,0,0,1,1,1])
 return out

def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/collections-correctness.json');corpus=cases();rows=[];c=ChromePipe();client=McpClient([str(binary),'mcp']);ctx=None
 paths=[Path(__file__),R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 try:
  client.initialize();sid=tool('session_create')['session']
  for case in corpus:
   tool('load',session=sid,html=case['html']);s,ctx=c.create(case['html']);source='JSON.stringify((()=>{'+case['source']+'})())'
   try:a=json.loads(tool('evaluate',session=sid,source=source)['page']['result'])
   except Exception as e:a={'exception':str(e)}
   try:b=json.loads(c.evaluate(s,source))
   except Exception as e:b={'exception':str(e)}
   expected_chrome=case.get('expected_chrome',case['expected']);row=dict(name=case['name'],native=a,chrome=b,expected=case['expected'],expected_chrome=expected_chrome,reference_note=case.get('reference_note'),shared_expectation=case['expected']==expected_chrome,correct=a==case['expected'] and b==expected_chrome);rows.append(row);print(json.dumps(row),flush=True);c.call('Target.disposeBrowserContext',dict(browserContextId=ctx));ctx=None
  tool('session_close',session=sid)
 finally:
  client.close()
  if ctx:c.call('Target.disposeBrowserContext',dict(browserContextId=ctx))
  c.close()
 assert pins()==before;output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned live childNodes/children/labels and static querySelectorAll NodeList/HTMLCollection contracts against isolated Chrome, including generic iterators/read-only/prototype/named/namespace/mutation behavior. Three Reflect interceptor and two standard-algorithm reference differences; not full legacy-platform WebIDL, all collections/interfaces, accessibility/shadow/custom elements or production parity.',input_sha256=before,inputs_unchanged=True,chrome=c.version,chrome_returncode=c.proc.returncode,corpus=corpus,results=rows),indent=2)+'\n');assert all(r['correct'] for r in rows) and c.proc.returncode==0
if __name__=='__main__':main()
