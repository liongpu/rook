#!/usr/bin/env python3
"""Paired MCP benchmark for empty sessions and one active sibling."""

import argparse
from collections import Counter
from contextlib import ExitStack
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import platform
from statistics import median
import subprocess
import sys
import time

import psutil

sys.dont_write_bytecode = True
from benchmark_browsers import descendants, percentile
from check_session_open import require, server
from checkpoint import frozen
from mcp_client import McpClient
from tree_cpu import collect, delta

ROOT = Path(__file__).resolve().parents[1]
DOCUMENT = b'<!doctype html><title>Ready</title><p id="status">Ready</p>'
SLOTS = 4


def sample(client, expected_worker, expected_count):
    root = psutil.Process(client.proc.pid)
    children = list(descendants(root.pid))
    require(len(children) == expected_count and all(Path(child.exe()) == expected_worker for child in children),
            f'Expected {expected_count} live workers in settled phase')
    return {'worker_count': len(children),
            'tree_rss_bytes': sum(process.memory_info().rss for process in [root, *children])}


def workflow(client, binary, url, load_page, expected_workers, requests, track):
    def tool(name, **params):
        return json.loads(client.tool('rook_'+name, params))

    client.metrics.clear()
    pid = client.proc.pid
    prior_requests = len(requests)
    before_cpu = collect(pid) if track == 'timing' else None
    started = time.perf_counter_ns()
    sessions = [tool('session_create')['session'] for _ in range(SLOTS)]
    require(len(set(sessions)) == SLOTS, 'Expected four distinct session handles')
    if load_page:
        response = tool('navigate', session=sessions[0], url=url)
        page = response['page']
        require(response['session'] == sessions[0] and response['document'] == 1 and page['ok']
                and page['http_status'] == 200 and page['snapshot']['title'] == 'Ready'
                and page['snapshot']['text'] == 'Ready', 'The active session produced a different document')
    ready = time.perf_counter_ns()

    memory = []
    if track == 'memory':
        for _ in range(5):
            memory.append(sample(client, binary.with_name('rook-worker'), expected_workers))
            time.sleep(.005)
    for session in reversed(sessions):
        require(tool('session_close', session=session) == {'closed': session}, 'Session failed to close')
    closed = time.perf_counter_ns()
    require(not list(descendants(pid)), 'An owned worker remained after close')
    require(requests[prior_requests:] == (['/page'] if load_page else []), 'Unexpected HTTP transcript')
    cpu = None
    if before_cpu is not None:
        after_cpu = collect(pid)
        require(len(before_cpu['processes']) == len(after_cpu['processes']) == 1,
                'CPU bounds require the worker lifetimes to end within the workflow')
        cpu = delta(before_cpu, after_cpu)
    return {'correct': True, 'ready_ms': (ready-started)/1e6, 'lifecycle_ms': (closed-started)/1e6,
            'tree_cpu_ms': cpu, 'settled_memory_samples': memory}


def compare(binaries, load_page, runs, reverse):
    requests = []

    class Fixture(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def do_GET(self):
            requests.append(self.path)
            self.send_response(200)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Content-Length', str(len(DOCUMENT)))
            self.end_headers()
            self.wfile.write(DOCUMENT)

    order = tuple(binaries)[::-1] if reverse else tuple(binaries)
    with ExitStack() as stack:
        origin = stack.enter_context(server(Fixture))
        clients = {}
        for key in order:
            client = McpClient([binaries[key], 'mcp', '--allow-loopback-origin', origin])
            stack.callback(client.close)
            client.initialize()
            clients[key] = client

        def one(key, track):
            count = SLOTS if key == 'baseline' else int(load_page)
            return workflow(clients[key], binaries[key], origin+'/page', load_page, count, requests, track)

        warmups = {key: one(key, 'warmup') for key in order}
        result = {key: {'timing': [], 'memory': [], 'throughput': []} for key in order}
        for track, count in [('timing', runs), ('memory', 5), ('throughput', 5)]:
            for index in range(count):
                for key in order if index % 2 == 0 else order[::-1]:
                    if track == 'throughput':
                        start = time.perf_counter_ns()
                        rows = [one(key, track) for _ in range(10)]
                        result[key][track].append({'samples': rows,
                            'workflows_per_second': 1e10/(time.perf_counter_ns()-start)})
                    else:
                        result[key][track].append(one(key, track))

    summary = {}
    for key, rows in result.items():
        ready = [row['ready_ms'] for row in rows['timing']]
        rss = [max(s['tree_rss_bytes'] for s in row['settled_memory_samples']) for row in rows['memory']]
        summary[key] = dict(correct_workflows=1+runs+5+50, p50_ready_ms=median(ready),
                            p95_ready_ms=percentile(ready,.95),
                            median_lifecycle_cpu_ms=median(row['tree_cpu_ms'] for row in rows['timing']),
                            median_settled_tree_rss_bytes=median(rss),
                            worker_count=rows['memory'][0]['settled_memory_samples'][0]['worker_count'],
                            serial_workflows_per_second=median(batch['workflows_per_second'] for batch in rows['throughput']))
    expected_requests = Counter({'/page': 2*(1+runs+5+50)}) if load_page else Counter()
    require(Counter(requests) == expected_requests, requests)
    return dict(summary=summary, warmups=warmups, samples=result, http_requests=dict(Counter(requests)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', type=Path, required=True)
    parser.add_argument('--rook', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--runs', type=int, default=30)
    parser.add_argument('--reverse', action='store_true')
    args = parser.parse_args()
    require(1 <= args.runs <= 100, 'Expected 1..100 timing trials')
    binaries = dict(baseline=args.baseline.resolve(), rook=args.rook.resolve())

    def pins():
        return dict(source_files_sha256=frozen(), executables_sha256={
            engine: {name: sha256(binary.with_name(name).read_bytes()).hexdigest()
                     for name in ('rook', 'rook-worker')} for engine, binary in binaries.items()})

    before = pins()
    results = {}
    profiles = (('all_empty', False), ('one_loaded', True))
    for name, load_page in profiles[::-1] if args.reverse else profiles:
        results[name] = compare(binaries, load_page, args.runs, args.reverse)
        print(f'{name} completed', flush=True)
    require(pins() == before, 'Inputs changed during measurements')
    output = dict(generated_utc=datetime.now(timezone.utc).isoformat(), host=platform.platform(),
                  git_commit=subprocess.check_output(['git','rev-parse','HEAD'], cwd=ROOT, text=True).strip(),
                  scope='Same four MCP session slots. A fixture either opens one identical page or performs zero HTTP. '
                  'RSS sums broker and all descendants at the settled milestone. CPU and throughput include teardown.',
                  timing_runs=args.runs, reverse=args.reverse, inputs_unchanged=True, results=results, **before)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(output, indent=2)+'\n')


if __name__ == '__main__':
    main()
