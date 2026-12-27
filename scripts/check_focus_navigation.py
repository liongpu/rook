#!/usr/bin/env python3
"""Owned native keyboard defaults against actual isolated Chrome input."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,hashlib,json
from pathlib import Path
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
def cases():
 out=[]
 def add(name,html,prepare,keys,expected,view='document.activeElement.id'):out.append(dict(name=name,html=html,prepare=prepare,keys=keys,expected=expected,view=view))
 basic='<input id=a><input id=b><input id=c>'
 for name,prep,keys,want in [('initial','', ['Tab'],'a'),('forward','document.getElementById("a").focus()',['Tab'],'b'),('reverse','document.getElementById("c").focus()',[['Tab','Shift']],'b'),('end-viewport','document.getElementById("c").focus()',['Tab'],''),('start-viewport','document.getElementById("a").focus()',[['Tab','Shift']],''),('positive-order','', ['Tab','Tab'],'a')]:
  add(name,basic if name!='positive-order' else '<input id=a tabindex=2><input id=b tabindex=1><input id=c>',prep,keys,want)
 add('negative-start', '<input id=a tabindex=2><div id=x tabindex=-1></div><input id=b><input id=c tabindex=1>','document.getElementById("x").focus()',['Tab'],'b')
 for name,attrs in [('disabled','disabled'),('hidden','hidden'),('inert','inert'),('CSS-display','style="display:none"'),('CSS-visibility','style="visibility:hidden"'),('negative','tabindex=-1')]:add('skip-'+name,'<input id=a><input id=x '+attrs+'><input id=b>','document.getElementById("a").focus()',['Tab'],'b')
 add('inherited-display','<input id=a><div style="display:none"><input id=x></div><input id=b>','document.getElementById("a").focus()',['Tab'],'b')
 add('radio-forward','<input id=a type=radio name=q><input id=b type=radio name=q><input id=c>','',['Tab','Tab'],'c')
 add('radio-reverse','<input id=a type=radio name=q><input id=b type=radio name=q><input id=c>','document.getElementById("c").focus()',[['Tab','Shift']],'b')
 add('radio-checked','<input id=a type=radio name=q><input id=b type=radio name=q checked><input id=c>','',['Tab'],'b')
 add('cancelled','<input id=a><input id=b>','document.getElementById("a").focus();document.getElementById("a").onkeydown=e=>e.preventDefault()',['Tab'],'a')
 add('reentrant','<input id=a><input id=b><input id=c><input id=d>','document.getElementById("a").focus();document.getElementById("a").onkeydown=()=>document.getElementById("c").focus()',['Tab'],'d')
 add('SVG-tabindex','<input id=a><svg width=50 height=50><rect id=x tabindex=0 width=50 height=50 /></svg><input id=b>','document.getElementById("a").focus()',['Tab'],'x')
 selection='[document.getElementById("x").value,document.getElementById("x").selectionStart,document.getElementById("x").selectionEnd]'
 for name,keys,want in [('shift-right', [['ArrowRight','Shift']],['abcd',1,2]),('shift-left',[['ArrowLeft','Shift']],['abcd',0,1]),('shift-end',[['End','Shift']],['abcd',1,4]),('meta-select-all',[['a','Meta']],['abcd',0,4])]:add(name,'<input id=x value=abcd>','document.getElementById("x").focus();document.getElementById("x").setSelectionRange(1,1)',keys,want,selection)
 add('Tab-selects-text-before-focus-event','<input id=a><input id=x value=abcdef>','document.getElementById("a").focus();globalThis.seen=[];document.getElementById("x").onfocus=()=>seen=[document.getElementById("x").selectionStart,document.getElementById("x").selectionEnd]',['Tab'],[0,6],'seen')
 add('keyup-retargets-new-focus','<input id=a><input id=b>','document.getElementById("a").focus();globalThis.seen=[];for(const type of ["keydown","keyup"])document.addEventListener(type,e=>seen.push([e.type,e.target.id,e.key,e.shiftKey]))',['Tab'],[['keydown','a','Tab',False],['keyup','b','Tab',False]],'seen')
 add('modifier-flags-and-cancellation','<input id=x value=abcd>','document.getElementById("x").focus();globalThis.seen=[];document.addEventListener("keydown",e=>{seen=[e.ctrlKey,e.altKey,e.metaKey,e.shiftKey,e.getModifierState("Shift")];e.preventDefault()})',[['X','Shift','Control','Alt','Meta']],[True,True,True,True,True],'seen')
 return out
VIEW='document.activeElement.id'
def main():
 parser=argparse.ArgumentParser(description=__doc__)
 parser.add_argument('rook',nargs='?',type=Path,default=R/'target/release/rook')
 parser.add_argument('--output',type=Path,default=R/'reports/latest/focus-navigation-correctness.json')
 args=parser.parse_args()
 binary=args.rook.resolve();corpus=cases();rows=[];client=McpClient([str(binary),'mcp']);c=ChromePipe();ctx=None
 paths=[Path(__file__),R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 try:
  client.initialize();sid=tool('session_create')['session']
  for case in corpus:
   tool('load',session=sid,html=case['html']);s,ctx=c.create(case['html'])
   if case['prepare']:tool('evaluate',session=sid,source=case['prepare']);c.evaluate(s,case['prepare'])
   for item in case['keys']:
    key=item if isinstance(item,str) else item[0];mods=[] if isinstance(item,str) else item[1:];tool('press_key',session=sid,key=key,modifiers=mods);bits=sum({'Alt':1,'Control':2,'Meta':4,'Shift':8}[m] for m in mods);code='Key'+key.upper() if len(key)==1 and key.isascii() and key.isalpha() else key;vk={'Tab':9,'ArrowLeft':37,'ArrowRight':39,'Home':36,'End':35}.get(key,ord(key.upper()) if len(key)==1 and key.isascii() else 0);params=dict(key=key,code=code,windowsVirtualKeyCode=vk,modifiers=bits)
    for typ in ['keyDown','keyUp']:c.call('Input.dispatchKeyEvent',dict(type=typ,**params,**({'commands':['selectAll']} if typ=='keyDown' and 'Meta' in mods and key.lower()=='a' else {})),s)
   a=tool('evaluate',session=sid,source='JSON.stringify('+case['view']+')')['page']['result'];a=json.loads(a);b=c.evaluate(s,case['view']);row=dict(name=case['name'],native=a,chrome=b,expected=case['expected'],correct=a==b==case['expected']);rows.append(row);print(json.dumps(row),flush=True);target=c.call('Target.getTargetInfo',session=s)['targetInfo']['targetId'];c.call('Target.closeTarget',dict(targetId=target));c.call('Target.disposeBrowserContext',dict(browserContextId=ctx));ctx=None
  tool('session_close',session=sid)
 finally:
  client.close()
  if ctx:c.call('Target.disposeBrowserContext',dict(browserContextId=ctx))
  c.close()
 assert pins()==before;args.output.parent.mkdir(parents=True,exist_ok=True);args.output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned native current-focus Tab/Shift+Tab vs fresh isolated Chrome CDP defaults. Document focus, no full browser UI/frame/shadow/IME/platform/trusted gesture or performance parity.',input_sha256=before,inputs_unchanged=True,chrome=c.version,chrome_returncode=c.proc.returncode,chrome_stderr_tail=c.stderr_tail.decode(errors='replace'),notes=['Meta+A uses the macOS selectAll editing command in actual CDP keydown, as a native automation keyboard layout adapter; no page JS edits selection. Printable text/OS command translation are transport configuration, not extra page logic.'],corpus=corpus,results=rows),indent=2)+'\n');assert all(r['correct'] for r in rows) and c.proc.returncode==0
if __name__=='__main__':main()
