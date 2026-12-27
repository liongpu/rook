#!/usr/bin/env python3
"""Exercise eager iframe loading while an owned HTTP stylesheet is outstanding."""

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

OUTPUT = dict(parent='rgb(13, 24, 35)', child='Child script ready')
PATHS = sorted(['/stylesheet', '/parent.css', '/child', '/child.js'])
EXPRESSION = """JSON.stringify({parent:getComputedStyle(document.querySelector('#parent')).color,
    child:document.querySelector('#target').contentDocument.querySelector('h1').textContent})"""


def fixtures(requests, observations, *, rendezvous=False, delay=0):
    child_script = Event()
    child_document = Event()
    old_fetch = Event()
    replacement = Event()
    release_old = Event()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            path = self.path
            requests.append(dict(path=path, cookie=self.headers.get('Cookie', '')))
            mime, body, cookie = 'text/html; charset=utf-8', '', None
            if path == '/stylesheet':
                body = """<!doctype html><p id="parent">Parent</p>
                    <script>
                    globalThis.trace=[];
                    addEventListener('load',()=>trace.push('window'));
                    </script>
                    <iframe id="target" width="180" src="/child" onload="trace.push('child')"></iframe>
                    <link rel="stylesheet" href="/parent.css">"""
                if rendezvous:
                    cookie = 'owner=seed; Path=/'
            elif path == '/head':
                body = """<!doctype html><head><link rel="stylesheet" href="/parent.css"></head>
                    <body><p id="parent">waiting</p>
                    <iframe id="target" width="180" src="/child"></iframe>
                    <script>document.querySelector('#parent').textContent='Parser resumed'</script>"""
            elif path == '/child':
                child_document.set()
                if rendezvous:
                    # Let the owner enter its native wait before the body becomes available.
                    time.sleep(.12)
                body = '<!doctype html><h1>waiting</h1><script src="/child.js"></script>'
                if rendezvous:
                    cookie = 'child=reject; Path=/'
            elif path == '/child.js':
                time.sleep(delay / 1000)
                mime = 'application/javascript'
                body = """document.querySelector('h1').textContent='Child script ready';
                    globalThis.initialWidth=innerWidth;
                    try{globalThis.initialCookie=document.cookie}
                    catch(error){globalThis.initialCookie=error.name}"""
                if rendezvous:
                    body += "; fetch('/child-executed')"
            elif path == '/parent.css':
                if rendezvous:
                    observations['child_executed_while_sheet_pending'] = child_script.wait(1.5)
                    observations['child_requested_while_sheet_pending'] = child_document.is_set()
                time.sleep(delay / 1000)
                mime, body = 'text/css', '#target {width:260px} #parent {color:rgb(13,24,35)}'
            elif path == '/child-executed':
                child_script.set()
            elif path == '/replace':
                body = """<!doctype html><body><script>
                    setTimeout(()=>document.querySelector('#target').src='/replacement',420);
                    </script><iframe id="target" src="/old"></iframe>
                    <link rel="stylesheet" href="/replace.css">"""
            elif path == '/old':
                body = """<!doctype html><script>
                    fetch('/held').then(r=>r.text()).then(()=>fetch('/forbidden'))
                    </script>"""
            elif path == '/held':
                old_fetch.set()
                release_old.wait(4)
            elif path == '/replace.css':
                observations['replacement_executed_while_sheet_pending'] = replacement.wait(1.5)
                release_old.set()
                time.sleep(.12)
                mime = 'text/css'
            elif path == '/replacement':
                observations['old_fetch_at_replacement'] = old_fetch.is_set()
                release_old.set()
                body = """<!doctype html><h1>Replacement</h1>
                    <script>fetch('/replacement-executed')</script>"""
            elif path == '/replacement-executed':
                replacement.set()
            elif path == '/transition':
                body = """<!doctype html><p id="parent">waiting</p>
                    <link rel="stylesheet" href="/brief.css"><script src="/after.css.js"></script>"""
            elif path == '/after.css.js':
                mime, body = 'application/javascript', "document.querySelector('#parent').textContent='Parser resumed'"
            elif path == '/brief.css':
                time.sleep(.08)
                mime = 'text/css'
            elif path == '/live':
                body = f"""<!doctype html><iframe id="target" src="{LIVE_CHILD}"></iframe>
                    <link rel="stylesheet" href="/brief.css">"""
            payload = body.encode()
            self.send_response(200)
            self.send_header('Content-Type', mime)
            self.send_header('Content-Length', str(len(payload)))
            self.send_header('Cache-Control', 'no-store')
            if cookie:
                self.send_header('Set-Cookie', cookie)
            self.end_headers()
            try:
                self.wfile.write(payload)
            except (BrokenPipeError, ConnectionResetError):
                pass

    return server(Handler)


def run_rook(binary, checks, transcripts, *, baseline, live):
    def check(name, actual, expected=True):
        checks.append(dict(name=name, actual=actual, expected=expected, correct=actual == expected))
        if not baseline:
            require(actual == expected, (name, actual, expected))

    def run(path, verify):
        requests, observations = [], {}
        with fixtures(requests, observations, rendezvous=True) as origin:
            client = McpClient([binary, 'mcp', '--allow-loopback-origin', origin])
            try:
                client.initialize()

                def tool(name, **params):
                    return json.loads(client.tool('rook_' + name, params))

                started = time.monotonic()
                page = tool('session_create', url=origin + path)
                elapsed_ms = round((time.monotonic() - started) * 1000, 3)
                transcripts[path] = dict(requests=requests, observations=observations,
                                         session_create_ms=elapsed_ms)
                verify(page, tool, requests, observations)
            finally:
                client.close()

    def evaluate(tool, session, source):
        return tool('evaluate', session=session, source=source, capture_snapshot=False)['page']['result']

    def child_session(page):
        child, = page['iframe_loads']
        return child['session']

    def stylesheet(page, tool, requests, observations):
        child = child_session(page)
        root = page['session']
        actual = dict(
            parent=evaluate(tool, root, "getComputedStyle(document.querySelector('#parent')).color"),
            child=evaluate(tool, child, "document.querySelector('h1').textContent"),
        )
        check('stylesheet and child script both visible to the AI', actual, OUTPUT)
        check('child document requested before the parent CSS response',
              observations['child_requested_while_sheet_pending'])
        check('child JavaScript executed before the parent CSS response',
              observations['child_executed_while_sheet_pending'])
        check('child iframe load precedes parent window load', json.loads(evaluate(tool, root, 'JSON.stringify(trace)')),
              ['child', 'window'])
        check('child viewport is updated after the parent stylesheet arrives',
              json.loads(evaluate(tool, child, 'JSON.stringify([initialWidth,innerWidth])')), [180, 260])
        check('child never receives an owner cookie or a storage grant',
              [evaluate(tool, root, 'document.cookie'), evaluate(tool, child, 'initialCookie'),
               [row['cookie'] for row in requests if row['path'] in ('/child', '/child.js')]],
              ['owner=seed', 'SecurityError', ['', '']])
        check('early document and script are fetched exactly once',
              sorted(row['path'] for row in requests), sorted(PATHS + ['/child-executed']))

    def head_stylesheet(page, tool, _requests, observations):
        check('a head stylesheet can hold a parser script while the child runs',
              [observations['child_executed_while_sheet_pending'],
               evaluate(tool, page['session'], "document.querySelector('#parent').textContent"),
               evaluate(tool, child_session(page), "document.querySelector('h1').textContent")],
              [True, 'Parser resumed', 'Child script ready'])

    def replaced(page, tool, requests, observations):
        check('changing src during the CSS wait admits the new child without waiting for CSS',
              [observations['replacement_executed_while_sheet_pending'],
               evaluate(tool, child_session(page), "document.querySelector('h1').textContent")],
              [True, 'Replacement'])
        check('revocation stops the old child from processing its held network response',
              [observations['old_fetch_at_replacement'], sum(row['path'] == '/held' for row in requests),
               sum(row['path'] == '/forbidden' for row in requests)], [True, 1, 0])

    def transition(page, tool, requests, _observations):
        check('a classic script yielded after the async CSS response resumes exactly once',
              [evaluate(tool, page['session'], "document.querySelector('#parent').textContent"),
               sum(row['path'] == '/after.css.js' for row in requests)], ['Parser resumed', 1])

    def public(page, tool, _requests, _observations):
        child = tool('snapshot', session=child_session(page))['page']
        check('the public HTTPS child still loads through the isolated broker',
              [child['url'], child['snapshot']['title']], [LIVE_CHILD, 'Example Domain'])

    run('/stylesheet', stylesheet)
    if not baseline:
        run('/head', head_stylesheet)
        run('/replace', replaced)
        run('/transition', transition)
        if live:
            run('/live', public)


def references(binary):
    results = {}
    for engine in ('chrome', 'firefox'):
        requests, observations = [], {}
        with fixtures(requests, observations, rendezvous=True) as origin:
            browser = ReferenceBrowser(engine, binary, origin)
            try:
                browser.navigate(origin + '/stylesheet')
                output = json.loads(browser.evaluate(EXPRESSION))
                lifecycle = json.loads(browser.evaluate('JSON.stringify(trace)'))
                server_version = browser.metadata
            finally:
                cleanup = browser.close()
        results[engine] = dict(output=output, lifecycle=lifecycle, observations=observations,
                               requests=requests, cleanup=cleanup, server=server_version)
        require(output == OUTPUT and lifecycle == ['child', 'window'] and cleanup['clean_exit']
                and observations['child_requested_while_sheet_pending'],
                (engine, results[engine]))
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--references', action='store_true')
    parser.add_argument('--references-only', action='store_true')
    parser.add_argument('--live', action='store_true')
    parser.add_argument('--baseline', action='store_true')
    args = parser.parse_args()
    binary = args.rook.resolve()

    def pins():
        return {str(p): sha256(p.read_bytes()).hexdigest() for p in
                (Path(__file__).resolve(), binary, binary.with_name('rook-worker'))}

    before = pins()
    checks = []
    report = dict(input_sha256=before, generated_utc=datetime.now(timezone.utc).isoformat(),
                  checks=checks)
    try:
        if not args.references_only:
            report['requests'] = {}
            run_rook(binary, checks, report['requests'], baseline=args.baseline, live=args.live)
            report['rook'] = {'output': checks[0]['actual']}
        if args.references or args.references_only:
            report['references'] = references(binary)
        report['inputs_unchanged'] = before == pins()
        require(report['inputs_unchanged'], 'Stylesheet inputs changed')
    except Exception as error:
        report['fatal_error'] = repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + '\n')
    if checks:
        print(f'{sum(row["correct"] for row in checks)}/{len(checks)} iframe stylesheet checks passed')
    print({engine: values['observations'] for engine, values in report.get('references', {}).items()})


if __name__ == '__main__':
    main()
