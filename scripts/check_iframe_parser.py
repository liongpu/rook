#!/usr/bin/env python3
"""Verify iframe document fetch while the owner parser waits for an HTTP script."""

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
from mcp_client import McpClient
from reference_browser import ReferenceBrowser

EXPECTED = {'parent': 'Parent script ready', 'child': 'Child response ready'}
REQUESTS = sorted(['/parser-root', '/gate.js', '/child'])
EXPRESSION = '''JSON.stringify({parent:document.querySelector('#parent').textContent,
    child:document.querySelector('#target').contentDocument?.querySelector('h1')?.textContent})'''


def fixture(hits, events, *, rendezvous=False, delay=0):
    child_entered, script_entered, stale_entered, release_stale = (Event() for _ in range(4))
    events.update(script_saw_child=[], child_saw_script=[])

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            path = self.path
            hits.append(dict(path=path, cookie=self.headers.get('Cookie', '')))
            headers, mime, status = [], 'text/html; charset=utf-8', 200
            body = '<!doctype html><h1>Other child</h1>'
            if path == '/parser-root':
                body = '''<!doctype html><p id="parent">waiting</p>
                    <iframe id="target" src="/child"></iframe><script src="/gate.js"></script>'''
                headers = [('Set-Cookie', 'parser_owner=owned; Path=/')]
                if not rendezvous:
                    # The comparison shares an empty cookie state on all engines.
                    headers = []
            elif path in ('/scoped', '/capacity', '/filtered'):
                if path == '/scoped':
                    body = '''<!doctype html><iframe src="/never"></iframe>
                        <link rel="stylesheet" href="/sheet.css">'''
                    headers = [('Content-Security-Policy', "frame-src 'none'")]
                elif path == '/capacity':
                    body = '''<!doctype html><p id="parent">waiting</p><iframe id="target" src="/child"></iframe>
                        <iframe id="overflow" src="/overflow"></iframe><script src="/gate.js"></script>'''
                else:
                    body = '''<!doctype html><p id="parent">waiting</p>
                        <iframe id="lazy" src="/lazy" loading="lazy" style="position:absolute;top:4300px"></iframe>
                        <iframe id="inline" srcdoc="&lt;h1&gt;Inline target&lt;/h1&gt;" src="/never"></iframe>
                        <iframe id="target" src="/child"></iframe><script src="/gate.js"></script>'''
            elif path == '/child':
                child_entered.set()
                if rendezvous:
                    events['child_saw_script'].append(script_entered.wait(1.2))
                if delay:
                    time.sleep(delay / 1000)
                body = '<!doctype html><h1>' + EXPECTED['child'] + '</h1>'
                if rendezvous:
                    headers = [('Set-Cookie', 'parser_child=ignored; Path=/')]
            elif path == '/sheet-root':
                body = '''<!doctype html><iframe id="target" src="/sheet-child"></iframe>
                    <link rel="stylesheet" href="/waiting.css">'''
            elif path == '/sheet-child':
                child_entered.set()
                body = '<!doctype html><h1>Stylesheet sibling</h1>'
            elif path == '/waiting.css':
                events['sheet_saw_child'] = child_entered.wait(1.2)
                mime, body = 'text/css', 'iframe { border: 0 }'
            elif path == '/inline-first':
                body = '''<!doctype html><p id="parent">waiting</p>
                    <iframe id="inline" srcdoc="&lt;h1&gt;First local frame&lt;/h1&gt;"></iframe>
                    <iframe src="/overflow"></iframe><script src="/gate.js"></script>'''
            elif path == '/initial-load-gate':
                body = '''<!doctype html>
                    <script>
                    globalThis.lifecycle=[];
                    window.addEventListener('load',()=>lifecycle.push('window'));
                    document.addEventListener('DOMContentLoaded',()=>{
                        document.querySelector('#target').src='/replacement';
                    });
                    </script>
                    <iframe id="target" src="/never" onload="lifecycle.push('child')"></iframe>'''
                headers = [('Set-Cookie', 'parser_owner=owned; Path=/')]
            elif path == '/gate.js':
                script_entered.set()
                if rendezvous:
                    events['script_saw_child'].append(child_entered.wait(1.2))
                if delay:
                    time.sleep(delay / 1000)
                mime = 'application/javascript'
                body = 'document.querySelector("#parent").textContent = ' + json.dumps(EXPECTED['parent'])
            elif path == '/swap':
                body = '''<!doctype html><iframe id="target" src="/stale"></iframe>
                    <script src="/swap.js"></script><script src="/after-swap.js"></script>'''
            elif path == '/stale':
                stale_entered.set()
                release_stale.wait(3)
                status, headers, body = 302, [('Location', '/never')], ''
            elif path == '/swap.js':
                events['old_started_before_swap'] = stale_entered.wait(1.2)
                mime = 'application/javascript'
                body = 'document.querySelector("#target").src="/replacement"'
            elif path == '/after-swap.js':
                release_stale.set()
                time.sleep(.1)
                mime, body = 'application/javascript', ''
            elif path == '/replacement':
                body = '<!doctype html><h1>Replacement response ready</h1>'
            elif path == '/sheet.css':
                time.sleep(.05)
                mime, body = 'text/css', 'iframe { border: 0 }'
            elif path == '/live':
                body = f'<!doctype html><iframe id="target" src="{LIVE_CHILD}"></iframe>'
            elif path not in ('/overflow','/lazy','/never'):
                status, body = 404, ''
            data = body.encode()
            self.send_response(status)
            self.send_header('Content-Type', mime)
            self.send_header('Content-Length', str(len(data)))
            self.send_header('Cache-Control', 'no-store')
            for name, value in headers:
                self.send_header(name, value)
            self.end_headers()
            try:
                self.wfile.write(data)
            except (BrokenPipeError, ConnectionResetError):
                pass

    return server(Handler)


def run_rook(binary, checks, live=False, baseline=False):
    all_requests = {}

    def check(name, actual, expected=True):
        checks.append(dict(name=name, actual=actual, expected=expected, correct=actual==expected))
        if not baseline:
            require(actual==expected,(name,actual,expected))

    def run(path, actions, rendezvous=True):
        hits, events = [], {}
        all_requests[actions.__name__] = hits
        with fixture(hits, events, rendezvous=rendezvous) as origin:
            client = McpClient([binary,'mcp','--allow-loopback-origin',origin])
            try:
                client.initialize()

                def tool(name, **params):
                    return json.loads(client.tool('rook_'+name,params))

                return actions(tool, origin+path, hits, events)
            finally:
                client.close()

    def open_page(tool, url, **opts):
        return tool('session_create',url=url,**opts)

    def child_id(page, element):
        node = next(node['id'] for node in page['page']['snapshot']['nodes'] if node['attributes'].get('id')==element)
        return next(load['session'] for load in page['iframe_loads'] if load['node']==node)

    def read(tool, session, selector):
        result = tool('extract',session=session,selector=selector)
        value, = json.loads(result['page']['result'])
        return value

    def main_case(tool,url,hits,events):
        page = open_page(tool,url)
        child = child_id(page,'target')
        output = dict(parent=read(tool,page['session'],'#parent'),child=read(tool,child,'h1'))
        check('parser and iframe complete the owned document workflow',output,EXPECTED)
        check('guarded child GET and parser script wait overlap in both directions',
              [events['script_saw_child'],events['child_saw_script']],[[True],[True]])
        check('HTTP response buffered early is reused without another GET',sorted(row['path'] for row in hits),REQUESTS)
        check('preload request has no cookies and child response cannot set owner cookies',
              [next(row['cookie'] for row in hits if row['path']=='/child'),
               tool('evaluate',session=page['session'],source='document.cookie')['page']['result']],['','parser_owner=owned'])
        check('private parser prefetch metadata stays inside the broker','frame_prefetches' not in page['page'])
        tool('session_close',session=page['session'])
        return output

    def replaced(tool,url,hits,events):
        page = open_page(tool,url)
        loaded = child_id(page,'target')
        check('old transport started during parsing and was replaced before publication',
              [events['old_started_before_swap'],read(tool,loaded,'h1')],[True,'Replacement response ready'])
        check('stale redirect never reaches its destination and replacement body transfers once',
              [sum(row['path']=='/never' for row in hits),sum(row['path']=='/replacement' for row in hits)],[0,1])
        tool('session_close',session=page['session'])

    def policy(tool,url,hits,_events):
        page = open_page(tool,url)
        check('early scheduling still honors enforced parent CSP',
              ['parent CSP' in page['iframe_loads'][0]['error'],any(row['path']=='/never' for row in hits)],[True,False])
        tool('session_close',session=page['session'])

    def capacity(tool,url,hits,_events):
        outsiders = [tool('session_create')['session'] for _ in range(2)]
        page = open_page(tool,url)
        check('early traffic stays within the free session slots at navigation start',
              [len(page['iframe_loads']),any(row['path']=='/overflow' for row in hits)],[1,False])
        tool('session_close',session=outsiders.pop())
        refreshed = tool('snapshot',session=page['session'])
        check('ordinary admission starts the deferred frame when a slot opens',
              read(tool,child_id(refreshed,'overflow'),'h1'),'Other child')
        tool('session_close',session=outsiders.pop())
        tool('session_close',session=page['session'])

    def filtered(tool,url,hits,_events):
        page = open_page(tool,url)
        check('early fetch skips offscreen lazy frames and respects srcdoc precedence',
              [read(tool,child_id(page,'inline'),'h1'), any(row['path'] in ('/lazy','/never') for row in hits)],
              ['Inline target',False])
        moved = tool('scroll',session=page['session'],x=0,y=4250)
        check('lazy frame still loads through regular viewport discovery',
              read(tool,child_id(moved,'lazy'),'h1'),'Other child')
        tool('session_close',session=page['session'])

    def stylesheet(tool,url,hits,events):
        page = open_page(tool,url)
        check('eager document also starts while the parser awaits a body stylesheet',
              [events['sheet_saw_child'],read(tool,child_id(page,'target'),'h1'),
               sum(row['path']=='/sheet-child' for row in hits)], [True,'Stylesheet sibling',1])
        tool('session_close',session=page['session'])

    def initial_load_gate(tool,url,hits,_events):
        page = open_page(tool,url)
        child = child_id(page,'target')
        events = tool('evaluate',session=page['session'],source='JSON.stringify(lifecycle)')
        check('initial load uses the final eager source once and emits its load before the window',
              [read(tool,child,'h1'),json.loads(events['page']['result']),
               [(hit['path'],hit['cookie']) for hit in hits]],
              ['Replacement response ready',['child','window'],
               [('/initial-load-gate',''),('/replacement','')]])
        tool('session_close',session=page['session'])

    def inline_first(tool,url,hits,_events):
        outsiders = [tool('session_create')['session'] for _ in range(2)]
        page = open_page(tool,url)
        check('an earlier inline frame reserves the only free attachment slot',
              [read(tool,child_id(page,'inline'),'h1'),any(row['path']=='/overflow' for row in hits)],
              ['First local frame',False])
        tool('session_close',session=page['session'])
        for session in outsiders:
            tool('session_close',session=session)

    def manual(tool,url,hits,_events):
        page = open_page(tool,url,automatic_frames=False)
        check('manual attach mode does not initiate parser prefetch',
              [page.get('iframe_loads',[]),any(row['path']=='/child' for row in hits)],[[],False])
        attached = tool('open_frame',session=page['session'],ref=ref(page,'target'))
        check('manual opening still fetches through the normal broker',read(tool,attached['session'],'h1'),EXPECTED['child'])
        tool('session_close',session=page['session'])

    def public(tool,url,_hits,_events):
        page = open_page(tool,url)
        result = tool('snapshot',session=child_id(page,'target'))['page']
        check('initial iframe load accepts a real TLS child',[result['url'],result['snapshot']['title']],[LIVE_CHILD,'Example Domain'])
        tool('session_close',session=page['session'])
        return result['url']

    output = run('/parser-root',main_case)
    live_url = None
    if not baseline:
        run('/swap',replaced)
        run('/scoped',policy)
        run('/capacity',capacity)
        run('/filtered',filtered)
        run('/sheet-root',stylesheet)
        run('/initial-load-gate',initial_load_gate,rendezvous=False)
        run('/inline-first',inline_first,rendezvous=False)
        run('/parser-root',manual,rendezvous=False)
        if live:
            live_url = run('/live',public,rendezvous=False)
    return dict(output=output,live=live_url), all_requests


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook',type=Path)
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--references',action='store_true')
    parser.add_argument('--live',action='store_true')
    parser.add_argument('--baseline',action='store_true',help='run the discriminating fixture without enforcing overlap')
    args = parser.parse_args()
    binary = args.rook.resolve()

    def pins():
        return {str(path):sha256(path.read_bytes()).hexdigest() for path in
                (Path(__file__),binary,binary.with_name('rook-worker'))}

    before, checks, references = pins(), [], {}
    report = dict(input_sha256=before,checks=checks,references=references,
                  generated_utc=datetime.now(timezone.utc).isoformat())
    try:
        report['rook'],report['requests'] = run_rook(binary,checks,args.live,args.baseline)
        if args.references:
            for engine in ('chrome','firefox'):
                hits, events = [], {}
                with fixture(hits,events,rendezvous=True) as origin:
                    browser = ReferenceBrowser(engine,binary,origin)
                    try:
                        browser.navigate(origin+'/parser-root')
                        output = json.loads(browser.evaluate(EXPRESSION))
                    finally:
                        cleanup = browser.close()
                    seen = events['script_saw_child']
                    references[engine] = dict(output=output,overlap=seen,cleanup=cleanup,requests=hits)
                    require(output==EXPECTED and seen==[True] and cleanup['clean_exit'],(engine,output,seen,cleanup))
        report['inputs_unchanged'] = before==pins()
        require(report['inputs_unchanged'],'Parser prefetch inputs changed')
    except Exception as error:
        report['fatal_error'] = repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True,exist_ok=True)
        args.output.write_text(json.dumps(report,indent=2)+'\n')
    print(f'{sum(row["correct"] for row in checks)}/{len(checks)} parser iframe checks passed')


if __name__=='__main__':
    main()
