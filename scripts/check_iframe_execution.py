#!/usr/bin/env python3
"""Prove that a child script can run while the owner's parser waits."""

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
from check_session_open import require, server
from mcp_client import McpClient
from reference_browser import ReferenceBrowser

OUTPUT = {'parent': 'Parent script ready', 'child': 'Child script ready'}
PATHS = sorted(['/execute', '/parent.js', '/child', '/child.js'])
EXPRESSION = '''JSON.stringify({parent:document.querySelector('#parent').textContent,
    child:document.querySelector('#target').contentDocument.querySelector('h1').textContent})'''


def fixtures(requests, control, *, rendezvous=False, delay=0, document_delay=0):
    executed, held, release = (Event() for _ in range(3))
    control['before_parent'] = []
    control['before_removal'] = []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            path = self.path
            requests.append(dict(path=path, cookie=self.headers.get('Cookie', '')))
            headers, mime = [], 'text/html; charset=utf-8'
            response = '<!doctype html><h1>New child</h1>'
            if path == '/execute':
                response = '''<!doctype html><p id="parent">waiting</p>
                    <iframe id="target" width="180" src="/child"></iframe><script src="/parent.js"></script>'''
                if rendezvous:
                    headers = [('Set-Cookie','owner=seed; Path=/')]
            elif path == '/child':
                if document_delay:
                    time.sleep(document_delay / 1000)
                response = '<!doctype html><h1>waiting</h1><script src="/child.js"></script>'
                if rendezvous:
                    headers = [('Set-Cookie','child=reject; Path=/')]
            elif path == '/child.js':
                time.sleep(delay/1000)
                mime = 'application/javascript'
                response = 'document.querySelector("h1").textContent="Child script ready"; globalThis.initialWidth=innerWidth;'
                if rendezvous:
                    response += "try{globalThis.initialCookie=document.cookie}catch(error){globalThis.initialCookie=error.name} fetch('/after-child-execution')"
            elif path == '/parent.js':
                if rendezvous:
                    control['before_parent'].append(executed.wait(1.8))
                time.sleep(delay/1000)
                mime = 'application/javascript'
                response = 'document.querySelector("#parent").textContent="Parent script ready";'
                if rendezvous:
                    response += 'document.querySelector("#target").style.width="260px";'
            elif path == '/after-child-execution':
                executed.set()
            elif path == '/remove':
                response = '''<!doctype html><iframe id="target" src="/old"></iframe>
                    <script src="/replace.js"></script><script src="/release.js"></script>'''
            elif path == '/old':
                response = "<!doctype html><script>fetch('/held').then(r=>r.text()).then(()=>fetch('/forbidden'))</script>"
            elif path == '/held':
                held.set()
                release.wait(4)
            elif path == '/replace.js':
                control['before_removal'].append(held.wait(1.8))
                mime = 'application/javascript'
                response = 'document.querySelector("#target").src="/replacement";'
            elif path == '/release.js':
                release.set()
                time.sleep(.12)
                mime, response = 'application/javascript', ''
            elif path == '/denied':
                response = '''<!doctype html><iframe id="target" src="/xfo"></iframe>
                    <script src="/brief.js"></script>'''
            elif path == '/xfo':
                headers = [('X-Frame-Options','DENY')]
                response = "<!doctype html><script>fetch('/forbidden')</script>"
            elif path == '/brief.js':
                time.sleep(.09)
                mime, response = 'application/javascript', ''
            elif path == '/sandbox':
                response = '''<!doctype html><iframe id="target" sandbox src="/sandbox-child"></iframe>
                    <script src="/brief.js"></script>'''
            elif path == '/sandbox-child':
                response = "<!doctype html><h1>Sandbox child</h1><script>fetch('/forbidden')</script>"
            elif path == '/live':
                response = f'''<!doctype html><iframe id="target" src="{LIVE_CHILD}"></iframe>
                    <script src="/brief.js"></script>'''
            payload = response.encode()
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


def run_rook(binary, checks, live, baseline):
    transcripts = {}

    def check(name, actual, expected=True):
        checks.append(dict(name=name,actual=actual,expected=expected,correct=actual==expected))
        if not baseline:
            require(actual==expected,(name,actual,expected))

    def run(path, verify):
        requests, observations = [], {}
        transcripts[path] = requests
        with fixtures(requests,observations,rendezvous=True) as origin:
            client=McpClient([binary,'mcp','--allow-loopback-origin',origin])
            try:
                client.initialize()

                def tool(name, **params):
                    return json.loads(client.tool('rook_'+name,params))

                page = tool('session_create',url=origin+path)
                return verify(page,tool,requests,observations)
            finally:
                client.close()

    def extract(tool, session, selector):
        value, = json.loads(tool('extract',session=session,selector=selector)['page']['result'])
        return value

    def evaluate(tool, session, source):
        return tool('evaluate',session=session,source=source,capture_snapshot=False)['page']['result']

    def ready(page,tool,requests,observations):
        child, = page['iframe_loads']
        root = page['session']
        name = child['session']
        actual = dict(parent=extract(tool,root,'#parent'),child=extract(tool,name,'h1'))
        check('ordinary child workflow matches after execution',actual,OUTPUT)
        check('parent script server saw a signal generated by the child script before releasing the parser',
              observations['before_parent'],[True])
        check('the same child document and external source execute once',
              sorted(row['path'] for row in requests), sorted(PATHS+['/after-child-execution']))
        check('early child code sees the parsed viewport and the claimed session follows parent changes',
              json.loads(evaluate(tool,name,'JSON.stringify([initialWidth,innerWidth])')),[180,260])
        check('running early grants no child cookies and leaks no parent cookie',
              [evaluate(tool,root,'document.cookie'),evaluate(tool,name,'initialCookie'),
               [row['cookie'] for row in requests if row['path'] in ('/child','/child.js')]],
              ['owner=seed','SecurityError',['','']])
        return actual

    def replaced(page,tool,requests,observations):
        child, = page['iframe_loads']
        check('revocation test observed the old child code initiate its held fetch',observations['before_removal'],[True])
        check('replacing a running child retires its worker before the held response can trigger another request',
              [extract(tool,child['session'],'h1'),any(row['path']=='/forbidden' for row in requests)],['New child',False])

    def denied(page,_tool,requests,_observations):
        child, = page['iframe_loads']
        check('X-Frame-Options blocks early script execution before activation',
              ['X-Frame-Options' in child.get('error',''),any(row['path']=='/forbidden' for row in requests)],[True,False])

    def sandbox(page,tool,requests,_observations):
        child, = page['iframe_loads']
        check('HTML sandbox disables the early child script',
              [extract(tool,child['session'],'h1'),any(row['path']=='/forbidden' for row in requests)],['Sandbox child',False])

    def public(page,tool,_requests,_observations):
        child, = page['iframe_loads']
        result = tool('snapshot',session=child['session'])['page']
        check('public TLS child still loads through the managed parser path',
              [result['url'],result['snapshot']['title']],[LIVE_CHILD,'Example Domain'])
        return result['url']

    output = run('/execute',ready)
    live_url = None
    if not baseline:
        run('/remove',replaced)
        run('/denied',denied)
        run('/sandbox',sandbox)
        if live:
            live_url=run('/live',public)
    return dict(output=output,live=live_url),transcripts


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook',type=Path)
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--references',action='store_true')
    parser.add_argument('--live',action='store_true')
    parser.add_argument('--baseline',action='store_true')
    args=parser.parse_args()
    binary=args.rook.resolve()

    def pins():
        return {str(path):sha256(path.read_bytes()).hexdigest() for path in
                (Path(__file__),binary,binary.with_name('rook-worker'))}

    before,checks,references=pins(),[],{}
    report=dict(input_sha256=before,checks=checks,references=references,
                generated_utc=datetime.now(timezone.utc).isoformat())
    try:
        report['rook'],report['requests']=run_rook(binary,checks,args.live,args.baseline)
        if args.references:
            for engine in ('chrome','firefox'):
                requests,control=[],{}
                with fixtures(requests,control,rendezvous=True) as origin:
                    browser=ReferenceBrowser(engine,binary,origin)
                    try:
                        browser.navigate(origin+'/execute')
                        output=json.loads(browser.evaluate(EXPRESSION))
                    finally:
                        cleanup=browser.close()
                    earlier=control['before_parent']
                    references[engine]=dict(output=output,earlier_execution=earlier,requests=requests,cleanup=cleanup)
                    require(output==OUTPUT and earlier==[True] and cleanup['clean_exit'],(engine,output,earlier,cleanup))
        report['inputs_unchanged']=before==pins()
        require(report['inputs_unchanged'],'Iframe execution inputs changed')
    except Exception as error:
        report['fatal_error']=repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True,exist_ok=True)
        args.output.write_text(json.dumps(report,indent=2)+'\n')
    print(f'{sum(row["correct"] for row in checks)}/{len(checks)} iframe execution checks passed')


if __name__=='__main__':
    main()
