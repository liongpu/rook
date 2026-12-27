#!/usr/bin/env python3
"""Check response-header script grants through the browser broker and worker."""
import argparse
import base64
from datetime import datetime, timezone
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import sys
import threading

sys.dont_write_bytecode = True
from mcp_client import McpClient, McpToolError

MDN = 'https://developer.mozilla.org/en-US/docs/Web/API'
CSP = 'Content-Security-Policy'
REPORT_ONLY = CSP + '-Report-Only'
ALLOW = "\nglobalThis.runs = (globalThis.runs || 0) + 1;\nglobalThis.label = 'Việt 🦀';\n"
UNSIGNED = 'globalThis.unsigned = true;'
INCREMENT = 'globalThis.increments = (globalThis.increments || 0) + 1;'
JSON_STATE = 'JSON.stringify([globalThis.runs ?? 0, globalThis.label ?? null, !!globalThis.unsigned])'
PASS = [1, 'Việt 🦀', False]
DENY = [0, None, False]
RESTRICTED = '''
globalThis.runs = (globalThis.runs || 0) + 1;
if (globalThis.runs === 1) {
  const script = document.createElement('script');
  script.textContent = document.currentScript.textContent;
  document.body.appendChild(script);
  const blocked = fn => { try { fn(); return false; } catch { return true; } };
  globalThis.codeBlocked = [
    blocked(() => eval('1')),
    blocked(() => new Function('return 1')()),
    blocked(() => new WebAssembly.Module(new Uint8Array([0,97,115,109,1,0,0,0])))
  ];
  Promise.resolve().then(() => { globalThis.microtaskRan = true; });
  fetch('/network-fetch').then(() => { globalThis.fetchFailed = false; },
    () => { globalThis.fetchFailed = true; });
}
'''


def hash_source(source):
    digest = base64.b64encode(hashlib.sha256(source.encode()).digest()).decode()
    return f"'sha256-{digest}'"


def script(source, attrs=''):
    return f'<script{attrs}>{source}</script>'


def run(binary, baseline, obscura, references, live):
    grant = hash_source(ALLOW)
    sources = script(ALLOW.replace('\n', '\r\n')) + script(UNSIGNED)
    shared = {
        '/hash': (sources, [(CSP, f"script-src {grant}")], PASS),
        '/fallback': (sources, [(CSP, f"default-src {grant}")], PASS),
        '/element': (sources, [(CSP, f"script-src 'none'; script-src-elem {grant}")], PASS),
        '/element-deny': (sources, [(CSP, f"script-src {grant}; script-src-elem 'none'")], DENY),
        '/intersection': (sources, [(CSP, f'script-src {grant} {hash_source(UNSIGNED)}'),
                                    (CSP, f'script-src-elem {grant}')], PASS),
        '/intersection-deny': (sources, [(CSP, f'script-src {grant}'),
                                         (CSP, f'script-src {hash_source(UNSIGNED)}')], DENY),
        '/report-only-deny': (sources, [(CSP, "script-src 'none'"),
                                        (REPORT_ONLY, f'script-src {grant}')], DENY),
        '/report-only': (sources, [(REPORT_ONLY, "script-src 'none'")], [1, 'Việt 🦀', True]),
        '/changed-source': (script(ALLOW + ' '), [(CSP, f'script-src {grant}')], DENY),
    }
    conservative = {
        '/large': ('<!--' + 'x' * 64_000 + '-->' + sources, [(CSP, f'script-src {grant}')], PASS),
        '/unsafe-inline': (sources, [(CSP, "script-src 'unsafe-inline'")], DENY),
        '/nonce': (script(ALLOW, ' nonce=fixture'), [(CSP, "script-src 'nonce-fixture'")], DENY),
        '/combined': (sources, [(CSP, f'script-src {grant}, script-src {grant}')], DENY),
        '/sandbox': (sources, [(CSP, f'script-src {grant}; sandbox allow-scripts')], DENY),
        '/trusted-types': (sources, [(CSP, f"script-src {grant}; require-trusted-types-for 'script'")], DENY),
        '/legacy-type': (script(ALLOW, ' language=plain'), [(CSP, f'script-src {grant}')], DENY),
        '/final-denial': (sources, [(CSP, "script-src 'none'")], DENY),
        '/meta-before': ("<meta http-equiv=content-security-policy content=\"script-src 'none'\">" + sources,
                         [(CSP, f'script-src {grant}')], DENY),
    }
    restricted_html = ('<link rel=stylesheet href=/network-css><body><button id=handler '
                       'onclick="globalThis.handlerRuns=1">Click</button><img src=/network-image>'
                       + script(RESTRICTED) + script(INCREMENT, ' type=module')
                       + script(INCREMENT, ' src=/network-script') + script(INCREMENT, ' nomodule')
                       + script(INCREMENT, ' type=application/json')
                       + '<template>' + script(INCREMENT) + '</template>')
    fixtures = shared | conservative | {
        '/restricted': (restricted_html,
                       [(CSP, f'script-src {hash_source(RESTRICTED)} {hash_source(INCREMENT)} '
                              f"'unsafe-hashes' {hash_source('globalThis.handlerRuns=1')}; style-src 'none'")], None),
        '/meta-after': (script(INCREMENT) +
                        "<meta http-equiv=content-security-policy content=\"script-src 'none'\">" +
                        script(INCREMENT), [(CSP, f'script-src {hash_source(INCREMENT)}')], None),
    }
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            requests.append(self.path)
            if self.path == '/redirect':
                self.send_response(302)
                self.send_header('Location', '/final-denial')
                self.send_header(CSP, f'script-src {grant}')
                self.send_header('Content-Length', '0')
                self.end_headers()
                return
            markup, headers, _ = fixtures.get(self.path, ('', [], None))
            data = ('<!doctype html><meta charset=utf-8>' + markup).encode()
            self.send_response(200 if self.path in fixtures else 404)
            self.send_header('Content-Type', 'text/html;charset=utf-8')
            self.send_header('Content-Length', str(len(data)))
            self.send_header('Cache-Control', 'no-store')
            for name, value in headers:
                self.send_header(name, value)
            self.end_headers()
            self.wfile.write(data)

    server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    origin = f'http://127.0.0.1:{server.server_port}'
    rows = []

    def check(name, actual, expected):
        assert actual == expected, (name, actual, expected)
        rows.append(dict(name=name, actual=actual))

    def with_client(path, callback, loopback=True):
        command = [str(path), 'mcp'] + (['--allow-loopback-origin', origin] if loopback else [])
        client = McpClient(command)
        try:
            metadata = client.initialize()
            callback(lambda name, **args: json.loads(client.tool('rook_' + name, args)), metadata)
        finally:
            client.close()

    def candidate(tool, _):
        sid = tool('session_create')['session']

        def session(name, **kwargs):
            return tool(name, session=sid, **kwargs)

        def nav(path):
            page = session('navigate', url=origin + path)['page']
            assert page['http_status'] == 200 and page['document_complete'] and page['realm_valid'], path
            return page

        def evaluate(source):
            return json.loads(session('evaluate', source=source)['page']['result'])

        for path, (_, _, expected) in (shared | conservative).items():
            nav(path)
            check('rook' + path, evaluate(JSON_STATE), expected)
        final = nav('/redirect')
        check('final-response-policy-after-redirect', [final['url'], evaluate(JSON_STATE)],
              [origin + '/final-denial', DENY])
        nav('/meta-after')
        check('meta-revokes-future-parser-grants', evaluate('globalThis.increments'), 1)
        restricted = nav('/restricted')
        ref = next(n['ref'] for n in restricted['snapshot']['nodes'] if n['attributes'].get('id') == 'handler')
        session('click', ref=ref)
        check('parser-grant-preserves-other-script-and-resource-denials', evaluate('JSON.stringify(['
              'runs, codeBlocked, microtaskRan, fetchFailed, !!globalThis.handlerRuns, !!globalThis.increments])'),
              [1, [True, True, True], True, True, False, False])
        try:
            session('load', html=sources, inline_csp_sha256=[[0] * 32])
        except McpToolError:
            check('public-load-rejects-private-grant-field', True, True)
        else:
            raise AssertionError('Public load accepted a private CSP grant')
        session('session_close')

        disabled = tool('session_create', scripting_enabled=False)['session']
        tool('navigate', session=disabled, url=origin + '/hash')
        page = tool('evaluate', session=disabled, source=JSON_STATE)['page']
        check('disabled-scripting-remains-disabled', json.loads(page['result']), DENY)
        tool('session_close', session=disabled)

    try:
        with_client(binary, candidate)
        cli = subprocess.run([str(binary), 'open', origin + '/large', '--eval', JSON_STATE,
                              '--result-only', '--allow-loopback-origin', origin, '--json'],
                             capture_output=True, text=True, timeout=15)
        assert cli.returncode == 0, (cli.stderr, cli.stdout)
        check('standalone-cli-chunked-document', json.loads(json.loads(cli.stdout)['result']), PASS)
        check('no-page-subresource-requests', [p for p in requests if p.startswith('/network-')], [])

        reference_versions = {}
        if references:
            from reference_browser import ReferenceBrowser

            for name in ('chrome', 'firefox'):
                browser = ReferenceBrowser(name, binary, origin)
                try:
                    reference_versions[name] = browser.metadata
                    for path, (_, _, expected) in shared.items():
                        browser.navigate(origin + path)
                        check(name + path, json.loads(browser.evaluate(JSON_STATE)), expected)
                finally:
                    assert browser.close()['clean_exit'], name

        obscura_outputs = []
        if obscura:
            reference_versions['obscura'] = subprocess.check_output([str(obscura), '--version'],
                                                                    text=True, timeout=10).strip()
            for path, (_, _, expected) in shared.items():
                result = subprocess.run([str(obscura), 'fetch', origin + path, '--allow-private-network',
                                         '--wait', '0', '--eval', JSON_STATE, '--quiet'],
                                        capture_output=True, text=True, timeout=15)
                try:
                    actual = json.loads(result.stdout) if result.returncode == 0 else None
                except ValueError:
                    actual = None
                obscura_outputs.append(dict(path=path, actual=actual, expected=expected,
                                            correct=actual == expected, exit_code=result.returncode,
                                            stderr=result.stderr[-512:]))

        if live:
            def mdn(tool, expected):
                sid = tool('session_create')['session']
                first = tool('navigate', session=sid, url=MDN)['page']
                assert first['http_status'] == 200 and first['document_complete']
                tool('evaluate', session=sid, source='localStorage.setItem("theme", "dark")')
                page = tool('navigate', session=sid, url=MDN)['page']
                value = tool('evaluate', session=sid,
                             source='JSON.stringify([document.documentElement.dataset.theme, '
                                    'localStorage.getItem("theme")])')['page']['result']
                check('mdn-public-mcp-' + expected,
                      [page['http_status'], page['document_complete'], json.loads(value)],
                      [200, True, [expected, 'dark']])
                tool('session_close', session=sid)

            with_client(binary, lambda tool, _: mdn(tool, 'dark'), loopback=False)
            if baseline:
                with_client(baseline, lambda tool, _: mdn(tool, 'light dark'), loopback=False)
    finally:
        server.shutdown()
        server.server_close()
        thread.join()
    return dict(results=rows, requests=requests, reference_versions=reference_versions,
                obscura_outputs=obscura_outputs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--baseline', type=Path)
    parser.add_argument('--obscura', type=Path)
    parser.add_argument('--references', action='store_true')
    parser.add_argument('--live', action='store_true')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    binary = args.rook.resolve()
    baseline = args.baseline.resolve() if args.baseline else None
    obscura = args.obscura.resolve() if args.obscura else None
    report = run(binary, baseline, obscura, args.references, args.live)
    files = [Path(__file__), binary, binary.with_name('rook-worker')]
    if baseline:
        files.extend([baseline, baseline.with_name('rook-worker')])
    if obscura:
        files.append(obscura)
    report.update(generated_utc=datetime.now(timezone.utc).isoformat(),
                  sha256={str(path): hashlib.sha256(path.read_bytes()).hexdigest() for path in files})
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2, ensure_ascii=False) + '\n')
    print(f"{len(report['results'])} inline CSP checks passed")


if __name__ == '__main__':
    main()
