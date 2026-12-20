#!/usr/bin/env python3
"""Compare cold workers opened through an already initialized MCP broker."""

import argparse
from collections import Counter
from contextlib import ExitStack
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
from pathlib import Path
import json
import os
import platform
from statistics import median
import subprocess
import sys
import time

sys.dont_write_bytecode = True

from benchmark_browsers import percentile, probe_memory_sampler
from benchmark_warm_browsers import Memory
from check_session_open import server, require
from checkpoint import frozen
from mcp_client import McpClient
from tree_cpu import collect, delta, CpuCoverageError

ROOT = Path(__file__).resolve().parents[1]
PATHS = ('baseline_separate', 'current_separate', 'current_combined')
DELAYS = (0, 25, 100)


def workflow(client, mode, url, track, reference):
    def tool(name, **params):
        return json.loads(client.tool('rook_'+name, params))

    client.metrics.clear()
    pid = client.proc.pid
    cpu = None
    cpu_error = None
    if track == 'timing':
        try:
            cpu = collect(pid)
        except CpuCoverageError as error:
            cpu_error = str(error)
    sampler = Memory(pid, 2) if track == 'memory' else None
    if sampler:
        sampler.thread.start()
    try:
        start = time.perf_counter_ns()
        if mode == 'current_combined':
            response = tool('session_create', url=url)
            session = response['session']
        else:
            session = tool('session_create')['session']
            response = tool('navigate', session=session, url=url)
        opened = time.perf_counter_ns()
        open_calls = len(client.metrics)
        require(tool('session_close', session=session) == {'closed':session}, 'Session did not close')
        closed = time.perf_counter_ns()
    finally:
        memory = sampler.finish() if sampler else None
    cpu_ms = None
    if cpu is not None:
        try:
            after = collect(pid)
            require(len(cpu['processes']) == len(after['processes']) == 1, 'A workflow left a worker alive')
            cpu_ms = delta(cpu, after)
        except CpuCoverageError as error:
            cpu_error = str(error)

    page = response['page']
    require(response['document'] == 1 and page['ok'] is True and page['url'] == url
            and page['http_status'] == 200 and page['snapshot']['title'] == 'Ready'
            and page['snapshot']['text'] == 'Ready 20', (mode, response))
    semantic_page = {key: value for key, value in page.items() if key not in ('execution_us', 'heap_used_bytes')}
    semantic_response = {**response, 'page': semantic_page}
    comparable = json.dumps(semantic_response, ensure_ascii=False, sort_keys=True).replace(session, '<session>')
    outcome = sha256(comparable.encode()).hexdigest()
    require(reference is None or outcome == reference, (mode, 'Mismatched normalized first-page response', comparable))
    require(open_calls == (1 if mode == 'current_combined' else 2), (mode, open_calls))
    return dict(track=track, first_page_ms=(opened-start)/1e6, lifecycle_ms=(closed-start)/1e6,
                result_sha256=outcome, open_calls=open_calls, wire=list(client.metrics),
                tree_lifecycle_cpu_ms=cpu_ms, cpu_error=cpu_error, memory=memory)


def measure(clients, url, runs, reverse):
    order = PATHS[::-1] if reverse else PATHS
    samples = {mode: [] for mode in PATHS}
    batches = {mode: [] for mode in PATHS}
    warmups = {}
    reference = None
    for mode in order:
        row = workflow(clients[mode], mode, url, 'warmup', reference)
        reference = row['result_sha256']
        warmups[mode] = row
    for track, count in (('timing', runs), ('memory', 5), ('throughput', 5)):
        for index in range(count):
            shift = index % len(order)
            for mode in order[shift:]+order[:shift]:
                if track != 'throughput':
                    samples[mode].append(workflow(clients[mode], mode, url, track, reference))
                    continue
                started = time.perf_counter_ns()
                measured = [workflow(clients[mode], mode, url, track, reference) for _ in range(10)]
                seconds = (time.perf_counter_ns()-started)/1e9
                batches[mode].append(dict(samples=measured, workflows_per_second=len(measured)/seconds))

    summary = {}
    for mode in PATHS:
        timing = [row for row in samples[mode] if row['track'] == 'timing']
        cpu = [row['tree_lifecycle_cpu_ms'] for row in timing if row['tree_lifecycle_cpu_ms'] is not None]
        rss = [row['memory']['sampled_peak_tree_rss_bytes'] for row in samples[mode]
               if row['memory'] and row['memory']['coverage_met']]
        elapsed = [row['first_page_ms'] for row in timing]
        summary[mode] = dict(p50_first_page_ms=median(elapsed), p95_first_page_ms=percentile(elapsed, .95),
                             p50_lifecycle_ms=median(row['lifecycle_ms'] for row in timing),
                             median_tree_lifecycle_cpu_ms=median(cpu) if len(cpu) == runs else None,
                             median_sampled_peak_tree_rss_bytes=median(rss) if len(rss) == 5 else None,
                             cpu_coverage_trials=len(cpu), memory_coverage_trials=len(rss),
                             serial_workflows_per_s=median(batch['workflows_per_second'] for batch in batches[mode]),
                             open_rpc_calls=timing[0]['open_calls'])
    return dict(summary=summary, samples=samples, batches=batches, warmups=warmups)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', type=Path, required=True)
    parser.add_argument('--rook', type=Path, required=True)
    parser.add_argument('--runs', type=int, default=30)
    parser.add_argument('--reverse', action='store_true')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    require(1 <= args.runs <= 100, 'Timing trials must be in [1, 100]')
    baseline, current = args.baseline.resolve(), args.rook.resolve()
    binaries = {'baseline': baseline, 'current': current}

    def pins():
        return dict(source_files_sha256=frozen(), executables_sha256={
            label: {name: sha256(binary.with_name(name).read_bytes()).hexdigest() for name in ('rook', 'rook-worker')}
            for label, binary in binaries.items()})

    before = pins()
    load_start = os.getloadavg()
    fixture = (ROOT/'benchmarks/fixtures/inline-dom.html').read_bytes()
    captured = Counter()
    memory_probe = probe_memory_sampler()
    require(memory_probe['verified'], 'Process-tree memory probe did not pass')

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            delay = int(self.path.strip('/'))
            require(delay in DELAYS, self.path)
            if delay:
                time.sleep(delay/1000)
            self.send_response(200)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Content-Length', str(len(fixture)))
            self.end_headers()
            self.wfile.write(fixture)
            captured[delay] += 1

    results = {}
    for delay in DELAYS[::-1] if args.reverse else DELAYS:
        with ExitStack() as stack:
            origin = stack.enter_context(server(Handler))
            clients = {}
            for mode in PATHS[::-1] if args.reverse else PATHS:
                binary = baseline if mode == 'baseline_separate' else current
                client = McpClient([binary, 'mcp', '--allow-loopback-origin', origin])
                stack.callback(client.close)
                client.initialize()
                clients[mode] = client
            results[delay] = measure(clients, origin+'/'+str(delay), args.runs, args.reverse)
        print(f'{delay} ms header delay complete', flush=True)
    require(captured == {delay: len(PATHS)*(1+args.runs+5+50) for delay in DELAYS}, captured)
    require(before == pins(), 'Source or binaries changed during measurement')
    report = dict(generated_utc=datetime.now(timezone.utc).isoformat(),
                  git_commit=subprocess.check_output(['git', 'rev-parse', 'HEAD'], text=True, cwd=ROOT).strip(),
                  host=platform.platform(), load_averages=dict(before=load_start, after=os.getloadavg()),
                  scope='Already initialized MCP brokers. Each workflow starts a new sandboxed worker and validates '
                        'the initial page payload after normalizing session identifiers and omitting V8 telemetry fields. '
                        'First-page latency excludes close. CPU and serial throughput include close and reap. '
                        'RSS is sampled for the whole tree on a separate track. Owned HTTP fixtures on a shared host.',
                  timing_runs=args.runs, memory_runs=5, throughput_batches=5, batch_size=10,
                  reverse=args.reverse, results=results, http_requests=captured, memory_probe=memory_probe,
                  inputs_unchanged=True, **before)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2)+'\n')


if __name__ == '__main__':
    main()
