#!/usr/bin/env python3
"""All existing task contracts on Rook MCP, Chrome CDP and Firefox BiDi."""
import sys
sys.dont_write_bytecode=True
import datetime,json,time
from pathlib import Path
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures,inputs,expression,CONFIG,require
R=Path(__file__).resolve().parents[1]
def main():
    require(len(sys.argv)==2,'Usage: check_reference_browsers.py <rook>');binary=Path(sys.argv[1]).resolve();tasks=json.loads((R/'benchmarks/tasks.json').read_text());before=inputs(binary);fixtures=Fixtures();rows=[];metadata={};cleanup=[];fresh=[]
    try:
        for engine in ['rook','chrome','firefox']:
            browser=ReferenceBrowser(engine,binary,fixtures.origin)
            try:
                for task in tasks:
                    browser.navigate(fixtures.origin+'/'+task['fixture']);time.sleep(task.get('wait_ms',0)/1000);actual=json.loads(browser.evaluate(expression(task)));expected=dict(config=CONFIG,value=task['expected']);rows.append(dict(engine=engine,task=task['name'],actual=actual,expected=expected,correct=actual==expected));require(rows[-1]['correct'],rows[-1])
                url=fixtures.origin+'/'+tasks[1]['fixture'];browser.navigate(url);browser.evaluate('globalThis.__rook_reference_marker=1;Object.prototype.__rook_reference_marker=1');browser.navigate(url)
                value=browser.evaluate('JSON.stringify([typeof __rook_reference_marker,Object.hasOwn(Object.prototype,"__rook_reference_marker"),document.readyState])');fresh.append(dict(engine=engine,actual=json.loads(value),correct=json.loads(value)==['undefined',False,'complete']));require(fresh[-1]['correct'],'Same-URL navigation retained old page state')
                metadata[engine]=dict(version=browser.metadata,viewport=browser.viewport,transport={'rook':'MCP stdio, full native snapshots retained','chrome':'CDP inherited pipe','firefox':'native WebDriver BiDi loopback WebSocket'}[engine],stderr_tail=browser.client.stderr_tail.decode(errors='replace'))
            finally:
                try:cleanup.append(dict(engine=engine,**browser.close()))
                except Exception as error:cleanup.append(dict(engine=engine,clean_exit=False,error=repr(error)))
    finally:fixtures.close()
    unchanged=inputs(binary)==before
    report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='All26 owned task bodies, retaining25 original bodies/expressions plus a native dataset task, same expressions and checked viewport; real document navigation and no-store HTTP. Three same-URL fresh-realm checks. Correctness reference, not a performance, render/parity or security superiority claim.',**before,inputs_unchanged=unchanged,results=rows,fresh_navigation=fresh,metadata=metadata,cleanup=cleanup,http_requests=fixtures.requests,limits=['Rook returns extra full native snapshots/metadata through MCP; CDP and BiDi payloads differ. New performance measurements must describe public automation boundaries and report protocol payload bytes, not claim raw engine speed.','Browsers retain their default rendering/history/site-isolation implementations. Only declared task outputs/configuration are shared; these samples do not establish complete HTML/DOM/layout/pixel/browser parity.','Fresh owned profiles only. No sandbox-disable flag or TLS-verification relaxation. Firefox may emit sandbox-extension warnings; stderr is retained. Launch settings are not an independent OS security audit.'])
    (R/'reports/latest/reference-browser-correctness.json').write_text(json.dumps(report,indent=2)+'\n');require(unchanged,'Reference inputs changed');require(all(x['clean_exit'] and x.get('profile_removed',True) for x in cleanup),'Reference browser cleanup failed: '+repr(cleanup));print(str(len(rows))+' task outputs and3 same-URL realm checks match across all three engines')
if __name__=='__main__':main()
