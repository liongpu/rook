#!/usr/bin/env python3
"""Check applied CSS and actual HTTP requests under enforced response policies."""
import argparse
from collections import Counter
from contextlib import ExitStack
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sys
from threading import Thread

sys.dont_write_bytecode = True
from mcp_client import McpClient

CSP = 'Content-Security-Policy'
STATE = """JSON.stringify([
  ...['linked', 'block', 'attr'].map(id => getComputedStyle(document.getElementById(id)).color),
  !!globalThis.pageScriptRan
])"""
BLACK = 'rgb(0, 0, 0)'
RED = 'rgb(255, 0, 0)'
GREEN = 'rgb(0, 128, 0)'
BLUE = 'rgb(0, 0, 255)'


def fixture(name, policies, expected, paths, links=None, report_only=None):
    links = links if links is not None else ['/sheet.css']
    markup = ''.join(f'<link rel="stylesheet" href="{url}">' for url in links)
    markup += """<style>#block{color:green}</style>
    <script src="/page.js"></script><p id="linked">Linked</p>
    <p id="block">Block</p><p id="attr" style="color:blue">Attribute</p>"""
    headers = [(CSP, "script-src 'none'; " + policy) for policy in policies]
    if report_only:
        headers.append((CSP + '-Report-Only', report_only))
    return ('/' + name, (markup, headers, [*expected, False], Counter(paths)))


def run(binary, references):
    requests = []
    fixtures = {}
    redirect_targets = {}
    css = {
        '/sheet.css': '#linked{color:red}',
        '/foreign.css': '#linked{color:red}',
        '/root.css': '@import "/child.css";@import "/foreign-hop.css";',
        '/child.css': '#linked{color:red}',
    }

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            requests.append((self.server.server_port, self.path))
            headers = []
            mime = 'text/html'
            status = 200
            if self.path in fixtures:
                body, headers, _, _ = fixtures[self.path]
                body = '<!doctype html><meta charset=utf-8>' + body
            elif self.path in redirect_targets:
                status, body = 302, ''
                headers = [('Location', redirect_targets[self.path])]
                if self.path == '/navigation-hop':
                    headers.append((CSP, "default-src 'none'"))
            elif self.path in css:
                mime, body = 'text/css', css[self.path]
            elif self.path == '/page.js':
                mime, body = 'text/javascript', 'globalThis.pageScriptRan=true'
            else:
                status, body = 404, ''
            data = body.encode()
            self.send_response(status)
            self.send_header('Content-Type', mime + ';charset=utf-8')
            self.send_header('Content-Length', str(len(data)))
            self.send_header('Cache-Control', 'no-store')
            for key, value in headers:
                self.send_header(key, value)
            self.end_headers()
            self.wfile.write(data)

    with ExitStack() as cleanup:
        servers = [cleanup.enter_context(ThreadingHTTPServer(('127.0.0.1', 0), Handler))
                   for _ in range(2)]
        ports = [server.server_port for server in servers]
        origin, other = [f'http://127.0.0.1:{port}' for port in ports]
        redirect_targets.update({
            '/same-hop.css': '/sheet.css',
            '/foreign-hop.css': other + '/foreign.css',
            '/navigation-hop': '/element-only',
        })
        fixtures.update([
            fixture('element-only', ["default-src 'none'; style-src 'none'; style-src-elem 'self' 'unsafe-inline'"],
                    [RED, GREEN, BLACK], ['/sheet.css']),
            fixture('attribute-only', ["default-src 'none'; style-src-attr 'unsafe-inline'"],
                    [BLACK, BLACK, BLUE], []),
            fixture('inline-differentiation', ["style-src 'unsafe-inline'; style-src-elem 'self'"],
                    [RED, BLACK, BLUE], ['/sheet.css']),
            fixture('intersection', ["style-src 'self' 'unsafe-inline'", "style-src 'self'"],
                    [RED, BLACK, BLACK], ['/sheet.css']),
            fixture('report-only', ["style-src 'self'"], [RED, BLACK, BLACK], ['/sheet.css'],
                    report_only="style-src 'none'"),
            fixture('script-only', [''], [RED, GREEN, BLUE], ['/sheet.css']),
            fixture('foreign-direct', ["style-src 'self'"], [BLACK, BLACK, BLACK], [],
                    [other + '/foreign.css']),
            fixture('scheme-source', ["style-src http:"], [RED, BLACK, BLACK], ['/foreign.css'],
                    [other + '/foreign.css']),
            fixture('same-redirect', ["style-src 'self'"], [RED, BLACK, BLACK],
                    ['/same-hop.css', '/sheet.css'], ['/same-hop.css']),
            fixture('foreign-redirect', ["style-src 'self'"], [BLACK, BLACK, BLACK],
                    ['/foreign-hop.css'], ['/foreign-hop.css']),
            fixture('imports', ["style-src 'self'"], [RED, BLACK, BLACK],
                    ['/root.css', '/child.css', '/foreign-hop.css'], ['/root.css']),
            fixture('many-sheets', ["style-src 'self'"], [RED, BLACK, BLACK], ['/sheet.css'] * 18,
                    [f'/sheet.css?id={i}' for i in range(18)]),
        ])
        # Distinct URLs avoid browser deduplication without changing the sheet bytes.
        css.update({f'/sheet.css?id={i}': css['/sheet.css'] for i in range(18)})

        for server in servers:
            thread = Thread(target=server.serve_forever, daemon=True)
            thread.start()
            cleanup.callback(thread.join, 3)
            cleanup.callback(server.shutdown)

        results = {}
        versions = {}
        cases = list(fixtures) + ['/navigation-hop']

        def check(engine, navigate_and_compute, verify_requests):
            rows = []
            for path in cases if verify_requests else fixtures:
                final = redirect_targets.get(path, path) if path == '/navigation-hop' else path
                _, _, expected, expected_requests = fixtures[final]
                start = len(requests)
                actual = navigate_and_compute(origin + path)
                network = [p.split('?', 1)[0] for _, p in requests[start:]
                           if '.css' in p or p == '/page.js']
                assert actual == expected, (engine, path, actual, expected)
                if verify_requests:
                    assert Counter(network) == expected_requests, (engine, path, network, expected_requests)
                rows.append(dict(path=path, actual=actual, requests=network))
            results[engine] = rows

        client = McpClient([str(binary), 'mcp', '--allow-loopback-origin', origin,
                            '--allow-loopback-origin', other])
        cleanup.callback(client.close)
        versions['rook'] = client.initialize()['initialize']['serverInfo']
        sid = json.loads(client.tool('rook_session_create', {}))['session']

        def rook(url):
            page = json.loads(client.tool('rook_navigate', {'session': sid, 'url': url}))['page']
            assert page['http_status'] == 200 and page['realm_valid'] and page['document_complete'], page
            response = json.loads(client.tool('rook_evaluate', {'session': sid, 'source': STATE}))
            return json.loads(response['page']['result'])

        check('rook', rook, True)
        client.tool('rook_session_close', {'session': sid})

        if references:
            from reference_browser import ReferenceBrowser

            for engine in ('chrome', 'firefox'):
                browser = ReferenceBrowser(engine, binary, origin)
                try:
                    versions[engine] = browser.metadata

                    def reference(url):
                        browser.navigate(url)
                        return json.loads(browser.evaluate(STATE))

                    check(engine, reference, False)
                finally:
                    assert browser.close()['clean_exit'], engine

    return dict(versions=versions, results=results,
                scope='Owned HTTP computed styles and exact Rook stylesheet/script requests. '
                      'Chrome and Firefox comparison covers computed styles.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--references', action='store_true')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    result = run(args.rook.resolve(), args.references)
    args.output.write_text(json.dumps(result, indent=2) + '\n')
    print({engine: len(rows) for engine, rows in result['results'].items()})


if __name__ == '__main__':
    main()
