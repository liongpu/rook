#!/usr/bin/env python3
"""Owned Request/Headers/URLSearchParams/body contracts on real workers/Chrome."""
import datetime,hashlib,json,sys
from pathlib import Path
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();corpus=ROOT/'benchmarks/fetch-requests.json';cases=json.loads(corpus.read_text());rows=[]
    paths=[Path(__file__),corpus,ROOT/'scripts/chrome_pipe.py',ROOT/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')]
    def inputs():return {str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    before=inputs();client=McpClient([str(binary),'mcp']);chrome=None
    def tool(name,**params):return json.loads(client.tool('rook_'+name,params))
    try:
        client.initialize();session=tool('session_create')['session'];chrome=ChromePipe()
        for case in cases:
            for engine in ['rook','chrome']:
                context=None;expected=case.get('expected_by_engine',{}).get(engine,case['expected'])
                try:
                    expression='(async()=>{'+case['source']+'})()'
                    if engine=='rook':
                        tool('load',session=session,html='<p id=out>Waiting</p>',url='https://example.com/')
                        tool('evaluate',session=session,source='globalThis.result=undefined;'+expression+'.then(v=>{result=v;document.getElementById("out").setAttribute("data-ready","1")},e=>{result={exception:e.name,message:String(e)};document.getElementById("out").setAttribute("data-ready","1")})')
                        if not tool('wait',session=session,selector='[data-ready]',timeout_ms=1500)['condition_met']:raise RuntimeError('Request case did not settle')
                        actual=json.loads(tool('evaluate',session=session,source='JSON.stringify(result)')['page']['result'])
                    else:
                        target,context=chrome.create('<p>Reference</p>');actual=chrome.evaluate(target,expression)
                    correct=actual==expected
                except Exception as error:actual={'exception':str(error)};correct=False
                finally:
                    if context:chrome.call('Target.disposeBrowserContext',{'browserContextId':context})
                rows.append({'engine':engine,'name':case['name'],'actual':actual,'expected':expected,'correct':correct})
                if not correct:print(engine,case['name'],json.dumps(actual,ensure_ascii=False),flush=True)
        tool('session_close',session=session)
    finally:
        client.close()
        if chrome:chrome.close()
    if inputs()!=before:raise RuntimeError('Request corpus inputs changed')
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'owned Request/body/Headers/URLSearchParams contracts, not full Fetch/WebIDL/streams or performance','input_sha256':before,'inputs_unchanged':True,'chrome_version':chrome.version,'cases':len(cases),'results':rows}
    (ROOT/'reports/latest/fetch-requests-correctness.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n');print({e:sum(r['correct'] for r in rows if r['engine']==e) for e in ['rook','chrome']},flush=True)
    if not all(r['correct'] for r in rows):raise SystemExit(1)
if __name__=='__main__':main()
