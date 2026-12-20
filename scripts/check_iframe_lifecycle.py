#!/usr/bin/env python3
"""Exercise frame element load events and the owning document load barrier."""

import argparse
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import sys
from threading import Event
import time

sys.dont_write_bytecode = True

from check_iframe_open import LIVE_CHILD
from check_session_open import ref, require, server
from mcp_client import McpClient, McpToolError
from reference_browser import ReferenceBrowser

PAGE = '''<!doctype html><title>Frame lifecycle</title><p id="state"></p><script>
let trace=[];
function log(value){trace.push(value);document.querySelector('#state').textContent=trace.join('|');}
document.addEventListener('DOMContentLoaded',()=>log('dom:'+document.readyState));
window.addEventListener('load',()=>log('window:'+document.readyState));
function record(event){
    globalThis.lastFrameEvent=event;
    log(event.target.id+':'+event.isTrusted+':'+event.bubbles+':'+document.readyState);
}
</script>'''
SHARED = {
    'nested': ['dom:interactive|outer:true:false:interactive|window:complete',
               'dom:interactive|inner:true:false:interactive|window:complete'],
    'swap': 'dom:interactive|first|second|window:complete',
    'denied': 'dom:interactive|denied:true:false:interactive|window:complete',
    'lazy': ['dom:interactive|window:complete', 'dom:interactive|window:complete|lazy:true:false:complete'],
}


def fixtures(requests, delay=65):
    detach = Event()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            path = self.path
            requests.append(dict(path=path, cookie=self.headers.get('Cookie','')))
            headers, mime = [], 'text/html; charset=utf-8'
            body = '<!doctype html><h1>Child</h1>'
            if path == '/nested':
                body = PAGE + '<iframe id="outer" src="/middle" onload="record(event)"></iframe>'
            elif path == '/middle':
                body = PAGE + '<iframe id="inner" src="/slow" onload="record(event)"></iframe>'
            elif path in ('/slow', '/first', '/second', '/xfo'):
                time.sleep(delay/1000)
                if path == '/xfo':
                    headers.append(('X-Frame-Options','DENY'))
                    body = '<!doctype html><script>location.href="/unavailable-content"</script>'
            elif path == '/swap':
                body = PAGE + '''<iframe id="swapped" src="/first" onload="
                   if(this.getAttribute('src')==='/first'){log('first');this.src='/second';}else{log('second');}"></iframe>'''
            elif path == '/denied':
                body = PAGE + '<iframe id="denied" src="/xfo" onload="record(event)"></iframe>'
            elif path == '/lazy':
                body = PAGE + '''<div style="height:4400px"></div><iframe id="lazy" src="/lazy-child"
                   loading="lazy" onload="record(event)"></iframe>'''
            elif path == '/lazy-child':
                time.sleep(delay/1000)
            elif path == '/blank':
                body = PAGE + '<iframe id="blank" onload="record(event)"></iframe>'
            elif path == '/inline':
                body = PAGE + '<iframe id="inline" srcdoc="&lt;p&gt;Inline&lt;/p&gt;" onload="record(event)"></iframe>'
            elif path == '/remove':
                body = PAGE + '''<iframe id="gone" src="/removed-child" onload="record(event)"></iframe>
                    <script>fetch('/detach-signal').then(r=>r.text()).then(()=>document.querySelector('#gone').remove());</script>'''
                detach.clear()
            elif path == '/removed-child':
                body = '<!doctype html><script src="/removed.js"></script>'
            elif path == '/detach-signal':
                detach.wait(3)
                body = 'delete old frame'
            elif path == '/removed.js':
                detach.set()
                time.sleep(.25)
                mime, body = 'application/javascript', 'location.href="/unavailable-content"'
            elif path == '/navigate':
                body = PAGE + '<iframe id="nav" src="/slow" onload="location.href=\'/destination\'"></iframe>'
            elif path == '/destination':
                body = '<!doctype html><title>Destination</title><h1>Destination</h1>'
            elif path == '/live':
                body = PAGE + f'<iframe id="https" src="{LIVE_CHILD}" onload="record(event)"></iframe>'
            elif path == '/reentrant':
                body = PAGE + '''<script>
                    window.addEventListener('load',()=>{
                        const frame=document.createElement('iframe');frame.id='nested-after-window';
                        frame.onload=record;frame.src='/second';document.body.append(frame);
                    });</script><iframe id="eager" src="/first" onload="record(event)"></iframe>'''
            payload = body.encode()
            self.send_response(200)
            self.send_header('Content-Type',mime)
            self.send_header('Content-Length',str(len(payload)))
            self.send_header('Cache-Control','no-store')
            for key,value in headers:
                self.send_header(key,value)
            self.end_headers()
            try:
                self.wfile.write(payload)
            except (BrokenPipeError, ConnectionResetError):
                pass

    return server(Handler)


def browser_trace(browser, nested=False):
    if nested:
        return json.loads(browser.evaluate('''JSON.stringify([document.querySelector('#state').textContent,
            document.querySelector('#outer').contentDocument.querySelector('#state').textContent])'''))
    return browser.evaluate("document.querySelector('#state').textContent")


def reference_output(browser, origin):
    browser.navigate(origin+'/nested')
    nested = browser_trace(browser, nested=True)
    browser.navigate(origin+'/swap')
    swap = browser_trace(browser)
    browser.navigate(origin+'/denied')
    denied = browser_trace(browser)
    browser.navigate(origin+'/lazy')
    before = browser_trace(browser)
    browser.evaluate('window.scrollTo(0,4350)')
    deadline = time.monotonic()+5
    after = before
    while after == before and time.monotonic()<deadline:
        time.sleep(.02)
        after = browser_trace(browser)
    return dict(nested=nested, swap=swap, denied=denied, lazy=[before,after])


def run_rook(binary, origin, requests, checks, live):
    client = McpClient([binary,'mcp','--allow-loopback-origin',origin])

    def tool(name, **params):
        return json.loads(client.tool('rook_'+name,params))

    def check(name, actual, expected=True):
        checks.append(dict(name=name,actual=actual,expected=expected,correct=actual==expected))
        require(actual==expected,(name,actual,expected))

    def create(path, **opts):
        return tool('session_create',url=origin+path,**opts)

    def value(session, source):
        return tool('evaluate',session=session,source=source,capture_snapshot=False)['page']['result']

    def trace(session):
        return value(session,"document.querySelector('#state').textContent")

    def close(session):
        tool('session_close',session=session)

    def gone(session):
        try:
            tool('snapshot',session=session)
        except McpToolError as error:
            return 'unknown session' in str(error)
        return False

    try:
        client.initialize()
        placed=create('/nested')
        root=placed['session']
        first,=placed['iframe_loads']
        second,=first['iframe_loads']
        nested=[trace(root),trace(first['session'])]
        check('nested element loads run before their owning window loads',nested,SHARED['nested'])
        check('first AI reply already contains the load listener DOM update',
              next(node['text'] for node in placed['page']['snapshot']['nodes'] if node['attributes'].get('id')=='state'),nested[0])
        check('private gate never leaks through MCP page responses', ['frame_load_pending' in placed['page'],placed['page']['document_complete']], [False,True])
        value(root, "document.querySelector('#outer').dispatchEvent(lastFrameEvent)")
        check('page redispatch clears the native trust flag',trace(root).endswith('|outer:false:false:complete'))
        tool('navigate',session=second['session'],url=origin+'/second')
        check('navigation inside an existing child fires a fresh owner event',
              trace(first['session']),nested[1]+'|inner:true:false:complete')
        check('root window does not reload when a deeper frame navigates',trace(root).count('window:complete'),1)
        close(root)

        placed=create('/swap')
        swap=trace(placed['session'])
        check('a source change inside the first load handler delays window load through its replacement',swap,SHARED['swap'])
        live_load,=placed['iframe_loads']
        check('reply excludes the superseded child and exposes the replacement',
              value(live_load['session'],'location.pathname'),'/second')
        close(placed['session'])

        placed=create('/denied')
        denied=trace(placed['session'])
        check('admitted frame rejected by policy gets the same page-visible load event',denied,SHARED['denied'])
        check('the AI still receives the policy denial, without an attached child',
              ['X-Frame-Options' in placed['iframe_loads'][0]['error'],'session' in placed['iframe_loads'][0]], [True,False])
        close(placed['session'])

        placed=create('/lazy')
        root=placed['session']
        before=trace(root)
        check('offscreen lazy frame does not delay its owning window',[before,placed.get('iframe_loads',[])],[SHARED['lazy'][0],[]])
        tool('scroll',session=root,x=0,y=4350)
        lazy=[before,trace(root)]
        check('lazy iframe event fires after scroll without repeating window load',lazy,SHARED['lazy'])
        close(root)

        placed=create('/remove')
        check('detached frame never dispatches an event or follows the old page navigation',
              [trace(placed['session']),any('session' in notice for notice in placed['iframe_loads']),
               any(row['path']=='/unavailable-content' for row in requests)], ['dom:interactive|window:complete',False,False])
        close(placed['session'])

        placed=create('/inline',capture_snapshot=False)
        check('srcdoc event also completes when the AI requests metadata alone',
              [trace(placed['session']),'snapshot' in placed['page']],['dom:interactive|inline:true:false:interactive|window:complete',False])
        close(placed['session'])

        placed=create('/blank')
        check('about:blank attachment dispatches once',trace(placed['session']).count('blank:true:false:'),1)
        close(placed['session'])

        placed=create('/navigate')
        check('navigation requested by an iframe load listener uses the broker',
              [placed['page']['url'],placed['navigations'],placed.get('iframe_loads',[])],
              [origin+'/destination',[origin+'/destination'],[]])
        close(placed['session'])

        placed=create('/reentrant')
        check('window load listener can add a frame without repeating window load',trace(placed['session']),
              'dom:interactive|eager:true:false:interactive|window:complete|nested-after-window:true:false:complete')
        close(placed['session'])

        placed=create('/nested',automatic_frames=False)
        root=placed['session']
        child=tool('open_frame',session=root,ref=ref(placed,'outer'))['session']
        check('manual attachments preserve window order and emit no parent event',trace(root),'dom:interactive|window:complete')
        close(root)
        check('closing root retires the manually opened child',gone(child))

        live_url=None
        if live:
            placed=create('/live')
            child,=placed['iframe_loads']
            live_url=value(child['session'],'location.href')
            check('public HTTPS document produces the same load lifecycle',
                  [live_url,trace(placed['session'])],[LIVE_CHILD,'dom:interactive|https:true:false:interactive|window:complete'])
            close(placed['session'])
        return dict(output=dict(nested=nested,swap=swap,denied=denied,lazy=lazy),live=live_url)
    finally:
        client.close()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook',type=Path)
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--references',action='store_true')
    parser.add_argument('--live',action='store_true')
    args=parser.parse_args()
    binary=args.rook.resolve()

    def pins():
        return {str(path):sha256(path.read_bytes()).hexdigest()
                for path in (Path(__file__),binary,binary.with_name('rook-worker'))}

    before=pins()
    hits,checks,references=[],[],{}
    report=dict(input_sha256=before,checks=checks,requests=hits,references=references,
                generated_utc=datetime.now(timezone.utc).isoformat())
    try:
        with fixtures(hits) as origin:
            report['rook']=run_rook(binary,origin,hits,checks,args.live)
        if args.references:
            for engine in ('chrome','firefox'):
                requests=[]
                with fixtures(requests) as origin:
                    browser=ReferenceBrowser(engine,binary,origin)
                    try:
                        result=reference_output(browser,origin)
                    finally:
                        cleanup=browser.close()
                    references[engine]=dict(output=result,cleanup=cleanup,requests=requests)
                    require(cleanup['clean_exit'],cleanup)
                    require(result==SHARED,(engine,result,SHARED))
        report['inputs_unchanged']=before==pins()
        require(report['inputs_unchanged'],'Frame lifecycle inputs changed')
    except Exception as error:
        report['fatal_error']=repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True,exist_ok=True)
        args.output.write_text(json.dumps(report,indent=2)+'\n')
    print(f'{len(checks)} iframe lifecycle checks passed')


if __name__=='__main__':
    main()
