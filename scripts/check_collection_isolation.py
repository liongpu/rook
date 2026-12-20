#!/usr/bin/env python3
"""Actual MCP native collection/ref/session/budget/default-action checks."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json
from pathlib import Path
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/collection-isolation.json');rows=[];c=McpClient([str(binary),'mcp'])
 paths=[Path(__file__),R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(c.tool('rook_'+n,kw))
 def check(n,a,b=True):
  row=dict(name=n,actual=a,expected=b,correct=a==b);rows.append(row);print(n,row['correct'],flush=True);assert row['correct'],row
 def evaluate(src,session=None):return tool('evaluate',session=sid if session is None else session,source=src)['page']['result']
 def ref(p,name):return next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')==name)
 def reject(name,op,fragment,**kw):
  try:tool(op,**kw)
  except McpToolError as e:check(name,fragment in str(e));return
  raise AssertionError('Expected rejection '+name)
 base='<label id=l for=x>Check</label><input id=x type=checkbox><input id=other>'
 try:
  c.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session'];p=tool('load',session=sid,html=base);tool('load',session=other,html=base)
  reject('foreign-session-collection-owner-ref','click','foreign',session=other,ref=ref(p,'l'))
  evaluate('globalThis.n=document.querySelectorAll("input");globalThis.h=document.body.children;globalThis.labels=document.getElementById("x").labels;')
  check('collection-creation-does-not-edit-native-values',evaluate('String(document.getElementById("x").checked)'),'false')
  check('indexed-writes-cannot-retarget-native-view',json.loads(evaluate('JSON.stringify([Reflect.set(n,"0",document.getElementById("other")),n[0].id,Reflect.deleteProperty(labels,"0"),labels[0].id])')),[False,'x',False,'l'])
  evaluate('Object.defineProperty(NodeList.prototype,"length",{get:()=>999});NodeList.prototype.item=()=>document.getElementById("other");Object.defineProperty(HTMLCollection.prototype,"length",{get:()=>999});HTMLCollection.prototype.namedItem=()=>document.getElementById("other");Object.defineProperty(document.getElementById("l"),"control",{get:()=>document.getElementById("other")});')
  p=tool('snapshot',session=sid);old=ref(p,'l');p=tool('click',session=sid,ref=old)
  check('collection-and-label-overrides-cannot-redirect-native-default',next(n['checked'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')=='x'))
  reject('native-default-revokes-old-ref','click','stale',session=sid,ref=old)
  check('independent-session-native-state',evaluate('String(document.getElementById("x").checked)',other),'false')
  tool('load',session=sid,html=base);check('reload-restores-native-collection-prototypes',json.loads(evaluate('JSON.stringify([document.querySelectorAll("input").length,document.getElementById("x").labels.length])')),[2,1])
  evaluate('globalThis.q=document.querySelectorAll("input");document.getElementById("x").remove()')
  check('static-view-does-not-reattach-removed-node',json.loads(evaluate('JSON.stringify([q.length,q[0].id,q[0].isConnected,document.querySelectorAll("input").length])')),[2,'x',False,1])
  # Discard each object so this probes native lifetime accounting, not retained
  # V8 heap capacity; small calls keep the watchdog independent of the bound.
  tool('load',session=sid,html='<p>Objects</p>')
  for _ in range(16):evaluate('for(let i=0;i<1024;i++)document.querySelectorAll("b");"ok"')
  reject('collection-object-lifetime-bound','evaluate','collection allocation budget exceeded',session=sid,source='document.querySelectorAll("b")')
  tool('load',session=sid,html=base);check('object-bound-fresh-document-recovers',evaluate('String(document.querySelectorAll("input").length)'),'2')
  tool('load',session=sid,html='<div>'+('<span></span>'*1024)+'</div>')
  for _ in range(64):evaluate('for(let i=0;i<16;i++)document.querySelectorAll("span");"ok"')
  reject('static-items-lifetime-bound','evaluate','collection allocation budget exceeded',session=sid,source='document.querySelectorAll("span")')
  tool('load',session=sid,html=base);check('items-bound-fresh-document-recovers',evaluate('6*7'),'42')
  tool('load',session=sid,html='<div id=p>'+('<span></span>'*1000)+'</div>')
  evaluate('globalThis.p=document.getElementById("p");globalThis.childrenView=p.children;globalThis.revisionCounter=0;')
  for _ in range(32):evaluate('for(let i=0;i<64;i++){p.setAttribute("data-v",String(++revisionCounter));if(childrenView.length!==1000)throw Error("bad length")};"ok"')
  reject('live-traversal-lifetime-bound','evaluate','collection traversal budget exceeded',session=sid,source='for(let i=0;i<64;i++){p.setAttribute("data-v",String(++revisionCounter));void childrenView.length}')
  tool('load',session=sid,html=base);check('traversal-bound-fresh-document-recovers',evaluate('6*7'),'42')
  names=''.join('<span id="'+ch*44000+'"></span>' for ch in ['a','b','c']);tool('load',session=sid,html='<div id=p>'+names+'</div>')
  check('plain-length-does-not-build-named-property-table',evaluate('String(document.getElementById("p").children.length)'),'3')
  reject('named-table-byte-bound','evaluate','collection names budget exceeded',session=sid,source='document.getElementById("p").children.namedItem("absent")')
  tool('load',session=sid,html=base);check('names-bound-fresh-document-recovers',evaluate('6*7'),'42')
  check('other-session-survives-budget-failures',evaluate('String(document.querySelectorAll("input").length)',other),'2')
  tool('session_close',session=sid);tool('session_close',session=other)
 finally:c.close()
 assert pins()==before;output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual MCP collection readonly/overridden-prototype/native-default/ref/session/static-detachment probes, independent16K object/1M static item/4M traversal/128KiB name limits and fresh-document recovery. No hard CPU/RSS peak isolation/sustained fuzz/full DOM-WebIDL or security audit claim.',input_sha256=before,inputs_unchanged=True,results=rows),indent=2)+'\n');print({'checks':len(rows),'correct':sum(r['correct'] for r in rows)})
if __name__=='__main__':main()
