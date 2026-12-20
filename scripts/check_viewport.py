#!/usr/bin/env python3
"""Actual virtual CSS viewport/media native control vs fresh-profile CDP, no render/perf claim."""
import datetime,hashlib,json,sys,time
from pathlib import Path
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();corpus=ROOT/'benchmarks/responsive-css.json';cases=json.loads(corpus.read_text());rows=[]
    paths=[Path(__file__),corpus,ROOT/'scripts/chrome_pipe.py',ROOT/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')]
    pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();client=McpClient([str(binary),'mcp']);chrome=None
    def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
    try:
        client.initialize();sid=tool('session_create')['session'];chrome=ChromePipe()
        for case in cases:
            for engine in ['rook','chrome']:
                context=None;actual=[]
                try:
                    if engine=='rook':
                        tool('load',session=sid,html='<p>Configure</p>');tool('set_viewport',session=sid,width=1280,height=720);tool('load',session=sid,html=case.get('html','<div id=x>Owned</div>'))
                    else:
                        target,context=chrome.create('<p>Configure</p>');chrome.call('Emulation.setDeviceMetricsOverride',dict(width=1280,height=720,deviceScaleFactor=1,mobile=False),target);chrome.call('Emulation.setEmulatedMedia',{'features':[{'name':'prefers-color-scheme','value':'light'},{'name':'prefers-reduced-motion','value':'no-preference'}]},target)
                        frame=chrome.call('Page.getFrameTree',session=target)['frameTree']['frame']['id'];chrome.call('Page.setDocumentContent',{'frameId':frame,'html':'<!doctype html><html><head></head><body>'+case.get('html','<div id=x>Owned</div>')+'</body></html>'},target);chrome.evaluate(target,'new Promise(r=>setTimeout(r,50))')
                    for step in case['steps']:
                        if step.get('viewport'):
                            width,height=step['viewport']
                            if engine=='rook':tool('set_viewport',session=sid,width=width,height=height)
                            else:chrome.call('Emulation.setDeviceMetricsOverride',dict(width=width,height=height,deviceScaleFactor=1,mobile=False),target);chrome.evaluate(target,'new Promise(r=>setTimeout(r,50))')
                        expression='(()=>{'+step['source']+'})()'
                        result=json.loads(tool('evaluate',session=sid,source='JSON.stringify('+expression+')')['page']['result']) if engine=='rook' else chrome.evaluate(target,expression)
                        actual.append(result)
                    expected=case.get('expected_by_engine',{}).get(engine,[s['expected'] for s in case['steps']]);correct=actual==expected
                except Exception as error:actual={'exception':str(error)};correct=False;expected=[s['expected'] for s in case['steps']]
                finally:
                    if context:chrome.call('Target.disposeBrowserContext',{'browserContextId':context})
                rows.append(dict(engine=engine,name=case['name'],expected=expected,actual=actual,correct=correct,reference_note=case.get('reference_note')))
                if not correct:print(engine,case['name'],json.dumps(actual,ensure_ascii=False),flush=True)
        tool('session_close',session=sid)
    finally:
        client.close()
        if chrome:chrome.close()
    assert pins()==before
    (ROOT/'reports/latest/viewport-correctness.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned virtual CSS viewport controls/media/MQL vs configured CDP, fixed light/no-preference virtual settings; not actual graphics, geometry, layout or performance',input_sha256=before,inputs_unchanged=True,chrome_version=chrome.version,results=rows),indent=2)+'\n');print({e:sum(r['correct'] for r in rows if r['engine']==e) for e in ['rook','chrome']})
    if not all(r['correct'] for r in rows):raise SystemExit(1)
if __name__=='__main__':main()
