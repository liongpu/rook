#!/usr/bin/env python3
"""Exercise bounded native document ingress through HTTP, MCP and the CLI."""
import argparse
from datetime import datetime, timezone
import gzip
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import sys
import threading
from urllib.parse import urljoin

sys.dont_write_bytecode = True
from mcp_client import McpClient

ROOT = Path(__file__).resolve().parents[1]
LIMIT = 1024 * 1024
MDN = 'https://developer.mozilla.org/en-US/docs/Web/API'
ZIG = 'https://en.wikipedia.org/wiki/Zig_(programming_language)'
PREFIX = '<!doctype html><meta charset=utf-8><title>Large document</title><!--'
TAIL = '''--><p id=marker>Đích 🦀</p><script>
document.body.dataset.runs=String(Number(document.body.dataset.runs||0)+1);
</script>'''
# Preserve the exact wire-byte boundary with a multibyte scalar across a chunk.
FILL = '"' * (32767 - len(PREFIX)) + '🦀'
BODY = (PREFIX + FILL + '"' * (LIMIT - len((PREFIX + FILL + TAIL).encode())) + TAIL).encode()
TOO_LARGE = BODY + b' '
GZIP_OVER = gzip.compress(TOO_LARGE, mtime=0)
LATIN_OVER = b'\x80' * (LIMIT // 3 + 1)
PLAIN_OVER = b'&' * (LIMIT // 5 + 1)
FORM = b'<form method=post action=/post><input name=q value=rook><button id=send>Send</button></form>'
EXPRESSION = '''JSON.stringify({marker:document.getElementById('marker').textContent,
runs:document.body.dataset.runs,charset:document.characterSet,
cookie:document.cookie,stored:localStorage.getItem('first')})'''


def run(binary, baseline, live):
    events = []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            request_body = self.rfile.read(int(self.headers['Content-Length']))
            events.append({'method': 'POST', 'path': self.path, 'body': request_body.decode()})
            if self.path == '/post':
                self.send_response(307)
                self.send_header('Location', '/post-result')
                self.send_header('Content-Length', '0')
                self.end_headers()
            else:
                self.reply(BODY)

        def do_GET(self):
            events.append({'method': 'GET', 'path': self.path})
            if self.path == '/exact':
                self.reply(BODY, cookie='document-broker=yes; Path=/')
            elif self.path == '/over':
                self.reply(TOO_LARGE)
            elif self.path == '/gzip-over':
                self.reply(GZIP_OVER, encoding='gzip')
            elif self.path == '/decode-over':
                self.reply(LATIN_OVER, mime='text/html;charset=windows-1252')
            elif self.path == '/normalize-over':
                self.reply(PLAIN_OVER, mime='text/plain;charset=utf-8')
            elif self.path == '/short':
                partial = b'<script>fetch("/partial-script-ran")</script>'
                self.reply(partial, length=LIMIT)
            elif self.path == '/form':
                self.reply(FORM)
            else:
                self.reply(b'<p id=small>Recovered</p>')

        def reply(self, body, *, mime='text/html;charset=utf-8', encoding=None, cookie=None, length=None):
            self.send_response(200)
            self.send_header('Content-Type', mime)
            self.send_header('Content-Length', str(len(body) if length is None else length))
            if encoding:
                self.send_header('Content-Encoding', encoding)
            if cookie:
                self.send_header('Set-Cookie', cookie)
            self.end_headers()
            try:
                self.wfile.write(body)
            except (BrokenPipeError, ConnectionResetError):
                pass

    server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    origin = f'http://127.0.0.1:{server.server_port}'

    def client_for(path):
        client = McpClient([str(path), 'mcp', '--allow-loopback-origin', origin])
        client.initialize()
        return client

    def invoke(client, name, *, expected_error=None, **args):
        reply = client.call('tools/call', {'name': 'rook_' + name, 'arguments': args})['result']
        value = json.loads(reply['content'][0]['text'])
        if expected_error is None:
            assert not reply['isError'], (name, value)
        else:
            assert reply['isError'] and expected_error in value.get('page', value)['error'], (name, value)
        return value

    rows = {}
    try:
        client = client_for(binary)
        try:
            sid = invoke(client, 'session_create')['session']

            def tool(name, **args):
                return invoke(client, name, session=sid, **args)

            tool('navigate', url=origin+'/small')
            small = tool('evaluate', source="localStorage.setItem('first','persisted')")
            old_ref = next(n['ref'] for n in small['page']['snapshot']['nodes'] if n['attributes'].get('id') == 'small')
            page = tool('navigate', url=origin+'/exact')['page']
            assert page['http_status'] == 200 and page['document_complete'] and page['realm_valid']
            assert page['snapshot']['title'] == 'Large document'
            assert json.loads(tool('extract', selector='#marker')['page']['result']) == ['Đích 🦀']
            actual = json.loads(tool('evaluate', source=EXPRESSION)['page']['result'])
            assert actual == dict(marker='Đích 🦀', runs='1', charset='UTF-8',
                                  cookie='document-broker=yes', stored='persisted'), actual
            tool('click', ref=old_ref, expected_error='stale or foreign reference')
            rows['exact_limit'] = actual
            rows['rejected'] = {}
            for name, error in [
                    ('over', 'document body limit exceeded'),
                    ('gzip-over', 'document body limit exceeded'),
                    ('decode-over', 'decoded document limit exceeded'),
                    ('normalize-over', 'normalized document limit exceeded'),
                    ('short', 'body read failed')]:
                reply = tool('navigate', url=origin+'/'+name, expected_error=error)
                rows['rejected'][name] = reply['error']
                tool('snapshot', expected_error='navigate or load before page actions')
                resumed = tool('navigate', url=origin+'/small')['page']
                assert resumed['snapshot']['text'] == 'Recovered' and resumed['realm_valid']
            assert all(row['path'] != '/partial-script-ran' for row in events)
            tool('load', html='x'*(256*1024+1), expected_error='HTML byte limit exceeded')
            form = tool('navigate', url=origin+'/form')['page']['snapshot']
            send = next(n['ref'] for n in form['nodes'] if n['attributes'].get('id') == 'send')
            view = tool('click', ref=send)['page']
            assert view['http_status'] == 200 and view['url'] == origin+'/post-result'
            assert view['document_complete'] and 'Đích 🦀' in view['snapshot']['text']
            assert [r for r in events if r['method'] == 'POST'] == [
                {'method': 'POST', 'path': path, 'body': 'q=rook'} for path in ['/post', '/post-result']]
            rows['form_post_redirect'] = True
            tool('session_close')
        finally:
            client.close()

        cli = subprocess.run([str(binary), 'open', origin+'/exact', '--eval', EXPRESSION,
                              '--allow-loopback-origin', origin, '--result-only', '--json'],
                             text=True, capture_output=True, timeout=15, check=True)
        cli_result = json.loads(json.loads(cli.stdout)['result'])
        assert cli_result == {**actual, 'stored': None}, cli_result
        rows['standalone_cli'] = cli_result

        if baseline:
            old = client_for(baseline)
            try:
                sid = invoke(old, 'session_create')['session']
                invoke(old, 'navigate', session=sid, url=origin+'/exact', expected_error='document body limit exceeded')
                invoke(old, 'session_close', session=sid)
                rows['baseline_exact_limit_rejected'] = True
            finally:
                old.close()

        if live:
            rows['live'] = check_live(binary)
    finally:
        server.shutdown()
        server.server_close()
        thread.join()
    return rows, events


def check_live(binary):
    client = McpClient([str(binary), 'mcp'])
    client.initialize()

    def tool(name, **args):
        return json.loads(client.tool('rook_'+name, args))

    sid = tool('session_create', scripting_enabled=False)['session']
    try:
        page = tool('navigate', session=sid, url=MDN)['page']
        assert page['http_status'] == 200 and page['realm_valid'] and page['document_complete']
        snap = page['snapshot']
        assert 'Web APIs' in snap['title'] and snap['next_cursor']
        sizes, seen = [], set()
        while True:
            sizes.append(len(snap['nodes']))
            seen.update(n['id'] for n in snap['nodes'])
            if not snap.get('next_cursor'):
                break
            snap = tool('snapshot', session=sid, cursor=snap['next_cursor'])['page']['snapshot']
        assert sum(sizes) == len(seen) > 512
        item = next(n for n in snap['nodes'] if n['tag'] == 'a' and
                    n['attributes'].get('href') == '/en-US/docs/Web/API/XMLHttpRequest')
        clicked = tool('click', session=sid, ref=item['ref'])['page']
        assert clicked['url'] == urljoin(MDN, item['attributes']['href']) and clicked['http_status'] == 200
        assert clicked['document_complete'] and clicked['realm_valid']
        result = {'url': page['url'], 'http_status': page['http_status'], 'title': page['snapshot']['title'],
                  'snapshot_counts': sizes, 'warnings': page['warnings'],
                  'clicked': clicked['url'], 'clicked_status': clicked['http_status']}
        wiki = tool('navigate', session=sid, url=ZIG)['page']
        assert wiki['http_status'] == 200 and wiki['document_complete'] and wiki['realm_valid']
        assert 'Zig (programming language)' in wiki['snapshot']['title']
        return [result, {'url': wiki['url'], 'http_status': wiki['http_status'],
                         'title': wiki['snapshot']['title'], 'warnings': wiki['warnings']}]

    finally:
        try:
            tool('session_close', session=sid)
        finally:
            client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--baseline', type=Path)
    parser.add_argument('--live', action='store_true')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    binary = args.rook.resolve()
    baseline = args.baseline.resolve() if args.baseline else None
    paths = [Path(__file__).resolve(), ROOT/'scripts/mcp_client.py', binary, binary.with_name('rook-worker')]
    if baseline:
        paths += [baseline, baseline.with_name('rook-worker')]

    def pins():
        return {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}

    assert len(BODY) == LIMIT and len(TOO_LARGE) == LIMIT + 1 and len(GZIP_OVER) < 256 * 1024
    before = pins()
    results, events = run(binary, baseline, args.live)
    assert before == pins()
    report = dict(generated_utc=datetime.now(timezone.utc).isoformat(), input_sha256=before,
                  inputs_unchanged=True, exact_body_bytes=len(BODY),
                  exact_body_sha256=hashlib.sha256(BODY).hexdigest(),
                  scope='Owned HTTP fixture plus optional public GET-only MDN and Wikipedia smoke with page scripts disabled.',
                  results=results, fixture_requests=events, clean_exit=True)
    args.output.write_text(json.dumps(report, indent=2)+'\n')
    print('Exact document limit, rejection/recovery, CLI and broker POST verified')


if __name__ == '__main__':
    main()
