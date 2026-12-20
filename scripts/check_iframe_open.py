#!/usr/bin/env python3
"""Exercise isolated iframe sessions with owned content and browser references."""

import argparse
from contextlib import ExitStack
from datetime import datetime, timezone
from hashlib import sha256
from html import escape
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import sys
import time

import psutil

sys.dont_write_bytecode = True

from check_session_open import ref, require, server
from mcp_client import McpClient, McpToolError
from reference_browser import ReferenceBrowser

LIVE_CHILD = 'https://example.com/'
LIVE_DENIED = 'https://www.iana.org/help/example-domains'
WORKFLOW = ['Frame document', 240, 90, 'AI: Rook']
CHILD = '''<title>Frame document</title><h1>Frame document</h1><input id="entry">
<button id="submit" type="button">Apply</button><p id="result">Initial</p>
<script>
document.querySelector("#result").textContent = "Ready";
document.querySelector("#submit").addEventListener("click", () => {
  document.querySelector("#result").textContent = "AI: " + document.querySelector("#entry").value;
});
</script>'''


def frame(src='', extra=''):
    return (f'<iframe id="target" src="{escape(src, quote=True)}" '
            f'width="240" height="90" {extra}></iframe>')


def fixtures(requests, origins, *, benchmark_delay=None, observe_worker=None):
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

        def do_GET(self):
            requests.append((self.server.server_port, self.path, self.headers.get('Cookie', '')))
            if self.path == '/parent':
                self.reply('<base href="/docs/"><h1 id="parent">Parent</h1>' + frame('child'),
                           [('Set-Cookie', 'frame_parent=seed; Path=/')])
            elif self.path == '/reference':
                if benchmark_delay:
                    time.sleep(benchmark_delay / 1000)
                self.reply('<h1>Parent</h1>' + frame('/docs/child'))
            elif self.path == '/docs/child':
                if benchmark_delay:
                    time.sleep(benchmark_delay / 1000)
                headers = [('Set-Cookie', 'frame_response=transient; Path=/')] if benchmark_delay is None else []
                self.reply(CHILD, headers)
            elif self.path == '/observed-child':
                observe_worker()
                self.reply('<h1>Guarded child</h1>')
            elif self.path == '/inline':
                doc = escape('<h1 id="inline">Inline</h1><script>document.querySelector("h1").textContent="Ran"</script>',
                             quote=True)
                self.reply(
                    f'<h1>Inline parent</h1><iframe title="Unnamed inline" src="/unexpected" srcdoc="{doc}" '
                    'sandbox="allow-scripts" width="200" height="80"></iframe>'
                    '<iframe title="Blank"></iframe>')
            elif self.path == '/meta':
                self.reply('<meta http-equiv="Content-Security-Policy" content="frame-src \'none\'">'
                           + frame('/unexpected'))
            elif self.path == '/deny-parent':
                self.reply(frame('/unexpected'), [('Content-Security-Policy', "default-src 'none'")])
            elif self.path == '/deny-inline':
                self.reply(frame('', 'srcdoc="<h1>Inherited</h1>"'),
                           [('Content-Security-Policy', "script-src 'none'")])
            elif self.path == '/deny-redirect':
                self.reply(frame('/redirect'), [('Content-Security-Policy', "child-src 'self'")])
            elif self.path == '/allow-redirect':
                self.reply(frame('/redirect'), [('Content-Security-Policy', 'frame-src http:')])
            elif self.path == '/redirect':
                self.reply(headers=[('Location', origins['secondary'] + '/second')], status=302)
            elif self.path == '/second':
                self.reply('<h1>Second origin</h1>')
            elif self.path.startswith('/parent-'):
                self.reply(frame('/' + self.path.removeprefix('/parent-')))
            elif self.path == '/xfo':
                self.reply(CHILD, [('X-Frame-Options', 'DENY')])
            elif self.path == '/self':
                self.reply(CHILD, [('X-Frame-Options', 'SAMEORIGIN')])
            elif self.path == '/ancestors':
                self.reply(CHILD, [('Content-Security-Policy', "frame-ancestors 'none'")])
            elif self.path == '/precedence':
                self.reply(CHILD, [('Content-Security-Policy', "frame-ancestors 'self'"),
                                   ('X-Frame-Options', 'DENY')])
            elif self.path == '/intersect':
                self.reply(frame('/unexpected'), [('Content-Security-Policy', 'frame-src http:'),
                                                  ('Content-Security-Policy', "frame-src 'none'")])
            elif self.path == '/auto-navigation':
                self.reply('<script>location.href="/self"</script>')
            elif self.path == '/forbidden':
                self.reply(frame(origins['unpermitted'] + '/unexpected'))
            elif self.path == '/public':
                self.reply(frame(LIVE_CHILD))
            elif self.path == '/public-denied':
                self.reply(frame(LIVE_DENIED))
            else:
                self.reply('<h1>Unexpected request</h1>', status=404)
    return server(Handler)


def run_compatibility(binary, origin):
    results = {}
    for engine in ('chrome', 'firefox'):
        browser = ReferenceBrowser(engine, binary, origin)
        try:
            browser.navigate(origin + '/reference')
            value = json.loads(browser.evaluate('''JSON.stringify((() => {
              const frame = document.getElementById('target');
              const child = frame.contentDocument;
              const entry = child.getElementById('entry');
              entry.value = 'Rook';
              entry.dispatchEvent(new child.defaultView.Event('input', {bubbles:true}));
              child.getElementById('submit').click();
              return [child.title, frame.contentWindow.innerWidth, frame.contentWindow.innerHeight,
                      child.getElementById('result').textContent];
            })())'''))
            require(value == WORKFLOW, (engine, value, WORKFLOW))
            results[engine] = dict(output=value, server=browser.metadata)
        finally:
            cleanup = browser.close()
            require(cleanup['clean_exit'], cleanup)
        results[engine]['cleanup'] = cleanup
    return results


def run_rook(binary, origin, secondary, requests, checks, live, worker_observation):
    client = McpClient([binary, 'mcp', '--allow-loopback-origin', origin,
                        '--allow-loopback-origin', secondary])
    worker_observation['broker'] = client.proc.pid

    def tool(name, **params):
        result = json.loads(client.tool('rook_' + name, params))
        require(result.get('page', {}).get('ok', True), result)
        return result

    def rejected(message, name='open_frame', **params):
        try:
            tool(name, **params)
        except McpToolError as error:
            payload = json.loads(str(error).split(': ', 1)[1])
            body = json.loads(payload['content'][0]['text'])
            require(message in body['error'], (message, body))
            return True
        raise RuntimeError(f'{name} succeeded unexpectedly')

    def check(name, actual, expected=True):
        require(actual == expected, (name, actual, expected))
        checks.append(dict(name=name, correct=True, actual=actual, expected=expected))

    def inspect(session, source):
        result = tool('evaluate', session=session, source=source, capture_snapshot=False)
        return json.loads(result['page']['result'])

    def close(page):
        tool('session_close', session=page['session'])

    try:
        metadata = client.initialize()
        schema = next(x['inputSchema'] for x in metadata['tools'] if x['name'] == 'rook_open_frame')
        check('MCP discovery', [schema['required'], schema['properties']['capture_snapshot']['default']],
              [['session', 'ref'], True])
        parent = tool('session_create', url=origin + '/parent', automatic_frames=False)
        owner = parent['session']

        def navigate(path):
            return tool('navigate', session=owner, url=origin + path)

        def attach(page, **options):
            return tool('open_frame', session=owner, ref=ref(page, 'target'), **options)

        def refuse(path, reason):
            page = navigate(path)
            check(path, rejected(reason, session=owner, ref=ref(page, 'target')))

        parent = tool('evaluate', session=owner, source='localStorage.setItem("parent","private")')
        child = attach(parent)
        identity = child['session']
        check('separate session and owner', [identity != owner, child['parent_session']], [True, owner])
        check('child GET honors parent base and omits parent cookie',
              [row[1:] for row in requests if row[1] == '/docs/child'], [('/docs/child', '')])
        check('child cannot use parent storage or credentials',
              inspect(identity, '''JSON.stringify([
                () => document.cookie, () => localStorage.getItem("parent")
              ].map(read => { try { return read(); } catch (e) { return e.name; } }))'''),
              ['SecurityError', 'SecurityError'])
        parent_data = inspect(owner, '''JSON.stringify([document.cookie, localStorage.getItem("parent"),
            document.querySelector("iframe").contentDocument === null])''')
        check('parent state is partitioned and child Set-Cookie was discarded',
              parent_data, ['frame_parent=seed', 'private', True])
        check('ref from parent cannot fill in child',
              rejected('stale or foreign reference', 'fill',
                       session=identity, ref=ref(parent, 'parent'), value='invalid'))
        awaited = tool('wait', session=identity, selector='#submit')
        check('AI waits for child control', awaited['condition_met'])
        filled = tool('fill', session=identity, ref=ref(awaited, 'entry'), value='Rook')
        tool('click', session=identity, ref=ref(filled, 'submit'))
        result = tool('extract', session=identity, selector='#result')
        output = [child['page']['snapshot']['title'], child['viewport']['width'],
                  child['viewport']['height'], *json.loads(result['page']['result'])]
        check('shared workflow', output, WORKFLOW)
        reloaded = tool('navigate', session=identity, url=origin + '/docs/child', capture_snapshot=False)
        check('direct child navigation stays attached',
              [reloaded['session'], reloaded['page']['url']], [identity, origin + '/docs/child'])
        check('trusted load cannot replace attached child',
              rejected('cannot replace an attached iframe', 'load', session=identity, html='<h1>Detached</h1>'))

        parent = tool('snapshot', session=owner)
        with_no_snapshot = attach(parent, capture_snapshot=False)
        check('snapshot opt-out', 'snapshot' not in with_no_snapshot['page'])
        close(with_no_snapshot)
        last = tool('evaluate', session=owner, source='document.querySelector("iframe").src = "/self"')
        check('old parent epoch is rejected',
              rejected('stale or foreign reference', session=owner, ref=ref(parent, 'target')))
        check('source change revokes child',
              rejected('stale iframe session', 'snapshot', session=identity))
        child = attach(last)
        check('changed same-origin frame opens and passes XFO SAMEORIGIN',
              child['page']['snapshot']['title'], 'Frame document')
        tool('evaluate', session=owner, source='document.querySelector("iframe").remove()')
        check('child removed with its frame',
              rejected('stale iframe session', 'snapshot', session=child['session']))

        inline = navigate('/inline')
        nodes = {n['attributes'].get('title'): n['ref'] for n in inline['page']['snapshot']['nodes']
                 if n['tag'] == 'iframe'}
        sandbox = tool('open_frame', session=owner, ref=nodes['Unnamed inline'])
        check('srcdoc wins over src and sandbox disables page JavaScript',
              inspect(sandbox['session'], 'JSON.stringify([location.href,document.querySelector("h1").textContent])'),
              ['about:srcdoc', 'Inline'])
        blank = tool('open_frame', session=owner, ref=nodes['Blank'])
        check('frame without src opens about:blank',
              inspect(blank['session'], 'JSON.stringify(location.href)'), 'about:blank')
        clone = tool('open_frame', session=owner, ref=nodes['Blank'])
        check('attached children count toward the four-session cap',
              rejected('session limit', 'session_create'))
        tool('evaluate', session=owner, source='document.querySelector("iframe").remove()')
        replacement = tool('session_create')
        check('a detached child slot can be reclaimed at capacity', bool(replacement['session']))
        close(replacement)
        parent = navigate('/parent')
        for attached in (sandbox, blank, clone):
            check('parent navigation prunes child ' + attached['session'].split('-')[-1],
                  rejected('unknown session', 'snapshot', session=attached['session']))

        parent = tool('evaluate', session=owner,
                      source='setTimeout(()=>document.querySelector("iframe").src="/self",250)')
        time.sleep(.35)
        check('idle mutation invalidates the native DOM revision',
              rejected('stale iframe reference revision', session=owner, ref=ref(parent, 'target')))

        for path, reason in (
            ('/deny-parent', 'parent CSP'), ('/intersect', 'parent CSP'), ('/deny-inline', 'inherited CSP'),
            ('/meta', 'meta CSP'), ('/parent-xfo', 'X-Frame-Options'), ('/parent-ancestors', 'child CSP'),
            ('/deny-redirect', 'parent CSP'), ('/forbidden', 'not allowed'),
        ):
            refuse(path, reason)
        check('blocked redirect never reached the other origin',
              any(row[1] == '/second' for row in requests), False)
        redirected = attach(navigate('/parent-auto-navigation'))
        check('load-time location stays in child', redirected['page']['url'], origin + '/self')
        precedence = attach(navigate('/parent-precedence'))
        check('CSP ancestors precedes an XFO header',
              precedence['page']['snapshot']['title'], 'Frame document')
        cross = attach(navigate('/allow-redirect'))
        check('allowed redirect loads the second origin',
              json.loads(tool('extract', session=cross['session'], selector='h1')['page']['result']),
              ['Second origin'])
        check('initial child navigation did not send blocked GETs',
              [row for row in requests if row[1] == '/unexpected'], [])
        close(cross)

        guarded = attach(navigate('/parent-observed-child'))
        active_workers = sorted(p.pid for p in psutil.Process(client.proc.pid).children()
                                if p.name() == 'rook-worker')
        check('parent and separately guarded child exist before child response headers',
              [len(active_workers), worker_observation['before_headers']], [2, [active_workers]])
        close(guarded)

        live_results = {}
        if live:
            public_child = attach(navigate('/public'))
            paragraphs = json.loads(tool('extract', session=public_child['session'], selector='p')['page']['result'])
            check('public HTTPS child under an owned HTTP parent',
                  [public_child['page']['http_status'],
                   public_child['page']['snapshot']['title'], any('documentation examples' in p for p in paragraphs)],
                  [200, 'Example Domain', True])
            refuse('/public-denied', 'X-Frame-Options')
            live_results['owned_parent'] = dict(child_url=public_child['page']['url'],
                                                title=public_child['page']['snapshot']['title'])
            live_results['denied_child'] = LIVE_DENIED
        current = attach(navigate('/parent'))
        tool('session_close', session=owner)
        check('closing parent reaps attached worker',
              rejected('unknown session', 'snapshot', session=current['session']))
        return dict(output=output, server=metadata['initialize']['serverInfo'], live=live_results)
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
    pins = {str(path): sha256(path.read_bytes()).hexdigest() for path in tracked}
    requests, checks = [], []
    worker_observation = dict(before_headers=[])

    def observe_worker():
        workers = psutil.Process(worker_observation['broker']).children()
        # The registered child can still carry the launcher name before exec.
        worker_observation['before_headers'].append(
            sorted(p.pid for p in workers if p.status() != psutil.STATUS_ZOMBIE))

    report = dict(generated_utc=datetime.now(timezone.utc).isoformat(), checks=checks,
                  requests=requests, input_sha256=pins, worker_observation=worker_observation)
    try:
        with ExitStack() as stack:
            origins = {}
            for name in ('parent', 'secondary', 'unpermitted'):
                origins[name] = stack.enter_context(fixtures(requests, origins, observe_worker=observe_worker))
            report['rook'] = run_rook(binary, origins['parent'], origins['secondary'], requests, checks, args.live,
                                      worker_observation)
            if args.references:
                report['references'] = run_compatibility(binary, origins['parent'])
        require(all(sha256(Path(name).read_bytes()).hexdigest() == digest
                    for name, digest in pins.items()), 'Input drift')
        report['inputs_unchanged'] = True
    except Exception as failure:
        report['fatal_error'] = repr(failure)
        raise
    finally:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + '\n')
    print(f'{len(checks)} iframe session gates passed')


if __name__ == '__main__':
    main()
