#!/usr/bin/env python3
"""Observe sandboxed iframe worker preparation before an owned HTTP reply."""

import argparse
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import sys
from threading import Event
import time

import psutil

sys.dont_write_bytecode = True

from benchmark_browsers import descendants
from check_session_open import require, server
from mcp_client import McpClient


def check_case(binary, mode, report):
    observations, requests = {}, []
    sampled, release, executed = Event(), Event(), Event()
    report.update(observations=observations, requests=requests)
    client = None

    def workers():
        result = []
        for worker in descendants(client.proc.pid):
            try:
                if Path(worker.exe()) == binary.with_name('rook-worker'):
                    if worker.status() != psutil.STATUS_ZOMBIE:
                        result.append(dict(pid=worker.pid, birth=worker.create_time(),
                                           prepared='--serve-prepared' in worker.cmdline()))
            except psutil.NoSuchProcess:
                continue
        return sorted(result, key=lambda row: (row['birth'], row['pid']))

    def observe_child_before_reply():
        end = time.monotonic() + .85
        while True:
            current = workers()
            if len(current) >= 2 or time.monotonic() >= end:
                return current
            time.sleep(.003)

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            path = self.path
            requests.append(dict(path=path, cookie=self.headers.get('Cookie', '')))
            mime, body, headers = 'text/html; charset=utf-8', '', []
            if path == '/root':
                tail = '<script src="/next.js"></script>' if mode == 'replace' else ''
                if mode == 'reuse':
                    tail = "<script>fetch('/parser-advanced')</script>"
                body = """<!doctype html><p id="parent">waiting</p>
                    <iframe id="target" src="/child"></iframe><script src="/parent.js"></script>""" + tail
                headers = [('Set-Cookie', 'owner=seed; Path=/')]
            elif path == '/child':
                observations['workers_while_body_held'] = observe_child_before_reply()
                sampled.set()
                if mode in ('reuse', 'replace'):
                    observations['child_body_released_after_parent_progress'] = release.wait(4)
                if mode == 'reuse':
                    time.sleep(.08)
                body = '<!doctype html><h1>Child ready</h1><script src="/child.js"></script>'
                if mode == 'denied':
                    headers = [('X-Frame-Options', 'DENY')]
                else:
                    headers = [('Set-Cookie', 'child=reject; Path=/')]
            elif path == '/child.js':
                observations['workers_at_child_script'] = workers()
                mime = 'application/javascript'
                body = """try{globalThis.cookieAccess=document.cookie}catch(error){globalThis.cookieAccess=error.name}
                    fetch('/child-executed')"""
            elif path == '/child-executed':
                executed.set()
            elif path == '/parent.js':
                observations['sampled_before_parent_script'] = sampled.wait(3)
                if mode == 'early':
                    observations['child_executed_before_parent_script'] = executed.wait(2)
                mime, body = 'application/javascript', "document.querySelector('#parent').textContent='Parent ready';"
                if mode == 'replace':
                    body += "document.querySelector('#target').src='/replacement';"
            elif path == '/next.js':
                observations['replacement_requested_before_next_script'] = release.wait(3)
                mime = 'application/javascript'
            elif path == '/parser-advanced':
                release.set()
            elif path == '/replacement':
                observations['workers_at_replacement_request'] = workers()
                release.set()
                body = '<!doctype html><h1>Replacement</h1>'
            payload = body.encode()
            self.send_response(200)
            self.send_header('Content-Type', mime)
            self.send_header('Content-Length', str(len(payload)))
            self.send_header('Cache-Control', 'no-store')
            for name, value in headers:
                self.send_header(name, value)
            self.end_headers()
            try:
                self.wfile.write(payload)
            except (BrokenPipeError, ConnectionResetError):
                pass

    with server(Handler) as origin:
        client = McpClient([str(binary), 'mcp', '--allow-loopback-origin', origin])
        try:
            client.initialize()

            def tool(name, **params):
                return json.loads(client.tool('rook_' + name, params))

            page = tool('session_create', url=origin + '/root')
            child, = page['iframe_loads']
            result = dict(published_workers=workers())
            if mode == 'denied':
                result['error'] = child.get('error')
            else:
                result['heading'], = json.loads(tool('extract', session=child['session'], selector='h1')['page']['result'])
                if mode in ('early', 'reuse'):
                    result['child_cookie'] = tool('evaluate', session=child['session'],
                                                  source='cookieAccess', capture_snapshot=False)['page']['result']
            tool('session_close', session=page['session'])
            result['workers_after_close'] = workers()
        finally:
            client.close()
    report['result'] = result
    return observations, requests, result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--baseline', action='store_true')
    args = parser.parse_args()
    binary = args.rook.resolve()

    def pins():
        return {str(p): sha256(p.read_bytes()).hexdigest() for p in
                (Path(__file__).resolve(), binary, binary.with_name('rook-worker'))}

    before = pins()
    checks, cases = [], {}
    report = dict(input_sha256=before, checks=checks, cases=cases,
                  generated_utc=datetime.now(timezone.utc).isoformat())

    def check(name, actual, expected=True):
        checks.append(dict(name=name, actual=actual, expected=expected, correct=actual == expected))
        if not args.baseline:
            require(actual == expected, (name, actual, expected))

    try:
        for mode in ('early',) if args.baseline else ('early', 'reuse', 'replace', 'denied'):
            cases[mode] = {}
            seen, requests, result = check_case(binary, mode, cases[mode])
            held = seen['workers_while_body_held']
            prepared = held[1] if len(held) == 2 else None
            counts = [row['path'] for row in requests]
            check(mode + ' launches exactly one prepared child while document bytes are held',
                  len(held) == 2 and prepared['prepared'] and seen['sampled_before_parent_script'])
            check(mode + ' reaps the owned workers when the parent closes', result['workers_after_close'], [])
            if mode in ('early', 'reuse'):
                check(mode + ' attaches the prepared worker without a second document fetch',
                      [result['heading'], counts.count('/child'),
                       bool(prepared and prepared in result['published_workers']
                            and prepared in seen['workers_at_child_script'])],
                      ['Child ready', 1, True])
                check(mode + ' grants no child cookies or cookie access',
                      [result['child_cookie'], [row['cookie'] for row in requests if
                                               row['path'] in ('/child', '/child.js')]],
                      ['SecurityError', ['', '']])
            if mode == 'early':
                check('prepared child executes while the original parser script is held',
                      seen['child_executed_before_parent_script'])
            elif mode == 'reuse':
                check('parent can resume parsing before the prepared child body arrives',
                      seen['child_body_released_after_parent_progress'])
            elif mode == 'replace':
                check('the obsolete prepared worker is reaped before requesting the replacement',
                      prepared not in seen['workers_at_replacement_request']
                      and seen['replacement_requested_before_next_script'])
                check('the in-flight obsolete document never executes',
                      [result['heading'], counts.count('/child.js'), counts.count('/child-executed')],
                      ['Replacement', 0, 0])
            elif mode == 'denied':
                check('an X-Frame-Options denial cannot run code in the prepared worker',
                      ['X-Frame-Options' in (result['error'] or ''), counts.count('/child.js'),
                       len(result['published_workers'])], [True, 0, 1])
        report['inputs_unchanged'] = before == pins()
        require(report['inputs_unchanged'], 'Prepared iframe worker inputs changed')
    except Exception as error:
        report['fatal_error'] = repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + '\n')
    print(f'{sum(row["correct"] for row in checks)}/{len(checks)} prepared iframe worker checks passed')


if __name__ == '__main__':
    main()
