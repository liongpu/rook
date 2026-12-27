#!/usr/bin/env python3
"""Check the initial navigation through the native session.create entry points."""

import argparse
from contextlib import ExitStack, contextmanager
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import sys
import threading
import time

import psutil

sys.dont_write_bytecode = True

from mcp_client import McpClient, McpToolError
from benchmark_browsers import descendants

ROOT = Path(__file__).resolve().parents[1]
MDN = 'https://developer.mozilla.org/en-US/docs/Web/API/Intersection_Observer_API'


def require(condition, details):
    if not condition:
        raise RuntimeError(details)


@contextmanager
def server(handler):
    http = ThreadingHTTPServer(('127.0.0.1', 0), handler)
    thread = threading.Thread(target=http.serve_forever)
    thread.start()
    try:
        yield f'http://127.0.0.1:{http.server_port}'
    finally:
        http.shutdown()
        http.server_close()
        thread.join()


def ref(page, element):
    return next(node['ref'] for node in page['page']['snapshot']['nodes']
                if node['attributes'].get('id') == element)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--live', action='store_true')
    args = parser.parse_args()
    binary = args.rook.resolve()
    worker = binary.with_name('rook-worker')
    sources = [Path(__file__), ROOT/'scripts/mcp_client.py', ROOT/'scripts/benchmark_browsers.py', binary, worker,
               *(ROOT/'crates/rook-cli/src'/name for name in ('agent.rs', 'mcp.rs', 'worker.rs', 'resources.rs'))]

    def pins():
        return {str(path): sha256(path.read_bytes()).hexdigest() for path in sources}

    before = pins()
    requests, denied_requests, checks = [], [], []
    client = None

    def siblings():
        require(client.proc.poll() is None, 'MCP broker exited during worker observation')
        children = []
        for child in descendants(client.proc.pid):
            try:
                if Path(child.exe()) == worker and child.status() != psutil.STATUS_ZOMBIE:
                    children.append((child.pid, child.create_time()))
            except psutil.NoSuchProcess:
                continue
        return sorted(children)

    def check(name, actual, expected=True):
        require(actual == expected, (name, actual, expected))
        checks.append(dict(name=name, correct=True, actual=actual, expected=expected))

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def reply(self, status, body=b'', mime='text/html; charset=utf-8', headers=()):
            self.send_response(status)
            self.send_header('Content-Type', mime)
            self.send_header('Content-Length', str(len(body)))
            for key, value in headers:
                self.send_header(key, value)
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            observed = []
            if self.path in ('/redirect', '/root', '/mime'):
                deadline = time.monotonic() + 2
                while not observed and time.monotonic() < deadline:
                    observed = siblings()
                    if not observed:
                        time.sleep(.002)
            requests.append(dict(path=self.path, cookie=self.headers.get('Cookie', ''), workers=observed))
            if self.path == '/redirect':
                self.reply(302, headers=[('Location', '/root'), ('Set-Cookie', 'redirect=yes; Path=/')])
            elif self.path == '/root':
                self.reply(200, b'<title>First page</title><input id="entry"><p id="text">Initial</p>'
                           b'<script src="/first.js"></script><noscript>No scripts</noscript>',
                           headers=[('Set-Cookie', 'header=yes; Path=/; HttpOnly')])
            elif self.path == '/first.js':
                self.reply(200, b'document.querySelector("#text").textContent="Ready";'
                           b'localStorage.setItem("private","first");document.cookie="page=yes; Path=/";',
                           mime='text/javascript')
            elif self.path == '/mime':
                self.reply(200, b'rejected', mime='application/octet-stream')
            elif self.path == '/blocked':
                self.reply(302, headers=[('Location', denied_origin + '/unexpected')])
            elif self.path == '/go':
                self.reply(200, b'<script>location.href="/next"</script>')
            elif self.path == '/loop':
                self.reply(200, b'<script>location.href="/loop"</script>')
            elif self.path == '/next':
                self.reply(200, b'<title>Second page</title><p id="out">Next page</p>')
            else:
                self.reply(404)

    class DeniedHandler(Handler):
        def do_GET(self):
            denied_requests.append(self.path)
            self.reply(200, b'Unexpected private destination')

    with ExitStack() as stack:
        denied_origin = stack.enter_context(server(DeniedHandler))
        origin = stack.enter_context(server(Handler))
        client = McpClient([binary, 'mcp', '--allow-loopback-origin', origin])
        stack.callback(client.close)

        def tool(name, **params):
            return json.loads(client.tool('rook_' + name, params))

        def rejected(message, name='session_create', **params):
            try:
                tool(name, **params)
            except McpToolError as error:
                payload = json.loads(str(error).split(': ', 1)[1])
                body = json.loads(payload['content'][0]['text'])
                require(set(body) == {'error'} and message in body['error'], body)
                return body['error']
            raise RuntimeError(f'{name} succeeded unexpectedly')

        catalog = client.initialize()['tools']
        create = next(tool for tool in catalog if tool['name'] == 'rook_session_create')['inputSchema']
        check('URL and snapshot option are advertised',
              [create['required'], create['properties']['url']['type'], create['properties']['capture_snapshot']['default']],
              [[], ['string', 'null'], True])
        blank = tool('session_create', url=None)
        check('null URL returns the existing empty session response', sorted(blank), ['session'])
        rejected('navigate or load', 'snapshot', session=blank['session'])
        check('empty session has no worker before or after page action rejection', siblings(), [])
        tool('session_close', session=blank['session'])
        check('empty session performed no HTTP', list(requests), [])

        first = tool('session_create', url=origin+'/redirect')
        first_session = first['session']
        first_ref = ref(first, 'entry')
        first_text = next(node['text'] for node in first['page']['snapshot']['nodes']
                          if node['attributes'].get('id') == 'text')
        check('initial redirect loads a real page and executes its script',
              [first['document'], first['page']['url'], first['page']['http_status'], first_text],
              [1, origin+'/root', 200, 'Ready'])
        recorded = list(requests)
        check('guarded worker exists before the first response and persists through redirect',
              len(recorded) == 3 and len(recorded[0]['workers']) == 1
              and recorded[0]['workers'] == recorded[1]['workers'] == siblings())
        check('redirect and response cookies reach the next eligible requests',
              [sorted(row['cookie'].split('; ')) for row in recorded],
              [[''], ['redirect=yes'], ['header=yes', 'redirect=yes']])

        second = tool('session_create', url=origin+'/go', capture_snapshot=False)
        second_session = second['session']
        check('snapshot opt-out persists across a script-triggered navigation',
              [second['document'], second['page']['url'], second['navigations'], second['page'].get('snapshot')],
              [2, origin+'/next', [origin+'/next'], None])
        script = 'JSON.stringify([document.cookie,localStorage.getItem("private")])'
        check('fresh same-origin session has no prior cookies or storage',
              json.loads(tool('evaluate', session=second_session, source=script)['page']['result']), ['', None])
        rejected('foreign reference', 'fill', session=second_session, ref=first_ref, value='foreign')
        check('fresh snapshot keeps native ref actions available',
              ref(tool('snapshot', session=second_session), 'out').startswith(second_session+':'))
        filled = tool('fill', session=first_session, ref=first_ref, value='Rook')
        check('initial native refs can act in their session', any(node.get('value') == 'Rook'
              for node in filled['page']['snapshot']['nodes']))
        rejected('stale or foreign reference', 'fill', session=first_session, ref=first_ref, value='Stale')
        check('first session retains its own visible cookies and storage',
              json.loads(tool('evaluate', session=first_session, source=script)['page']['result']),
              ['redirect=yes; page=yes', 'first'])

        before_disabled = len(requests)
        disabled = tool('session_create', url=origin+'/root', scripting_enabled=False)
        check('scripting flag controls HTML and prevents external script request',
              ['No scripts' in disabled['page']['snapshot']['text'],
               [row['path'] for row in requests[before_disabled:]]], [True, ['/root']])
        tool('session_close', session=disabled['session'])

        live_workers = siblings()
        for destination, error in [('file:///tmp/rook-owned-fixture.html', 'only HTTP/HTTPS'),
                                   ('http://127.0.0.1/rook-denied', 'network policy blocked'),
                                   (origin+'/mime', 'media type not supported'),
                                   (origin+'/blocked', 'public navigation port is not allowed'),
                                   (origin+'/loop', 'navigation chain limit')]:
            rejected(error, url=destination)
            check('failed initial navigation reaps only its new worker: '+error, siblings(), live_workers)
        check('redirect to other loopback origin was never sent', denied_requests, [])

        third = tool('session_create', url=origin+'/next')['session']
        fourth = tool('session_create', url=origin+'/next')['session']
        request_count = len(requests)
        rejected('session limit exceeded', url=origin+'/next')
        check('failed navigation releases slot and cap rejects before HTTP',
              [len(siblings()), len(requests)], [4, request_count])
        for name in (second_session, fourth, third, first_session):
            check('explicit session close '+name.rsplit('-', 1)[-1], tool('session_close', session=name)['closed'], name)
        check('all MCP workers naturally reaped', siblings(), [])

        first_blank = tool('session_create', scripting_enabled=False)['session']
        empty_slots = [tool('session_create')['session'] for _ in range(3)]
        before_empty = len(requests)
        check('four empty sessions have no worker', siblings(), [])
        rejected('session limit exceeded', url=origin+'/next')
        rejected('HTML byte limit exceeded', 'load', session=first_blank, html='x'*(256*1024+1))
        check('empty sessions count against capacity and rejected actions did not start work',
              [siblings(), len(requests)], [[], before_empty])
        loaded = tool('load', session=first_blank, html='<title>Owned</title><input id="local">')
        owner_ref = ref(loaded, 'local')
        only_worker = siblings()
        check('first inline load starts exactly one worker in the original session',
              [loaded['session'], loaded['page']['snapshot']['title'], len(only_worker)],
              [first_blank, 'Owned', 1])
        rejected('stale or foreign reference', 'fill', session=empty_slots[0], ref=owner_ref, value='foreign')
        navigated = tool('navigate', session=empty_slots[0], url=origin+'/root')
        two_workers = siblings()
        status = next(node['text'] for node in navigated['page']['snapshot']['nodes']
                      if node['attributes'].get('id') == 'text')
        check('first explicit navigation starts a separate worker and runs its own scripts',
              [navigated['session'], len(two_workers), set(only_worker) < set(two_workers),
               status], [empty_slots[0], 2, True, 'Ready'])
        check('separate first loads retain their own document and scripting mode',
              tool('snapshot', session=first_blank)['page']['snapshot']['title'], 'Owned')
        for sid in reversed(empty_slots):
            tool('session_close', session=sid)
        check('closing inactive and active siblings preserves the survivor', siblings(), only_worker)
        tool('session_close', session=first_blank)
        check('deferred workers reaped on close', siblings(), [])

        agent_call = json.dumps(dict(id=1, method='session.create', params={'url': origin+'/next'}))+'\n'
        completed = subprocess.run([binary, 'agent', '--allow-loopback-origin', origin], input=agent_call,
                                   capture_output=True, text=True, check=True, timeout=10)
        native = json.loads(completed.stdout)
        check('native NDJSON supports the same first-page response',
              [native['ok'], native['result']['page']['snapshot']['text']], [True, 'Next page'])

    public = None
    if args.live:
        with ExitStack() as stack:
            client = McpClient([binary, 'mcp'])
            stack.callback(client.close)
            client.initialize()
            first = tool('session_create', url=MDN, capture_snapshot=False)
            session = first['session']
            headings = json.loads(tool('extract', session=session, selector='h1')['page']['result'])
            check('public HTTPS MDN first page and native heading extraction',
                  [first['page']['http_status'], headings], [200, ['Intersection Observer API']])
            tool('session_close', session=session)
            check('public HTTPS worker naturally reaped', siblings(), [])
            public = dict(url=first['page']['url'], title=headings[0], status=first['page']['http_status'])

    require(pins() == before, 'Session-open inputs changed')
    report = dict(generated_utc=datetime.now(timezone.utc).isoformat(), input_sha256=before, inputs_unchanged=True,
                  results=checks, http_requests=requests, denied_requests=denied_requests, public=public)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2)+'\n')
    print(f'{len(checks)} native session-open checks passed')


if __name__ == '__main__':
    main()
