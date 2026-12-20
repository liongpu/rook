#!/usr/bin/env python3
"""Exercise structured window messages across isolated HTTP frame sessions."""

import argparse
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import sys
import time

sys.dont_write_bytecode = True

from check_session_open import require, server
from mcp_client import McpClient
from reference_browser import ReferenceBrowser

ROOT_SCRIPT = """<!doctype html><p id="state"></p><script>
const state=document.querySelector('#state');
globalThis.log=[];
onmessage=event=>{
  const data=event.data;
  log.push([data?.kind,event.origin,event.isTrusted,event instanceof MessageEvent]);
  if(data?.kind==='boot')state.setAttribute('data-boot',event.origin);
  if(data?.kind==='reply'){
    state.setAttribute('data-reply',data.value);
    state.setAttribute('data-source',String(event.source===document.querySelector('#target').contentWindow));
  }
  if(data?.kind==='timer')state.setAttribute('data-timer',event.origin);
  if(data?.kind==='self')state.setAttribute('data-self',String(event.source===window));
};
</script>"""

CHILD = r"""<!doctype html><p id="child"></p><script>
const childState=document.querySelector('#child');
globalThis.inbox=[];
addEventListener('message',event=>{
  const data=event.data;
  inbox.push(data?.kind);
  if(data?.kind==='old')fetch('/leaked');
  if(data?.kind==='graph'){
    const valid=data.self===data&&data.alias===data.arr&&data.arr[0]==='example'&&data.arr[2]===undefined
      && (1/data.arr[1])===-Infinity&&Number.isNaN(data.nan)
      && data.map.get(data.arr)===data.set&&data.set.has(data)
      && data.when.getTime()===42&&data.re.source==='abc'&&data.big===123n
      && data.bytes.buffer===data.buffer&&data.bytes[1]===9
      && Object.hasOwn(data,'__proto__')&&data.__proto__==='plain'&&data['\ud800']==='\udfff'
      && event.source===parent&&event.origin===ROOT_ORIGIN&&event.isTrusted;
    childState.textContent=String(valid);
    event.source.postMessage({kind:'reply',value:String(valid)},event.origin);
  }
});
parent.postMessage({kind:'boot'},ROOT_ORIGIN);
</script>"""

SEND_GRAPH = r"""JSON.stringify((()=>{
 const frame=document.querySelector('#target').contentWindow;
 const arr=['example',-0,undefined],set=new Set(),map=new Map([[arr,set]]);
 const bytes=new Uint8Array([6,9]),data={kind:'graph',arr,alias:arr,set,map,bytes,
   buffer:bytes.buffer,when:new Date(42),re:/abc/i,big:123n,nan:NaN,['__proto__']:'plain'};
 data.self=data;set.add(data);
 data['\ud800']='\udfff';
 const errors=[];
 try{frame.postMessage(()=>{},CHILD_ORIGIN)}catch(error){errors.push(error.name)}
 try{frame.postMessage({},'invalid origin')}catch(error){errors.push(error.name)}
 frame.postMessage({kind:'drop-default'});
 frame.postMessage({kind:'drop-origin'},ROOT_ORIGIN);
 frame.postMessage(data,{targetOrigin:CHILD_ORIGIN+'/irrelevant',transfer:[]});
 bytes[1]=0;arr[0]='changed';
 window.postMessage({kind:'self'},location.origin);
 return [errors,document.querySelector('#state').hasAttribute('data-reply')];
})())"""

RESULT = """JSON.stringify([document.querySelector('#state').getAttribute('data-boot'),
 document.querySelector('#state').getAttribute('data-reply'),
 document.querySelector('#state').getAttribute('data-source'),
 document.querySelector('#state').getAttribute('data-self'),
 log.filter(row=>row[0]==='reply').map(row=>row.slice(1))])"""


MESSAGE_BENCHMARK_PAGES = {
    '/message-root': """<!doctype html><p id="message"></p><script>
        addEventListener('message',event=>{
            if(event.origin===location.origin&&event.data?.kind==='reply'){
                const node=document.querySelector('#message');
                node.textContent=event.data.value;node.setAttribute('data-reply','');
            }
        });
        </script><iframe id="target" src="/message-child"></iframe>""",
    '/message-child': """<!doctype html><p>Message child</p><script>
        onmessage=event=>{
            if(event.origin===location.origin&&event.data?.kind==='ping')
                event.source.postMessage({kind:'reply',value:event.data.items.join(' ')},event.origin);
        };
        </script>""",
}


def handler(pages, requests, *, delay=0, structured=False):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            requests.append(dict(path=self.path,cookie=self.headers.get('Cookie','')) if structured else self.path)
            body = pages.get(self.path, '').encode()
            if delay:
                time.sleep(delay/1000)
            self.send_response(200 if self.path in pages else 404)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Content-Length', str(len(body)))
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            try:
                self.wfile.write(body)
            except (BrokenPipeError, ConnectionResetError):
                pass

    return Handler


def message_fixture(delay, requests):
    return server(handler(MESSAGE_BENCHMARK_PAGES, requests, delay=delay, structured=True))


def check_rook(binary, root, child_origin, source, requests, check):
    client = McpClient([str(binary), 'mcp', '--allow-loopback-origin', root,
                        '--allow-loopback-origin', child_origin])
    try:
        client.initialize()

        def tool(name, **params):
            return json.loads(client.tool('rook_'+name, params))

        def value(session, source):
            return tool('evaluate', session=session, source=source, capture_snapshot=False)['page']['result']

        page = tool('session_create', url=root+'/root')
        owner = page['session']
        child, = page['iframe_loads']
        child = child['session']
        check('child scripts can post to the direct parent during initial load',
              value(owner, "document.querySelector('#state').getAttribute('data-boot')"), child_origin)
        check('API send is asynchronous and rejects invalid origins and unclonable values',
              json.loads(value(owner, source)), [['DataCloneError', 'SyntaxError'], False])
        check('browser origin, separate graph identity, trusted event and source WindowProxy',
              json.loads(value(owner, RESULT)), [child_origin, 'true', 'true', 'true', [[child_origin, True, True]]])
        check('implicit same-origin target and wrong explicit origin are dropped',
              json.loads(value(child, 'JSON.stringify(inbox)')), ['graph'])
        check('remote document access stays guarded',
              value(owner, """(()=>{try{document.querySelector('#target').contentWindow.document}
                                    catch(error){return error.name}})()"""), 'SecurityError')
        check('postMessage cloning does not duplicate document requests',
              [requests.count('/root'), requests.count('/child')], [1, 1])
        value(child, f"setTimeout(()=>parent.postMessage({{kind:'timer'}},{json.dumps(root)}),100)")
        waited = tool('wait', session=owner, selector='[data-timer]', timeout_ms=1200)
        check('a timer in the child wakes a pending wait on the parent', waited['condition_met'], True)
        check('timer message reports the actual child origin',
              value(owner, "document.querySelector('#state').getAttribute('data-timer')"), child_origin)
        replaced = tool('evaluate', session=owner,
                        source=f"""const target=document.querySelector('#target');
                        target.contentWindow.postMessage({{kind:'old'}},'*');
                        target.src={json.dumps(child_origin+'/replacement')};""")
        replacement, = replaced['iframe_loads']
        check('a queued message to a superseded src cannot reach the replacement',
              [value(replacement['session'], 'JSON.stringify(inbox)'), requests.count('/leaked')],
              ['[]', 0])
        sandbox_page = tool('session_create', url=root+'/sandbox')
        sandbox, = sandbox_page['iframe_loads']
        value(sandbox['session'], "parent.postMessage({kind:'timer'},'*')")
        check('an opaque sandboxed sender is reported as null',
              value(sandbox_page['session'], "document.querySelector('#state').getAttribute('data-timer')"), 'null')
        check('a synthetic event does not gain trusted status',
              value(owner, """(()=>{const e=new MessageEvent('message',{data:{kind:'fake'}});
                                    dispatchEvent(e);return String(e.isTrusted)})()"""), 'false')
        check('the per-document message budget rejects further sends',
              value(sandbox_page['session'], """(()=>{for(let i=0;i<80;i++){
                  try{window.postMessage({kind:'limited'},'*')}catch(error){return error.name}
              }})()"""), 'QuotaExceededError')
    finally:
        client.close()


def check_reference(engine, binary, root, child, source):
    browser = ReferenceBrowser(engine, binary, root, (child,))
    try:
        browser.navigate(root+'/root')
        before = json.loads(browser.evaluate(source))
        deadline = time.monotonic()+3
        expected = [child, 'true', 'true', 'true', [[child, True, True]]]
        while True:
            result = json.loads(browser.evaluate(RESULT))
            if result == expected or time.monotonic() >= deadline:
                break
            time.sleep(.01)
        require(before == [['DataCloneError','SyntaxError'], False] and result == expected,
                (engine, before, result))
    finally:
        cleanup = browser.close()
    require(cleanup['clean_exit'], (engine, cleanup))
    return dict(result=result, cleanup=cleanup, server=browser.metadata)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--references', action='store_true')
    args = parser.parse_args()
    binary = args.rook.resolve()

    def pins():
        return {str(file):sha256(file.read_bytes()).hexdigest() for file in
                (Path(__file__).resolve(),binary,binary.with_name('rook-worker'))}

    before, checks, requests, refs = pins(), [], [], {}
    report = dict(input_sha256=before, checks=checks, requests=requests, references=refs,
                  generated_utc=datetime.now(timezone.utc).isoformat())

    def check(name, actual, expected):
        checks.append(dict(name=name, actual=actual, expected=expected, correct=actual==expected))
        require(actual==expected,(name,actual,expected))

    try:
        root_pages, child_pages = {}, {}
        with server(handler(root_pages, requests)) as root, server(handler(child_pages, requests)) as child:
            root_pages['/root'] = ROOT_SCRIPT + f'<iframe id="target" src="{child}/child"></iframe>'
            root_pages['/sandbox'] = ROOT_SCRIPT + f'<iframe id="target" sandbox src="{child}/child"></iframe>'
            child_pages['/child'] = CHILD.replace('ROOT_ORIGIN', json.dumps(root))
            child_pages['/replacement'] = child_pages['/child']
            source = SEND_GRAPH.replace('ROOT_ORIGIN',json.dumps(root)).replace('CHILD_ORIGIN',json.dumps(child))
            check_rook(binary, root, child, source, requests, check)
            if args.references:
                for engine in ('chrome','firefox'):
                    refs[engine] = check_reference(engine, binary, root, child, source)
        report['inputs_unchanged'] = before == pins()
        require(report['inputs_unchanged'], 'iframe message inputs changed')
    except Exception as error:
        report['fatal_error'] = repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report,indent=2)+'\n')
    print(f'{len(checks)} iframe message checks passed')


if __name__ == '__main__':
    main()
