#!/usr/bin/env python3
"""Owned scalar form corpus: native Rook MCP and separate fresh-context Chrome."""
import argparse,datetime,hashlib,json,sys
from pathlib import Path
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook',nargs='?',type=Path,default=ROOT/'target/release/rook')
    parser.add_argument('--output',type=Path,default=ROOT/'reports/latest/forms-correctness.json')
    args=parser.parse_args()
    binary=args.rook.resolve()
    corpus=ROOT/'benchmarks/forms.json';cases=json.loads(corpus.read_text());rows=[]
    def inputs():
        paths=[corpus,Path(__file__),ROOT/'scripts/chrome_pipe.py',ROOT/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')]
        return {str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    before=inputs();client=McpClient([str(binary),'mcp']);chrome=None
    def tool(name,**params):return json.loads(client.tool('rook_'+name,params))
    try:
        client.initialize();session=tool('session_create')['session'];chrome=ChromePipe()
        for case in cases:
            if case.get('expected_by_engine') and not case.get('reference_note'):raise RuntimeError('Undeclared reference difference')
            for engine in ['rook','chrome']:
                context=None;expected=case.get('expected_by_engine',{}).get(engine,case['expected'])
                try:
                    expression='JSON.stringify((()=>{'+case['source']+'})())'
                    if engine=='rook':
                        tool('load',session=session,html=case['html']);actual=json.loads(tool('evaluate',session=session,source=expression)['page']['result'])
                    else:
                        target,context=chrome.create(case['html']);actual=json.loads(chrome.evaluate(target,expression))
                    correct=actual==expected
                except Exception as error:actual={'exception':str(error)};correct=False
                finally:
                    if context:chrome.call('Target.disposeBrowserContext',{'browserContextId':context})
                rows.append({'engine':engine,'name':case['name'],'expected':expected,'standard_expected':case['expected'],'reference_note':case.get('reference_note'),'actual':actual,'correct':correct})
                if not correct:print(engine,case['name'],json.dumps(actual,ensure_ascii=False),flush=True)
        tool('session_close',session=session)
    finally:
        client.close()
        if chrome:chrome.close()
    if before!=inputs():raise RuntimeError('Form inputs changed')
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'owned scalar form contracts, not full form/HTML/WebIDL/validity conformance, trusted events or performance','input_sha256':before,'inputs_unchanged':True,'chrome_version':chrome.version,'cases':len(cases),'results':rows}
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    print({e:sum(r['correct'] for r in rows if r['engine']==e) for e in ['rook','chrome']},flush=True)
    if not all(r['correct'] for r in rows):raise SystemExit(1)
if __name__=='__main__':main()
