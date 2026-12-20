#!/usr/bin/env python3
"""Measure identical warm HTTP/1.1 redirect chains through public browser MCP APIs."""

import argparse
from collections import Counter
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import platform
import socket
import subprocess
import sys
import time

sys.dont_write_bytecode = True

from benchmark_browsers import probe_memory_sampler
from benchmark_document_history import measure
from benchmark_iframe_session import OBSCURA_SHA256
from benchmark_warm_browsers import Browser, Mismatch
from check_session_open import require, server
from checkpoint import frozen

ROOT = Path(__file__).resolve().parents[1]
PATHS = ['/redirect-5', '/redirect-4', '/redirect-3', '/redirect-2', '/redirect-1', '/document']
DOCUMENT = b'<!doctype html><title>Redirect destination</title><h1 id="result">Rook ready</h1>'
EXPRESSION = "JSON.stringify([location.pathname,document.title,document.querySelector('#result').textContent])"
EXPECTED = ['/document', 'Redirect destination', 'Rook ready']


def fixture(delay, requests):
    class Handler(BaseHTTPRequestHandler):
        protocol_version = 'HTTP/1.1'

        def setup(self):
            super().setup()
            self.connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

        def log_message(self, *_):
            pass

        def do_GET(self):
            path = self.path
            if path not in PATHS:
                self.send_error(404)
                return
            requests.append(dict(path=path, cookie=self.headers.get('Cookie', ''),
                                 peer_port=self.client_address[1]))
            if path != '/document':
                self.send_response(302)
                self.send_header('Location', PATHS[PATHS.index(path)+1])
                self.send_header('Cache-Control', 'no-store')
                self.send_header('Content-Length', '0')
                self.end_headers()
                return
            if delay:
                time.sleep(delay/1000)
            self.send_response(200)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Cache-Control', 'no-store')
            self.send_header('Content-Length', str(len(DOCUMENT)))
            self.end_headers()
            self.wfile.write(DOCUMENT)

    return server(Handler)


class RedirectBrowser(Browser):
    def __init__(self, engine, binary, origin, requests):
        super().__init__(engine, binary, origin, {})
        self.requests = requests

    def workflow(self, _profile, origin):
        start = len(self.requests)
        self.navigate(origin+PATHS[0])
        result = self.evaluate(EXPRESSION)
        rows = self.requests[start:]
        transcript = [(row['path'], row['cookie']) for row in rows]
        expected_transcript = [(path, '') for path in PATHS]
        if result != EXPECTED or transcript != expected_transcript:
            raise Mismatch('redirect navigation and cookie-free GET transcript',
                           [result, transcript], [EXPECTED, expected_transcript])
        return dict(actual=result, requests=transcript,
                    tcp_connections=len({row['peer_port'] for row in rows}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rook', type=Path, required=True)
    parser.add_argument('--obscura', type=Path, default=ROOT/'target/obscura-baseline/obscura')
    parser.add_argument('--baseline', type=Path)
    parser.add_argument('--runs', type=int, default=30)
    parser.add_argument('--reverse', action='store_true')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    require(1 <= args.runs <= 100, 'Timing trials must be in [1,100]')
    comparison = 'baseline' if args.baseline else 'obscura'
    binaries = {'rook':args.rook.resolve(), comparison:(args.baseline or args.obscura).resolve()}

    def pins():
        files = {**binaries, 'rook-worker':binaries['rook'].with_name('rook-worker')}
        if args.baseline:
            files['baseline-worker'] = binaries['baseline'].with_name('rook-worker')
        return dict(source_files_sha256=frozen(), executables_sha256={
            name:sha256(path.read_bytes()).hexdigest() for name,path in files.items()})

    before = pins()
    if comparison == 'obscura':
        require(before['executables_sha256']['obscura'] == OBSCURA_SHA256, 'Obscura v0.2.9 pin mismatch')
    memory = probe_memory_sampler()
    require(memory['verified'], 'Memory sampler failed to identify a delayed descendant')
    results = {}

    def browser_factory(engine, binary, origin, hits):
        return RedirectBrowser('rook' if engine == 'baseline' else engine, binary, origin, hits)

    for delay in ((25,0) if args.reverse else (0,25)):
        result = measure(binaries, delay, args.runs, args.reverse, profile_name='redirect-chain',
                         browser_factory=browser_factory, fixture_factory=fixture,
                         requests_per_workflow=len(PATHS), engines=tuple(binaries),
                         memory_minimums={'rook':2, comparison:2 if args.baseline else 1})
        result['connections_per_workflow'] = {}
        for engine in binaries:
            rows = [result['warmups'][engine], *result['samples'][engine]]
            rows.extend(row for batch in result['batches'][engine] for row in batch['samples'])
            result['connections_per_workflow'][engine] = dict(Counter(
                row['tcp_connections'] for row in rows if row['correct']))
        results[delay] = result
        print(f'HTTP/1.1 redirect chain completed at {delay} ms final response delay', flush=True)

    unchanged = pins() == before
    report = dict(generated_utc=datetime.now(timezone.utc).isoformat(),
                  git_commit=subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip(),
                  host=platform.platform(), comparison=comparison, results=results, inputs_unchanged=unchanged,
                  reverse=args.reverse, timing_runs=args.runs, memory_runs=5, throughput_batches=5, batch_size=10,
                  expected=EXPECTED, paths=PATHS, memory_probe=memory, **before,
                  scope='Fresh HTML navigations in a warm broker or browser over six same-origin HTTP/1.1 GETs. '
                        'Servers return five empty redirects and apply the optional delay to final headers. '
                        'Socket counts use server-observed client ports within each completed workflow. '
                        'CPU, sampled RSS and throughput cover the browser process tree.')
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(report,indent=2)+'\n')
    require(unchanged and all(s['eligible'] for case in results.values() for s in case['summary'].values()),
            'Redirect comparison incomplete or inputs changed; see captured samples')


if __name__ == '__main__':
    main()
