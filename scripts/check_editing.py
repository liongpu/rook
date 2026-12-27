#!/usr/bin/env python3
"""Native MCP editing compared with actual Chrome CDP keyboard default actions."""
import datetime
import hashlib
import json
from pathlib import Path
import sys
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient,McpToolError

ROOT=Path(__file__).resolve().parents[1]
BASE='''<input id=x><input id=other><script>
globalThis.trace=[];
const x=document.getElementById('x');
for(const type of ['keydown','beforeinput','input','keyup'])x.addEventListener(type,e=>trace.push(type==='keydown'||type==='keyup'?[type,e.key]:[type,e.inputType,e.data]));
</script>'''
VIEW='JSON.stringify({units:Array.from({length:x.value.length},(_,i)=>x.value.charCodeAt(i)),selection:[x.selectionStart,x.selectionEnd],focus:document.activeElement.id,trace})'
def units(text):return list(int.from_bytes(text.encode('utf-16-le')[at:at+2],'little') for at in range(0,len(text.encode('utf-16-le')),2))


def cases():
    out=[]
    def add(name,value,keys,expected,selection,extra='',trace=None,textarea=False):
        prepare='x.value='+json.dumps(value)+';x.focus();trace.length=0;'+extra
        out.append({'name':name,'html':BASE.replace('<input id=x>','<textarea id=x></textarea>') if textarea else BASE,'prepare':prepare,'keys':keys,'expected':{'units':units(expected),'selection':selection,'focus':'x','trace':trace}})
    def edit_trace(key,kind,data,changed=True):return [['keydown',key],['beforeinput',kind,data]]+([['input',kind,data]] if changed else [])+[['keyup',key]]
    add('printable-ascii-insert','abc',['Z'],'abcZ',[4,4],trace=edit_trace('Z','insertText','Z'))
    add('supplementary-scalar-insert','a',['😀'],'a😀',[3,3],trace=edit_trace('😀','insertText','😀'))
    add('selection-replaced','abc',['Z'],'aZc',[2,2],extra='x.setSelectionRange(1,2);',trace=edit_trace('Z','insertText','Z'))
    for text,expected in [('a😀','a'),('e\u0301','e'),('a\u0301\u0308','a\u0301'),('👩‍💻',''),('👍🏽',''),('🇻🇳',''),('🇻🇳🇺','🇻🇳'),('1️⃣',''),('✈️',''),('क्ष','क्'),('한','하'),('A🏽','A'),('a️',''),('e\u0301️','e\u0301')]:
        add('backspace-'+text,text,['Backspace'],expected,[len(units(expected))]*2,trace=edit_trace('Backspace','deleteContentBackward',None))
    for text in ['e\u0301','👩‍💻','👍🏽','क्ष','한']:
        add('forward-delete-'+text,text,['Delete'],'',[0,0],extra='x.setSelectionRange(0,0);',trace=edit_trace('Delete','deleteContentForward',None))
    add('backspace-at-start-no-input','abc',['Backspace'],'abc',[0,0],extra='x.setSelectionRange(0,0);',trace=edit_trace('Backspace','deleteContentBackward',None,False))
    add('delete-at-end-no-input','abc',['Delete'],'abc',[3,3],trace=edit_trace('Delete','deleteContentForward',None,False))
    add('cancel-keydown','abc',['Z'],'abc',[3,3],extra='x.onkeydown=e=>e.preventDefault();',trace=[['keydown','Z'],['keyup','Z']])
    add('cancel-beforeinput','abc',['Z'],'abc',[3,3],extra='x.onbeforeinput=e=>e.preventDefault();',trace=edit_trace('Z','insertText','Z',False))
    add('beforeinput-changes-selection','abc',['Z'],'Zbc',[1,1],extra='x.onbeforeinput=()=>x.setSelectionRange(0,1);',trace=edit_trace('Z','insertText','Z'))
    add('beforeinput-changes-value','abc',['Z'],'zzZ',[3,3],extra='x.onbeforeinput=()=>x.value="zz";',trace=edit_trace('Z','insertText','Z'))
    add('readonly-keyboard-no-edit','abc',['Z'],'abc',[3,3],extra='x.readOnly=true;',trace=edit_trace('Z','insertText','Z',False))
    add('maxlength-blocks-supplementary','ab',['😀'],'ab',[2,2],extra='x.setAttribute("maxlength","3");',trace=edit_trace('😀','insertText','😀',False))
    add('textarea-enter','ab',['Enter'],'ab\n',[3,3],textarea=True,trace=edit_trace('Enter','insertLineBreak',None))
    add('left-across-grapheme','ae\u0301',['ArrowLeft'],'ae\u0301',[1,1],trace=[['keydown','ArrowLeft'],['keyup','ArrowLeft']])
    add('right-across-emoji','👩‍💻Z',['ArrowRight'],'👩‍💻Z',[5,5],extra='x.setSelectionRange(0,0);',trace=[['keydown','ArrowRight'],['keyup','ArrowRight']])
    for typed in [True,False]:
        key_trace=edit_trace('X','insertText','X') if typed else []
        add('change-on-blur' if typed else 'script-value-no-change-on-blur','abc',['X'] if typed else [],'abcX' if typed else 'script',[4,4] if typed else [6,6],extra='x.onchange=()=>trace.push(["change",document.activeElement.id]);x.onblur=()=>trace.push(["blur",document.activeElement.id]);'+('' if typed else 'x.value="script";'),trace=key_trace+([['change','']] if typed else [])+[['blur','']])
        out[-1]['post']='document.getElementById("other").focus()';out[-1]['expected']['focus']='other'
    return out


def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve()
    def inputs():
        files=[Path(__file__),ROOT/'scripts/chrome_pipe.py',ROOT/'scripts/mcp_client.py']
        chrome=[CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')]
        return {'harness_sha256':{str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest() for p in files},'executables_sha256':{n:hashlib.sha256((binary.parent/n).read_bytes()).hexdigest() for n in ['rook','rook-worker']},'chrome_code_sha256':{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in chrome}}
    before=inputs();rows=[];corpus=cases();client=McpClient([str(binary),'mcp']);chrome=None
    def tool(method,**params):return json.loads(client.tool('rook_'+method,params))
    def ref(page):return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')=='x')
    try:
        client.initialize();session=tool('session_create')['session'];chrome=ChromePipe()
        for case in corpus:
            page=tool('load',session=session,html=case['html'])
            page=tool('evaluate',session=session,source=case['prepare'])
            for key in case['keys']:page=tool('press_key',session=session,ref=ref(page),key=key)
            if case.get('post'):tool('evaluate',session=session,source=case['post'])
            actual=json.loads(tool('evaluate',session=session,source=VIEW)['page']['result'])
            rows.append({'engine':'rook','name':case['name'],'expected':case['expected'],'actual':actual,'correct':actual==case['expected']})
            s,context=chrome.create(case['html'])
            try:
                chrome.evaluate(s,case['prepare'])
                for key in case['keys']:chrome.press(s,key)
                if case.get('post'):chrome.evaluate(s,case['post'])
                actual=json.loads(chrome.evaluate(s,VIEW))
                rows.append({'engine':'chrome','name':case['name'],'expected':case['expected'],'actual':actual,'correct':actual==case['expected']})
            finally:chrome.call('Target.disposeBrowserContext',{'browserContextId':context})
            for row in rows[-2:]:
                if not row['correct']:print('MISMATCH',row['engine'],row['name'],json.dumps(row['actual'],ensure_ascii=False),flush=True)
        tool('session_close',session=session);client.close()
    finally:
        if client.proc.poll() is None:client.abort()
        if chrome:chrome.close()
    assert before==inputs(),'Editing oracle inputs changed'
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'owned native MCP editing vs actual Chrome CDP Input.dispatchKeyEvent defaults, fresh isolated Chrome context per case and temporary profile/normal sandbox; correctness only, not performance/WPT/physical input equivalence',
            **before,'inputs_unchanged':True,'chrome_version':chrome.version,'notes':['Rook generated events are untrusted, Chrome CDP native events trusted. Trust/keypress/modifiers/IME/native form submission/selection event timing are outside shared contract.','Rook uses current native refs; Chrome uses owned evaluator setup and actual native keyboard dispatch. No speed/CPU/RSS comparison between these transports.'],'corpus':corpus,'results':rows}
    (ROOT/'reports/latest/editing-correctness.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    print({engine:{'correct':sum(r['correct'] for r in rows if r['engine']==engine),'cases':len(corpus)} for engine in ['rook','chrome']})
    assert all(r['correct'] for r in rows),'Editing oracle mismatch'


if __name__=='__main__':main()
