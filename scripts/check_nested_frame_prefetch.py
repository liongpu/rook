#!/usr/bin/env python3
"""Check nested iframe work during a stylesheet wait through real brokers."""

import argparse
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import sys
from threading import Event
import time

sys.dont_write_bytecode = True

from check_iframe_messages import handler
from check_session_open import require, server
from reference_browser import ReferenceBrowser

OUTPUT = ['rgb(13, 24, 35)', 'Grandchild script ready']
PATHS = sorted(['/nested', '/middle', '/middle.css', '/leaf', '/leaf.js'])
BENCHMARK_OUTPUT = ['Middle script ready', 'Grandchild script ready']
BENCHMARK_PATHS = sorted(['/nested', '/middle', '/middle.js', '/leaf', '/leaf.js'])
MIDDLE_COLOR = "getComputedStyle(document.querySelector('#middle')).color"
MIDDLE_TEXT = "document.querySelector('#middle').textContent"
LEAF_TEXT = "document.querySelector('h1').textContent"
REFERENCE_VALUE = """JSON.stringify((()=>{
    const frame=document.querySelector('#target');
    const middle=frame.contentDocument;
    const leaf=middle.querySelector('#target').contentDocument;
    return [frame.contentWindow.getComputedStyle(middle.querySelector('#middle')).color,
            leaf.querySelector('h1').textContent];
})())"""
BENCHMARK_REFERENCE = """(async()=>{
    let values;
    for(let tries=0;tries<250;tries++){
        const middle=document.querySelector('#target')?.contentDocument;
        const leaf=middle?.querySelector('#target')?.contentDocument;
        values=[middle?.querySelector('#middle')?.textContent, leaf?.querySelector('h1')?.textContent];
        if(values[0]==='Middle script ready' && values[1]==='Grandchild script ready')break;
        await new Promise(resolve=>setTimeout(resolve,4));
    }
    return JSON.stringify(values);
})()"""


def fixture(requests, evidence, *, delay=0, mode='benchmark'):
    leaf_requested = Event()
    leaf_executed = Event()
    detached = Event()
    detach = mode in ('detach-sheet', 'detach-script')
    benchmark = mode == 'benchmark'
    blocking_element = ('<script src="/middle.js"></script>' if benchmark or mode == 'detach-script'
                        else '<link rel="stylesheet" href="/middle.css">')
    middle = """<!doctype html><p id="middle">Intermediate</p>
        <iframe id="target" src="/leaf"></iframe>""" + blocking_element
    leaf = '<!doctype html><h1>Waiting</h1><script src="/leaf.js"></script>'
    script = """document.querySelector('h1').textContent='Grandchild script ready';
        globalThis.nestedWindow=top!==parent && parent.parent===top;"""

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            path = self.path
            requests.append(dict(path=path, cookie=self.headers.get('Cookie', '')))
            mime, body = 'text/html; charset=utf-8', ''
            if path == '/nested':
                body = '<!doctype html><iframe id="target" src="/middle"></iframe>'
                if detach:
                    body += """<script>
                    fetch('/detach-ready').then(()=>{
                        document.querySelector('#target').remove();
                        return fetch('/detached');
                    });
                    </script>"""
            elif path == '/middle':
                body = middle
            elif path in ('/middle.css', '/middle.js'):
                if path.endswith('.css'):
                    mime, body = 'text/css', '#middle {color:rgb(13,24,35)}'
                else:
                    mime, body = 'application/javascript', (
                        "document.querySelector('#middle').textContent='Middle script ready';")
                if benchmark:
                    # Model a slower blocking script on each profile. The server
                    # never waits for client behavior during measurement.
                    time.sleep(.075)
                elif mode == 'allow':
                    evidence['leaf_executed_during_sheet'] = leaf_executed.wait(1.4)
                elif mode == 'deny':
                    evidence['leaf_fetched_during_sheet'] = leaf_requested.wait(1.4)
                else:
                    evidence['owner_detached_while_blocked'] = detached.wait(1.4)
                    time.sleep(.15)
            elif path == '/leaf':
                leaf_requested.set()
                if detach:
                    evidence['leaf_response_after_detach'] = detached.wait(1.4)
                body = leaf
            elif path == '/leaf.js':
                mime, body = 'application/javascript', script
                if not benchmark:
                    body += "fetch('/executed');"
            elif path == '/executed':
                leaf_executed.set()
            elif path == '/detach-ready':
                evidence['detach_triggered_by_leaf_fetch'] = leaf_requested.wait(1.4)
            elif path == '/detached':
                detached.set()
            else:
                self.send_error(404)
                return
            if delay:
                time.sleep(delay / 1000)
            encoded = body.encode('utf-8')
            self.send_response(200)
            self.send_header('Content-Type', mime)
            self.send_header('Cache-Control', 'no-store')
            self.send_header('Content-Length', str(len(encoded)))
            if mode == 'deny' and path == '/leaf':
                self.send_header('Content-Security-Policy', "frame-ancestors 'self'")
            self.end_headers()
            try:
                self.wfile.write(encoded)
            except (BrokenPipeError, ConnectionResetError):
                pass

    return server(Handler)


def rook_case(binary, origin, path, inspect, extra=()):
    browser = ReferenceBrowser('rook', binary, origin, extra, capture_snapshot=False)
    try:
        page = browser.navigate(origin + path)

        def evaluate(session, expression):
            response = browser.client.tool('rook_evaluate',
                                           dict(session=session, source=expression, capture_snapshot=False))
            return json.loads(response)['page']['result']

        return inspect(page, evaluate)
    finally:
        require(browser.close()['clean_exit'], 'Rook broker did not exit cleanly')


def check_allowed(binary, references):
    requests, evidence = [], {}
    with fixture(requests, evidence, mode='allow') as origin:
        def inspect(page, evaluate):
            middle, = page['iframe_loads']
            leaf, = middle['iframe_loads']
            values = [evaluate(middle['session'], MIDDLE_COLOR), evaluate(leaf['session'], LEAF_TEXT)]
            nested_window = evaluate(leaf['session'], 'String(nestedWindow)')
            return dict(values=values, nested_window=nested_window)

        native_result = rook_case(binary, origin, '/nested', inspect)
    require(native_result == dict(values=OUTPUT, nested_window='true'), native_result)
    require(evidence == {'leaf_executed_during_sheet': True}, evidence)
    require(sorted(row['path'] for row in requests) == sorted(PATHS+['/executed']), requests)
    require(all(row['cookie'] == '' for row in requests), requests)
    comparison = {}
    if references:
        for engine in ('chrome', 'firefox'):
            hits, observations = [], {}
            with fixture(hits, observations, mode='allow') as origin:
                browser = ReferenceBrowser(engine, binary, origin)
                try:
                    browser.navigate(origin+'/nested')
                    result = json.loads(browser.evaluate(REFERENCE_VALUE))
                    require(result == OUTPUT, (engine, result))
                finally:
                    cleanup = browser.close()
                require(cleanup['clean_exit'], (engine, cleanup))
                comparison[engine] = dict(result=result, observed=observations, cleanup=cleanup)
    return dict(rook=native_result, evidence=evidence, requests=requests, references=comparison)


def check_denied(binary):
    requests, evidence, outer_requests = [], {}, []
    with fixture(requests, evidence, mode='deny') as inner:
        pages = {'/shell': f'<!doctype html><iframe src="{inner}/middle"></iframe>'}
        with server(handler(pages, outer_requests, structured=True)) as outer:
            def inspect(page, _):
                middle, = page['iframe_loads']
                leaf, = middle['iframe_loads']
                return leaf.get('error', '')

            denied = rook_case(binary, outer, '/shell', inspect, extra=(inner,))
    require('child CSP blocked the embedding document' in denied, denied)
    require(evidence == {'leaf_fetched_during_sheet': True}, evidence)
    require(not any(row['path'] in ('/leaf.js', '/executed') for row in requests), requests)
    return dict(error=denied, evidence=evidence, requests=requests, outer_requests=outer_requests)


def check_detached(binary, mode):
    requests, evidence = [], {}
    with fixture(requests, evidence, mode=mode) as origin:
        def inspect(page, evaluate):
            return [evaluate(page['session'], "String(document.querySelector('iframe') === null)"),
                    page.get('iframe_loads', [])]

        result = rook_case(binary, origin, '/nested', inspect)
    require(result[0] == 'true' and not any('session' in child for child in result[1]), result)
    require(evidence == dict(detach_triggered_by_leaf_fetch=True, owner_detached_while_blocked=True,
                             leaf_response_after_detach=True), evidence)
    require(not any(row['path'] in ('/leaf.js', '/executed') for row in requests), requests)
    return dict(evidence=evidence, result=result, requests=requests)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--references', action='store_true')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    binary = args.rook.resolve()

    def hashes():
        return {str(path): sha256(path.read_bytes()).hexdigest()
                for path in (binary, binary.with_name('rook-worker'), Path(__file__).resolve())}

    pins = hashes()
    report = dict(input_sha256=pins, cases={})
    try:
        report['cases']['allowed'] = check_allowed(binary, args.references)
        report['cases']['denied_by_outer_ancestor'] = check_denied(binary)
        report['cases']['detached_during_stylesheet_wait'] = check_detached(binary, 'detach-sheet')
        report['cases']['detached_during_script_wait'] = check_detached(binary, 'detach-script')
        report['inputs_unchanged'] = hashes() == pins
        require(report['inputs_unchanged'], 'Nested iframe inputs changed')
    except Exception as error:
        report['fatal_error'] = repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2)+'\n')
    print('Nested iframe load, outer-ancestor CSP, and live detachment passed')


if __name__ == '__main__':
    main()
