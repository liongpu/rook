#!/usr/bin/env python3
"""Verify real child navigation, document history and broker authority."""

import argparse
from contextlib import ExitStack
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import sys
import time
from urllib.parse import urlsplit

sys.dont_write_bytecode = True

from check_iframe_open import LIVE_CHILD, frame
from check_session_open import ref, require, server
from mcp_client import McpClient, McpToolError
from reference_browser import ReferenceBrowser

HOME = '''<title>Frame Home</title><base href="/docs/" target="_parent">
<h1>Frame Home</h1><a id="next" href="redirect" target="_self">Read next</a>
<a id="escape" href="/unexpected">Inherited target</a>
<a id="top" href="/unexpected" target="_top">Top target</a>
<a id="new" href="/unexpected" target="_blank">New window</a>
<a id="remote" href="/cross" target="_self">Other origin</a>
<a id="denied" href="/denied" target="_self">Denied</a>
<a id="slow" href="/slow" target="_self">Slow</a>
<a id="live" href="__LIVE_CHILD__" target="_self">Example Domain</a>
<form method="post" action="submit" target="_self">
  <input name="term" id="entry"><button id="send">Send</button>
</form>
<form action="/query" target="_self">
  <input name="term" value="Rook"><button id="get">Search</button>
</form>'''.replace('__LIVE_CHILD__', LIVE_CHILD)
EXPECTED = [['/landing', 'Frame Landing', 'Landing ready'], ['/shell', '/home']]


def fixtures(requests, ports, *, delay=0):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def reply(self, body='', headers=(), status=200):
            data = ('<!doctype html>' + body).encode() if body else b''
            self.send_response(status)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Cache-Control', 'no-store')
            self.send_header('Content-Length', str(len(data)))
            for key, value in headers:
                self.send_header(key, value)
            self.end_headers()
            self.wfile.write(data)

        def record(self, body=''):
            requests.append(dict(method=self.command, path=self.path,
                                 cookie=self.headers.get('Cookie', ''),
                                 origin=self.headers.get('Origin'), body=body))

        def do_POST(self):
            length = int(self.headers.get('Content-Length', '0'))
            if not 0 <= length <= 4096:
                self.send_error(413)
                return
            self.record(self.rfile.read(length).decode())
            if self.path == '/docs/submit':
                self.reply(headers=[('Location', '/receipt')], status=303)
            else:
                self.reply(status=404)

        def do_GET(self):
            self.record()
            path = urlsplit(self.path).path
            if path in ('/shell', '/shell-secured', '/shell-sandboxed', '/shell-form-csp'):
                headers = []
                if 'security' in ports:
                    headers.append(('Set-Cookie', 'parent_only=one; Path=/'))
                src = '/home'
                if path == '/shell-secured':
                    headers.append(('Content-Security-Policy', "frame-src 'self'"))
                if path == '/shell-form-csp':
                    src = '/home-form-csp'
                sandbox = 'sandbox="allow-scripts"' if path == '/shell-sandboxed' else ''
                self.reply('<title>Parent</title><h1 id="owner">Parent</h1>' + frame(src, sandbox), headers)
            elif path in ('/home', '/home-form-csp'):
                headers = []
                if 'security' in ports:
                    headers.append(('Set-Cookie', 'child_only=ignored; Path=/'))
                if path == '/home-form-csp':
                    headers.append(('Content-Security-Policy', "form-action 'none'"))
                self.reply(HOME, headers)
            elif path == '/docs/redirect':
                if delay:
                    time.sleep(delay / 1000)
                self.reply(headers=[('Location', '/landing')], status=302)
            elif path == '/landing':
                if delay:
                    time.sleep(delay / 1000)
                self.reply('<title>Frame Landing</title><h1 id="result">Landing ready</h1>')
            elif path == '/receipt':
                self.reply('<title>Receipt</title><h1 id="result">Posted</h1>')
            elif path == '/query':
                self.reply('<title>Query</title><h1 id="result">Queried</h1>')
            elif path == '/cross':
                self.reply(headers=[('Location', ports['secondary'] + '/cross-hit')], status=302)
            elif path == '/cross-hit':
                self.reply('<title>Other origin</title><h1 id="result">Other origin</h1>')
            elif path == '/denied':
                self.reply('<script>location.href="/unexpected"</script>', [('X-Frame-Options', 'DENY')])
            elif path == '/slow':
                time.sleep(.65)
                self.reply('<title>Slow frame</title><h1 id="result">Slow ready</h1>')
            else:
                self.reply(status=404)
    return server(Handler)


def run_references(binary, origin):
    results = {}
    for engine in ('chrome', 'firefox'):
        browser = ReferenceBrowser(engine, binary, origin)
        try:
            browser.navigate(origin + '/shell')
            browser.evaluate('document.querySelector("iframe").contentDocument.getElementById("next").click()')
            deadline = time.monotonic() + 5
            value = None
            while time.monotonic() < deadline:
                value = json.loads(browser.evaluate('''JSON.stringify((() => {
                    const frame = document.querySelector('iframe');
                    const child = frame.contentDocument;
                    return [[child.location.pathname, child.title, child.querySelector('h1')?.textContent],
                            [location.pathname, frame.getAttribute('src')]];
                })())'''))
                if value == EXPECTED:
                    break
                time.sleep(.02)
            require(value == EXPECTED, (engine, value, EXPECTED))
            results[engine] = dict(output=value, server=browser.metadata)
        finally:
            cleanup = browser.close()
            require(cleanup['clean_exit'], cleanup)
        results[engine]['cleanup'] = cleanup
    return results


def run_rook(binary, origin, secondary, requests, checks, live):
    client = McpClient([binary, 'mcp', '--allow-loopback-origin', origin, '--allow-loopback-origin', secondary])

    def tool(name, **params):
        return json.loads(client.tool('rook_' + name, params))

    def check(name, actual, expected):
        require(actual == expected, (name, actual, expected))
        checks.append(dict(name=name, correct=True, actual=actual, expected=expected))

    def rejected(name, fragment, **params):
        try:
            tool(name, **params)
        except McpToolError as error:
            require(fragment in str(error), (fragment, str(error)))
            return True
        raise RuntimeError(f'{name} unexpectedly succeeded')

    def evaluate(session, source):
        value = tool('evaluate', session=session, source=source, capture_snapshot=False)
        return json.loads(value['page']['result'])

    try:
        client.initialize()
        parent = tool('session_create', url=origin + '/shell', automatic_frames=False)
        owner = parent['session']

        def open_child(path):
            parent = tool('navigate', session=owner, url=origin + path)
            return tool('open_frame', session=owner, ref=ref(parent, 'target'))

        def click(page, element):
            return tool('click', session=page['session'], ref=ref(page, element))

        start = tool('open_frame', session=owner, ref=ref(parent, 'target'))
        child = start['session']
        check('attached HTTP history starts at the opened document',
              tool('history', session=child)['history'], dict(length=1, index=0, available_deltas=[]))
        check('parent has isolated cookie', evaluate(owner, 'JSON.stringify(document.cookie)'), 'parent_only=one')
        tool('evaluate', session=child, source='globalThis.previousRealm = true', capture_snapshot=False)
        latest = tool('snapshot', session=child)
        for target in ('escape', 'top', 'new'):
            outcome = click(latest, target)
            check('unsupported target ' + target, [outcome['document'], outcome['navigations']],
                  [start['document'], []])
            latest = outcome
        result = click(latest, 'next')
        check('relative link resolves native base and follows HTTP redirect',
              [result['session'], result['page']['url'], result['navigations']],
              [child, origin + '/landing', [origin + '/docs/redirect']])
        output = [evaluate(child, 'JSON.stringify([location.pathname,document.title,document.querySelector("h1").textContent])'),
                  evaluate(owner, 'JSON.stringify([location.pathname,document.querySelector("iframe").getAttribute("src")])')]
        check('shared child navigation output', output, EXPECTED)
        check('new child document has new realm and no cookie or storage grant',
              evaluate(child, '''JSON.stringify([typeof previousRealm,
                  ...[() => document.cookie, () => localStorage.length].map(get => {
                    try { return get(); } catch (e) { return e.name; }
                  })])'''), ['undefined', 'SecurityError', 'SecurityError'])
        check('parent retained independent history', tool('history', session=owner)['history'],
              dict(length=1, index=0, available_deltas=[]))
        check('pre-navigation child ref expired',
              rejected('click', 'stale or foreign reference', session=child, ref=ref(latest, 'next')), True)

        back = tool('history', session=child, delta=-1)
        check('child history reopens first HTTP document', [back['page']['url'], back['history']['index']],
              [origin + '/home', 0])
        ahead = tool('history', session=child, delta=1, capture_snapshot=False)
        check('child forward history snapshot opt-out',
              [ahead['page']['url'], 'snapshot' in ahead['page'], ahead['history']['index']],
              [origin + '/landing', False, 1])
        check('page-requested Location navigation stays attached',
              tool('evaluate', session=child, source='location.href="/home"')['page']['url'], origin + '/home')

        current = tool('snapshot', session=child)
        form = tool('fill', session=child, ref=ref(current, 'entry'), value='Rook test')
        receipt = click(form, 'send')
        check('child POST follows 303 into receipt',
              [receipt['page']['url'], receipt['page']['snapshot']['title']],
              [origin + '/receipt', 'Receipt'])
        check('credential-free POST and redirected GET', requests[-2:], [
            dict(method='POST', path='/docs/submit', cookie='', origin=origin, body='term=Rook+test'),
            dict(method='GET', path='/receipt', cookie='', origin=None, body='')])
        check('post-return history entry is explicitly unavailable',
              tool('history', session=child)['history']['available_deltas'], [-3, -2, -1])
        tool('history', session=child, delta=-1)
        check('history cannot replay a POST',
              rejected('history', 'cannot be reopened by GET', session=child, delta=1), True)
        query = click(tool('snapshot', session=child), 'get')
        check('child GET form survives as its own document',
              query['page']['url'], origin + '/query?term=Rook')

        secured = open_child('/shell-secured')
        check('parent CSP blocks child redirect across origins', rejected(
              'click', 'parent CSP blocked iframe URL', session=secured['session'], ref=ref(secured, 'remote')), True)
        check('CSP-blocked destination saw zero requests', sum(r['path'] == '/cross-hit' for r in requests), 0)
        check('blocked navigation retired old child realm', rejected(
              'snapshot', 'navigate or load before page actions', session=secured['session']), True)
        recovered = tool('navigate', session=secured['session'], url=origin + '/home')
        check('explicit navigation recovers blocked child', recovered['page']['url'], origin + '/home')
        check('destination XFO stays enforced on next document', rejected(
              'click', 'X-Frame-Options', session=secured['session'], ref=ref(recovered, 'denied')), True)

        free = open_child('/shell')
        other = click(free, 'remote')
        check('allowed cross-origin child redirect remains attached',
              [other['page']['url'], other['session']], [secondary + '/cross-hit', free['session']])
        check('embedded navigation omits cookies on every request',
              [row for row in requests if row['path'] != '/shell' and row['path'].startswith(
                  ('/home', '/docs/', '/landing', '/cross', '/denied', '/receipt', '/query')) and row['cookie']], [])

        for path in ('/shell-sandboxed', '/shell-form-csp'):
            restricted = open_child(path)
            before = sum(row['method'] == 'POST' for row in requests)
            check(path + ' blocks form before network', rejected(
                  'click', 'form navigation blocked', session=restricted['session'], ref=ref(restricted, 'send')), True)
            check(path + ' sends no POST', sum(row['method'] == 'POST' for row in requests), before)

        doomed = open_child('/shell')
        evaluate(owner, 'setTimeout(() => document.querySelector("iframe").remove(), 300); JSON.stringify(true)')
        check('owner removal during fetch discards pending child document', rejected(
              'click', 'stale iframe session', session=doomed['session'], ref=ref(doomed, 'slow')), True)
        check('slow request started before removal', sum(row['path'] == '/slow' for row in requests), 1)
        check('detached child is reaped', rejected('snapshot', 'unknown session', session=doomed['session']), True)
        check('unavailable contexts and denied remote scripts requested no escape',
              sum(row['path'] == '/unexpected' for row in requests), 0)

        live_result = None
        if live:
            public = click(open_child('/shell'), 'live')
            check('read-only public HTTPS click within an iframe',
                  [public['page']['url'], public['page']['http_status'], public['page']['snapshot']['title']],
                  [LIVE_CHILD, 200, 'Example Domain'])
            live_result = public['page']['url']
        return dict(output=output, live=live_result)
    finally:
        client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--references', action='store_true')
    parser.add_argument('--live', action='store_true')
    args = parser.parse_args()
    binary = args.rook.resolve()
    tracked = (Path(__file__), binary, binary.with_name('rook-worker'))

    def pins():
        return {str(path): sha256(path.read_bytes()).hexdigest() for path in tracked}

    checks, requests = [], []
    before = pins()
    record = dict(generated_utc=datetime.now(timezone.utc).isoformat(), input_sha256=before,
                  requests=requests, checks=checks)
    try:
        with ExitStack() as stack:
            ports = dict(security=True)
            origin = stack.enter_context(fixtures(requests, ports))
            secondary = ports['secondary'] = stack.enter_context(fixtures(requests, ports))
            record['rook'] = run_rook(binary, origin, secondary, requests, checks, args.live)
            if args.references:
                reference = stack.enter_context(fixtures([], {}))
                record['references'] = run_references(binary, reference)
        record['inputs_unchanged'] = before == pins()
        require(record['inputs_unchanged'], 'Input drifted during iframe navigation checks')
    except Exception as error:
        record['fatal_error'] = repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(record, indent=2) + '\n')
    print(f'{len(checks)} iframe navigation checks passed')


if __name__ == '__main__':
    main()
