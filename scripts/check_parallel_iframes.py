#!/usr/bin/env python3
"""Check overlapping iframe scripts, guarded publication and early subtree retirement."""

import argparse
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import sys
from threading import Barrier, BrokenBarrierError, Event
import time

sys.dont_write_bytecode = True

from check_session_open import require, server
from mcp_client import McpClient, McpToolError
from reference_browser import ReferenceBrowser

SIBLINGS = ('left', 'right')
EXPECTED = {name: f'{name} ready' for name in SIBLINGS}
STAGGERED_PATHS = sorted(['/staggered', '/slow', '/fast', '/slow.js', '/fast.js'])
SHARED_OUTPUT = '''JSON.stringify(Object.fromEntries(['left', 'right'].map(name => [name,
    document.querySelector('#'+name).contentDocument.querySelector('#result').textContent])))'''


def fixtures(requests, events, *, require_parallel=False, delay=0, stagger_ms=0):
    rendezvous = Barrier(2)
    held = Event()
    release_old = Event()
    late_request = Event()
    release_detach = Event()
    fast_executed = Event()
    events.update(held=held, release_old=release_old, late_request=late_request, overlap=[])

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            path = self.path
            requests.append(dict(path=path, cookie=self.headers.get('Cookie', '')))
            mime = 'text/html; charset=utf-8'
            body, status = '<!doctype html><h1>Replacement</h1>', 200
            if path == '/siblings':
                body = '<!doctype html>' + ''.join(f'<iframe id="{name}" src="/{name}"></iframe>' for name in SIBLINGS)
            elif path == '/staggered':
                body = '<!doctype html><iframe id="right" src="/slow"></iframe><iframe id="left" src="/fast"></iframe>'
            elif path in ('/slow', '/fast'):
                if path == '/slow':
                    if require_parallel:
                        events['fast_executed_before_slow_response'] = fast_executed.wait(1.4)
                    elif stagger_ms:
                        time.sleep(stagger_ms / 1000)
                body = f'<!doctype html><p id="result">waiting</p><script src="{path}.js"></script>'
            elif path in ('/slow.js', '/fast.js'):
                fast = path == '/fast.js'
                response_delay = delay + (stagger_ms if fast else 0)
                if response_delay:
                    time.sleep(response_delay / 1000)
                mime = 'application/javascript'
                text = EXPECTED['left' if fast else 'right']
                body = f'document.querySelector("#result").textContent = {json.dumps(text)};'
                if fast and require_parallel:
                    body += "fetch('/fast-executed');"
            elif path == '/fast-executed':
                fast_executed.set()
            elif path in ('/left', '/right'):
                name = path[1:]
                body = f'<!doctype html><title>{name}</title><p id="result">waiting</p><script src="/{name}.js"></script>'
            elif path in ('/left.js', '/right.js'):
                if require_parallel:
                    try:
                        rendezvous.wait(1.5)
                    except BrokenBarrierError:
                        events['overlap'].append(False)
                    else:
                        events['overlap'].append(True)
                if delay:
                    time.sleep(delay / 1000)
                mime = 'application/javascript'
                body = f'document.querySelector("#result").textContent = {json.dumps(EXPECTED[path[1:-3]])}'
            elif path == '/retire-root':
                body = '<!doctype html><iframe id="outer" src="/retire-middle"></iframe>'
            elif path == '/retire-middle':
                body = '<!doctype html><iframe id="inner" src="/retire-leaf"></iframe>'
            elif path == '/retire-leaf':
                body = "<!doctype html><script>fetch('/held').then(response => response.text()).then(() => fetch('/old-late'))</script>"
            elif path == '/held':
                held.set()
                release_old.wait(5)
                body = 'release'
            elif path == '/old-late':
                late_request.set()
                body = 'old leaf still had network authority'
            elif path == '/replace':
                release_old.set()
                late_request.wait(.5)
            elif path == '/detach-root':
                body = '''<!doctype html><iframe id="old" src="/detach-child"></iframe>
                    <iframe id="survivor" srcdoc="<h1>Survivor</h1>"></iframe>
                    <script>fetch('/detach-signal').then(r => r.text()).then(() => {
                        document.querySelector('#old').remove();
                    })</script>'''
            elif path == '/detach-child':
                body = '<!doctype html><script src="/detach.js"></script>'
            elif path == '/detach-signal':
                release_detach.wait(5)
                body = 'detach'
            elif path == '/detach.js':
                release_detach.set()
                time.sleep(.3)
                mime = 'application/javascript'
                body = 'location.href="/redirect-from-detached"'
            elif path != '/redirect-from-detached':
                body, status = '', 404
            data = body.encode()
            self.send_response(status)
            self.send_header('Content-Type', mime)
            self.send_header('Content-Length', str(len(data)))
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            try:
                self.wfile.write(data)
            except (BrokenPipeError, ConnectionResetError):
                # Retirement may close the owned connection before the held reply.
                pass

    return server(Handler)


def run_rook(binary, origin, requests, events, checks, mode):
    client = McpClient([binary, 'mcp', '--allow-loopback-origin', origin])

    def tool(name, **params):
        return json.loads(client.tool('rook_' + name, params))

    def check(name, actual, expected=True):
        checks.append(dict(name=name, correct=actual == expected, actual=actual, expected=expected))

    def paths():
        return [row['path'] for row in requests]

    def child_session(page, element):
        node = next(node['id'] for node in page['page']['snapshot']['nodes'] if node['attributes'].get('id') == element)
        return next(load['session'] for load in page['iframe_loads'] if load['node'] == node)

    def gone(session):
        try:
            tool('snapshot', session=session)
        except McpToolError as error:
            return 'unknown session' in str(error)
        return False

    try:
        client.initialize()
        output = {}
        if mode in ('all', 'siblings'):
            result = tool('session_create', url=origin+'/siblings')
            for name in SIBLINGS:
                child = child_session(result, name)
                output[name], = json.loads(tool('extract', session=child, selector='#result')['page']['result'])
            check('both iframe startup scripts completed', output, EXPECTED)
            check('blocking sibling script requests overlapped', sorted(events['overlap']), [True, True])
            check('sibling HTTP body graph was requested once', sorted(paths()),
                  sorted(['/siblings', '/left', '/right', '/left.js', '/right.js']))
            tool('session_close', session=result['session'])

        if mode in ('all', 'staggered'):
            start = len(requests)
            result = tool('session_create', url=origin+'/staggered')
            sessions = {name: child_session(result, name) for name in SIBLINGS}
            actual = {
                name: json.loads(tool('extract', session=session, selector='#result')['page']['result'])[0]
                for name, session in sessions.items()
            }
            check('second sibling executes while first sibling document response is held',
                  events.get('fast_executed_before_slow_response'))
            check('early execution preserves both sibling results and document publication order',
                  [actual,[row['session'] for row in result['iframe_loads']]],
                  [EXPECTED,[sessions['right'],sessions['left']]])
            check('staggered sibling execution uses one request per document and script',
                  sorted(paths()[start:]), sorted(STAGGERED_PATHS+['/fast-executed']))
            tool('session_close', session=result['session'])

        if mode in ('all', 'retirement'):
            result = tool('session_create', url=origin+'/retire-root')
            parent, = result['iframe_loads']
            child, = parent['iframe_loads']
            check('old nested frame sent the held request before navigation', events['held'].wait(2))
            root = result['session']
            replaced = tool('navigate', session=root, url=origin+'/replace')
            check('replacement document loaded after held old response released',
                  [replaced['page']['ok'], events['release_old'].is_set()], [True, True])
            check('old leaf cannot start a new fetch while replacement headers are pending',
                  paths().count('/old-late'), 0)
            check('both nested handles are retired on first replacement response',
                  [gone(parent['session']), gone(child['session'])], [True, True])
            tool('session_close', session=root)

        if mode == 'all':
            result = tool('session_create', url=origin+'/detach-root')
            errors = [load['error'] for load in result['iframe_loads'] if 'error' in load]
            check('frame deleted during sibling loading is never published',
                  any('iframe changed while loading' in error for error in errors))
            live = [load['session'] for load in result['iframe_loads'] if 'session' in load]
            require(len(live) == 1, live)
            check('independent sibling still publishes a working document',
                  json.loads(tool('extract', session=live[0], selector='h1')['page']['result']), ['Survivor'])
            check('navigation requested by detached document never hits the network',
                  paths().count('/redirect-from-detached'), 0)
            tool('session_close', session=result['session'])
        return output
    finally:
        client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--references', action='store_true')
    parser.add_argument('--mode', choices=('all', 'siblings', 'retirement', 'staggered'), default='all')
    args = parser.parse_args()
    binary = args.rook.resolve()
    inputs = (Path(__file__), binary, binary.with_name('rook-worker'))

    def pins():
        return {str(path): sha256(path.read_bytes()).hexdigest() for path in inputs}

    before = pins()
    requests, checks, references, events = [], [], {}, {}
    report = dict(input_sha256=before, checks=checks, requests=requests, references=references,
                  generated_utc=datetime.now(timezone.utc).isoformat())
    try:
        with fixtures(requests, events, require_parallel=True) as origin:
            report['rook'] = run_rook(binary, origin, requests, events, checks, args.mode)
        if args.references:
            for engine in ('chrome', 'firefox'):
                hits, context = [], {}
                with fixtures(hits, context, require_parallel=True) as origin:
                    browser = ReferenceBrowser(engine, binary, origin)
                    try:
                        browser.navigate(origin+'/siblings')
                        actual = json.loads(browser.evaluate(SHARED_OUTPUT))
                        require(actual == EXPECTED and context['overlap'] == [True, True],
                                (engine, actual, context['overlap']))
                        browser.navigate(origin+'/staggered')
                        staggered = json.loads(browser.evaluate(SHARED_OUTPUT))
                        require(staggered == EXPECTED and context['fast_executed_before_slow_response'],
                                (engine, staggered, context['fast_executed_before_slow_response']))
                    finally:
                        cleanup = browser.close()
                    require(cleanup['clean_exit'], cleanup)
                    references[engine] = dict(output=actual, requests=hits, overlap=context['overlap'],
                                              staggered_output=staggered,
                                              fast_executed_before_slow_response=context['fast_executed_before_slow_response'],
                                              cleanup=cleanup)
        report['inputs_unchanged'] = before == pins()
        require(report['inputs_unchanged'] and all(row['correct'] for row in checks),
                [row for row in checks if not row['correct']])
    except Exception as error:
        report['fatal_error'] = repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + '\n')
    print(f'{len(checks)} parallel iframe checks passed')


if __name__ == '__main__':
    main()
