#!/usr/bin/env python3
"""Check top, live iframe indices, and reply endpoints on a nested frame tree."""

import argparse
from datetime import datetime, timezone
from hashlib import sha256
import json
from pathlib import Path
import sys
import time

sys.dont_write_bytecode = True

from check_iframe_messages import handler
from check_session_open import require, server
from mcp_client import McpClient
from reference_browser import ReferenceBrowser


ROOT = """<!doctype html><p id="result">Waiting</p><script>
const result=document.querySelector('#result');
globalThis.observations=[];
addEventListener('message',event=>{
    const data=event.data;
    if(event.origin===LEAF_ORIGIN&&data?.kind==='leaf'){
        observations.push(data.aliases);
        globalThis.firstEndpoint=event.source;
        result.setAttribute('data-endpoint',String(event.source!==window.frames[0]&&event.source.top===window));
        event.source.postMessage({kind:'wrong'},MIDDLE_ORIGIN);
        event.source.postMessage({kind:'ack'},event.origin);
    }
    if(event.origin===LEAF_ORIGIN&&data?.kind==='ack-result'){
        result.setAttribute('data-ack',String(data.valid));
        result.textContent='Round trip ready';
    }
    if(event.origin===LEAF_ORIGIN&&data?.kind==='new'){
        globalThis.secondEndpoint=event.source;
        result.setAttribute('data-new',String(firstEndpoint!==secondEndpoint));
    }
    if(event.origin===LEAF_ORIGIN&&data?.kind==='probe-result'){
        result.setAttribute('data-probe',JSON.stringify(data.received));
    }
    if(event.origin===MIDDLE_ORIGIN&&data?.kind==='middle'){
        result.setAttribute('data-middle',String(data.valid&&event.source===frames[0]));
    }
    if(event.origin===location.origin&&data?.kind==='indexed'){
        result.setAttribute('data-indexed',String(event.source===frames[1]));
    }
});
</script>"""

MIDDLE = """<!doctype html><script>
top.postMessage({kind:'middle',valid:top===parent&&top.top===top&&top.parent===top},ROOT_ORIGIN);
</script>"""

LEAF = """<!doctype html><p>Nested child</p><script>
globalThis.received=[];
addEventListener('message',event=>{
    received.push(event.data?.kind);
    if(event.data?.kind==='ack'){
        top.postMessage({kind:'ack-result',
            valid:event.source===top&&event.origin===ROOT_ORIGIN&&event.isTrusted
                &&received.length===1&&parent.parent===top},ROOT_ORIGIN);
    }
});
let isolated=false;
try{void top.document;}catch(error){isolated=error.name==='SecurityError';}
top.postMessage({kind:'leaf',aliases:[top!==parent,self===frames,length===0,isolated]},ROOT_ORIGIN);
</script>"""

REPLACEMENT = """<!doctype html><p>Replacement leaf</p><script>
const received=[];
addEventListener('message',event=>{
    received.push(event.data?.kind);
    if(event.data?.kind==='probe')top.postMessage({kind:'probe-result',received},ROOT_ORIGIN);
});
top.postMessage({kind:'new'},ROOT_ORIGIN);
</script>"""

READ = """JSON.stringify([
    document.querySelector('#result').textContent,
    document.querySelector('#result').getAttribute('data-ack'),
    document.querySelector('#result').getAttribute('data-endpoint'),
    document.querySelector('#result').getAttribute('data-middle'),
    observations,
    self===frames&&top===self&&parent===self,
    [length,frames[0]===document.querySelector('#middle').contentWindow,
      window[1]===document.querySelector('#sibling').contentWindow,'1' in window,
      frames[4294967294]===undefined,
      frames[2]===document.querySelector('#hidden').contentWindow],
])"""

REORDER = """JSON.stringify((()=>{
    const middle=document.querySelector('#middle'), sibling=document.querySelector('#sibling');
    const hidden=document.querySelector('#hidden'), elements=[middle,sibling,hidden];
    document.body.insertBefore(sibling,middle);
    const order=Array.from({length:window.length},(_,index)=>elements.find(frame=>frame.contentWindow===frames[index])?.id);
    sibling.remove();
    return [order,length,frames[0]===middle.contentWindow,
      frames[1]===hidden.contentWindow,frames[2]===undefined,!(2 in window)];
})())"""

EXPECTED = ['Round trip ready','true','true','true',[[True,True,True,True]],True,
            [3,True,True,True,True,True]]
REORDERED = [['sibling','middle','hidden'],2,True,True,True,True]
INDEX_PING = "window.frames[1].postMessage({kind:'index-ping'},location.origin)"
SIBLING = """<!doctype html><p>Sibling</p><script>
addEventListener('message',event=>{
    if(event.source===parent&&event.origin===location.origin&&event.data?.kind==='index-ping')
        event.source.postMessage({kind:'indexed'},event.origin);
});
</script>"""

ROUTING_BENCHMARK_PAGES = {
    '/route-root': """<!doctype html><p id="answer"></p><script>
        onmessage=event=>{
            if(event.origin!==location.origin)return;
            if(event.data?.kind==='ready'){
                if(frames===window&&frames[0]===document.querySelector('#target').contentWindow)
                    event.source.postMessage({kind:'question'},event.origin);
            }
            if(event.data?.kind==='answer'){
                const answer=document.querySelector('#answer');
                answer.textContent=event.data.value;
                answer.setAttribute('data-routed','');
            }
        };
        </script><iframe id="target" src="/route-middle"></iframe>""",
    '/route-middle': '<!doctype html><iframe id="target" src="/route-leaf"></iframe>',
    '/route-leaf': """<!doctype html><script>
        onmessage=event=>{
            if(event.source===top&&event.origin===location.origin&&event.data?.kind==='question')
                top.postMessage({kind:'answer',value:'Nested reply'},location.origin);
        };
        if(top!==parent)top.postMessage({kind:'ready'},location.origin);
        </script>""",
}


def window_routing_fixture(delay, requests):
    return server(handler(ROUTING_BENCHMARK_PAGES, requests, delay=delay, structured=True))


def check_rook(binary, root, middle, leaf, check):
    client = McpClient([str(binary),'mcp','--allow-loopback-origin',root,
                        '--allow-loopback-origin',middle,'--allow-loopback-origin',leaf])
    try:
        client.initialize()

        def tool(name, **params):
            return json.loads(client.tool('rook_'+name,params))

        def evaluate(session, code):
            return tool('evaluate',session=session,source=code,capture_snapshot=False)['page']['result']

        page = tool('session_create',url=root+'/root')
        owner = page['session']
        middle_load, = (item for item in page['iframe_loads'] if item.get('iframe_loads'))
        nested_load, = middle_load['iframe_loads']
        nested = nested_load['session']
        check('top messages wake the root and reply on the same ancestor proxy',
              tool('wait',session=owner,selector='[data-ack=true]',timeout_ms=1200)['condition_met'],True)
        check('Chrome and Firefox-compatible nested origins, identity and window indices',
              json.loads(evaluate(owner,READ)),EXPECTED)
        evaluate(owner,INDEX_PING)
        check('an indexed window is the right postMessage endpoint',
              tool('wait',session=owner,selector='[data-indexed=true]',timeout_ms=1200)['condition_met'],True)
        check('local indices follow DOM order and drop removed elements within the same task',
              json.loads(evaluate(owner,REORDER)),REORDERED)
        tool('navigate',session=nested,url=leaf+'/new-leaf')
        check('root receives a fresh reply endpoint after descendant navigation',
              tool('wait',session=owner,selector='[data-new=true]',timeout_ms=1200)['condition_met'],True)
        evaluate(owner,f"""firstEndpoint.postMessage({{kind:'stale'}},{json.dumps(leaf)});
                          secondEndpoint.postMessage({{kind:'probe'}},{json.dumps(leaf)});""")
        check('reply to the new document arrives',
              tool('wait',session=owner,selector='[data-probe]',timeout_ms=1200)['condition_met'],True)
        check('retained event source cannot address a subsequent descendant document',
              json.loads(evaluate(owner,"document.querySelector('#result').getAttribute('data-probe')")),
              ['probe'])
    finally:
        client.close()


def check_reference(engine,binary,root,middle,leaf):
    browser = ReferenceBrowser(engine,binary,root,(middle,leaf))
    try:
        browser.navigate(root+'/root')
        deadline=time.monotonic()+3
        while True:
            value=json.loads(browser.evaluate(READ))
            if value==EXPECTED or time.monotonic()>=deadline:
                break
            time.sleep(.01)
        require(value==EXPECTED,(engine,value,EXPECTED))
        browser.evaluate(f'({INDEX_PING},true)')
        deadline=time.monotonic()+3
        indexed="document.querySelector('#result').getAttribute('data-indexed')"
        while browser.evaluate(indexed)!='true':
            require(time.monotonic()<deadline,(engine,'Indexed message failed'))
            time.sleep(.01)
        reordered=json.loads(browser.evaluate(REORDER))
        # References can rebuild a moved browsing context and give it a new
        # position. Record their order and require the remaining index result.
        require(reordered[1:]==REORDERED[1:] and sorted(reordered[0])==sorted(REORDERED[0]),
                (engine,reordered,REORDERED))
    finally:
        cleanup=browser.close()
    require(cleanup['clean_exit'],(engine,cleanup))
    return dict(value=value,reordered=reordered,cleanup=cleanup,server=browser.metadata)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook',type=Path)
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--references',action='store_true')
    args=parser.parse_args()
    binary=args.rook.resolve()

    def pins():
        return {str(path):sha256(path.read_bytes()).hexdigest() for path in
                (binary,binary.with_name('rook-worker'),Path(__file__).resolve())}

    before,checks,references,requests=pins(),[],{},[]
    report=dict(input_sha256=before,generated_utc=datetime.now(timezone.utc).isoformat(),
                checks=checks,references=references,requests=requests)

    def check(name,actual,expected):
        checks.append(dict(name=name,actual=actual,expected=expected,correct=actual==expected))
        require(actual==expected,(name,actual,expected))

    try:
        roots,middles,leaves={},{},{}
        with (server(handler(roots,requests)) as root,
              server(handler(middles,requests)) as middle,
              server(handler(leaves,requests)) as leaf):
            roots['/root']=ROOT.replace('MIDDLE_ORIGIN',json.dumps(middle)).replace('LEAF_ORIGIN',json.dumps(leaf))
            roots['/root']+=(f'<iframe id="middle" src="{middle}/middle"></iframe>'
                            '<iframe id="sibling" src="/sibling"></iframe><iframe id="hidden" hidden></iframe>')
            roots['/sibling']=SIBLING
            middles['/middle']=MIDDLE.replace('ROOT_ORIGIN',json.dumps(root))+f'<iframe id="leaf" src="{leaf}/leaf"></iframe>'
            leaves['/leaf']=LEAF.replace('ROOT_ORIGIN',json.dumps(root))
            leaves['/new-leaf']=REPLACEMENT.replace('ROOT_ORIGIN',json.dumps(root))
            check_rook(binary,root,middle,leaf,check)
            if args.references:
                for engine in ('chrome','firefox'):
                    references[engine]=check_reference(engine,binary,root,middle,leaf)
        report['inputs_unchanged']=pins()==before
        require(report['inputs_unchanged'],'Frame routing inputs changed')
    except Exception as error:
        report['fatal_error']=repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True,exist_ok=True)
        args.output.write_text(json.dumps(report,indent=2)+'\n')
    print(f'{len(checks)} nested window routing checks passed')


if __name__=='__main__':
    main()
