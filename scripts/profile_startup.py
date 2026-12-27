#!/usr/bin/env python3
"""Bounded phase diagnostics; instrumented timings never qualify as speed wins."""
import sys
sys.dont_write_bytecode = True
import argparse
import datetime
import hashlib
import json
import os
import signal
import statistics
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit, parse_qs
from checkpoint import frozen

R = Path(__file__).resolve().parents[1]
MARKER = '__rook_startup_profile_v1__'

def require(ok, message):
    if not ok:
        raise RuntimeError(message)

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def percentile(values, fraction):
    a = sorted(values)
    index = (len(a)-1)*fraction
    lo = int(index)
    return a[lo]+(a[min(lo+1, len(a)-1)]-a[lo])*(index-lo)


def check_normal_evidence(evidence, source_pins, cases, runs):
    expected = [(task['name'], delay, trial) for task, delay in cases for trial in range(runs)]
    observed = [(row['task'], row['delay_ms'], row['trial']) for row in evidence['samples']]
    require(evidence['inputs_unchanged'] and evidence['source_files_sha256'] == source_pins
            and evidence['normal_trace_bytes_absent'] and evidence['runs_per_case'] == runs,
            'Recorded normal inputs do not match this run')
    require(observed == expected and all(row['engine'] == 'normal' and row['correct']
                                         and row['elapsed_ms'] > 0 and not row['marks']
                                         and not row['stderr'] and not row['phases_ms']
                                         for row in evidence['samples']),
            'Recorded normal observations are incomplete or contain trace output')
    requests = [(row['path'], row['bytes'], row['sha256']) for row in evidence['http_requests']]
    expected_requests = []
    for task, delay in cases:
        data = (R/'benchmarks/fixtures'/task['fixture']).read_bytes()
        path = '/'+task['fixture']+'?delay='+str(delay)
        expected_requests.extend([(path, len(data), hashlib.sha256(data).hexdigest())]*runs)
    require(requests == expected_requests, 'Recorded normal requests do not match the exact fixture bytes and order')
    pins = evidence['input_sha256']
    require(isinstance(pins, dict) and {Path(path).name for path in pins} == {'rook', 'rook-worker'}
            and len(pins) == 2 and all(len(digest) == 64 and all(c in '0123456789abcdef' for c in digest)
                                       for digest in pins.values()),
            'Recorded normal executable hashes are missing or invalid')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--profile')
    parser.add_argument('--normal')
    sequential = parser.add_mutually_exclusive_group()
    sequential.add_argument('--record-normal', action='store_true',
                            help='Run and record only the ordinary executable pair')
    sequential.add_argument('--normal-evidence', type=Path,
                            help='Use an earlier ordinary-pair recording with the current diagnostic pair')
    parser.add_argument('--build-proof', type=Path, default=R/'target/startup-profile-build.json')
    parser.add_argument('--runs', type=int, default=30)
    parser.add_argument('--output', default='reports/latest/startup-profile.json')
    args = parser.parse_args()
    if args.record_normal == bool(args.profile):
        parser.error('Provide --profile or --record-normal')
    if args.normal_evidence and args.normal:
        parser.error('Use --normal or --normal-evidence for the ordinary observations')
    require(1 <= args.runs <= 60, 'Diagnostic count bound')
    binaries = {}
    if args.normal_evidence is None:
        binaries['normal'] = Path(args.normal or 'target/release/rook').resolve()
    if args.profile:
        binaries['profile'] = Path(args.profile).resolve()
    pins = {n: {str(p): digest(p) for p in [b, b.with_name('rook-worker')]} for n, b in binaries.items()}
    before = frozen()
    proof = None
    if args.profile:
        proof = json.loads((R/args.build_proof).read_text())
        require(proof['inputs_unchanged'] and proof['source_files_sha256'] == before
                and proof['diagnostic_pair_sha256'] == pins['profile'], 'Diagnostic build source/pair mismatch')
    for engine, binary in binaries.items():
        for p in [binary, binary.with_name('rook-worker')]:
            require((MARKER.encode() in p.read_bytes()) == (engine == 'profile'), 'Trace must compile out of normal binaries')
    tasks = json.loads((R/'benchmarks/tasks.json').read_text())[:2]
    cases = [(tasks[0], 0), (tasks[1], 0), (tasks[1], 30)]
    recorded = None
    if args.normal_evidence:
        recorded = json.loads((R/args.normal_evidence).read_text())
        check_normal_evidence(recorded, before, cases, args.runs)
    requests, samples = [], []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass
        def do_GET(self):
            parsed = urlsplit(self.path)
            delay = int(parse_qs(parsed.query).get('delay', ['0'])[0])
            require(delay in [0, 30] and parsed.path.lstrip('/') in {t['fixture'] for t in tasks}, 'Owned path/header delay')
            time.sleep(delay/1000)
            data = (R/'benchmarks/fixtures'/parsed.path.lstrip('/')).read_bytes()
            requests.append(dict(path=self.path, bytes=len(data), sha256=hashlib.sha256(data).hexdigest()))
            self.send_response(200)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Cache-Control', 'no-store')
            self.send_header('Content-Length', str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    origin = 'http://127.0.0.1:'+str(server.server_port)
    try:
        for task, delay in cases:
            for trial in range(args.runs):
                order = list(binaries)
                if trial % 2:
                    order.reverse()
                for engine in order:
                    cmd = [str(binaries[engine]), 'open', origin+'/'+task['fixture']+'?delay='+str(delay), '--eval', task['expression'], '--result-only', '--allow-loopback-origin', origin, '--json']
                    wall, start = time.time_ns(), time.perf_counter_ns()
                    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
                    try:
                        stdout, stderr = proc.communicate(timeout=10)
                    finally:
                        if proc.poll() is None:
                            os.killpg(proc.pid, signal.SIGKILL)
                            proc.communicate(timeout=2)
                    elapsed, end = (time.perf_counter_ns()-start)/1e6, time.time_ns()
                    try:
                        response = json.loads(stdout)
                        correct = proc.returncode == 0 and response['ok'] and json.loads(response['result']) == task['expected']
                    except (ValueError, KeyError, TypeError) as error:
                        response = dict(parse_error=repr(error))
                        correct = False
                    if not correct:
                        failure = dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),kind='startup diagnostic output failure',engine=engine,task=task['name'],delay_ms=delay,trial=trial,command=cmd,returncode=proc.returncode,response=response,expected=task['expected'],stdout=stdout[-524288:].decode('utf-8','replace'),stderr=stderr[-16384:].decode('utf-8','replace'),stdout_bytes=len(stdout),stderr_bytes=len(stderr),completed_samples=samples,http_requests=requests,source_files_sha256=before,pair_sha256=pins)
                        (R/'target/startup-profile-failure.json').write_text(json.dumps(failure,indent=2)+'\n')
                        raise RuntimeError('Diagnostic output mismatch; exact failure saved to target/startup-profile-failure.json: '+json.dumps(dict(engine=engine,task=task['name'],trial=trial,returncode=proc.returncode,response=response)))
                    marks = []
                    for line in stderr.decode('utf-8', 'replace').splitlines():
                        try:
                            row = json.loads(line)
                        except ValueError:
                            continue
                        if row.get('marker') == MARKER:
                            marks.append(row)
                    require(bool(marks) == (engine == 'profile'), 'Trace mode/output mismatch')
                    phases = {}
                    if marks:
                        workers = {r['pid'] for r in marks if r['label'] == 'worker.enter'}
                        require(len(workers) == 1, 'Exactly one owned worker trace')
                        worker_pid = next(iter(workers))
                        require(worker_pid != proc.pid and {r['pid'] for r in marks} == {proc.pid, worker_pid}, 'Trace process identity')
                        for pid in [proc.pid, worker_pid]:
                            group = [r for r in marks if r['pid'] == pid]
                            require(0 < len(group) <= 24 and [r['index'] for r in group] == list(range(len(group))), 'Sequential bounded trace')
                            require([r['elapsed_us'] for r in group] == sorted(r['elapsed_us'] for r in group), 'Monotonic within-process trace')
                        cli = {r['label']: r for r in marks if r['pid'] == proc.pid}
                        worker = {r['label']: r for r in marks if r['pid'] == worker_pid}
                        for name, a, b in [('broker', 'cli.broker.begin', 'cli.broker.end'), ('spawn_call', 'cli.worker_spawn.begin', 'cli.worker_spawn.end'), ('guarded_spawn_to_fetch', 'cli.worker_spawn.end', 'cli.fetch.begin'), ('fetch', 'cli.fetch.begin', 'cli.fetch.end'), ('load_IPC', 'cli.load.begin', 'cli.load.reply'), ('session_drop', 'cli.session_drop.begin', 'cli.session_drop.end')]:
                            phases[name] = (cli[b]['elapsed_us']-cli[a]['elapsed_us'])/1000
                        for name, a, b in [('V8_platform', 'worker.v8_platform.begin', 'worker.v8_platform.end'), ('isolate', 'worker.isolate.begin', 'worker.isolate.end'), ('context', 'worker.context.begin', 'worker.context.end')]:
                            phases[name] = (worker[b]['elapsed_us']-worker[a]['elapsed_us'])/1000
                        if 'worker.ipc.spawned' in worker:
                            ipc = worker['worker.ipc.spawned']['elapsed_us']
                            platform = worker['worker.v8_platform.begin']['elapsed_us']
                            require(ipc <= platform, 'Worker IPC threads must be launched before managed V8 preparation')
                            phases['worker_entry_to_IPC_spawn'] = ipc/1000
                        phases.update(before_main_approx=(cli['cli.enter']['unix_ns']-wall)/1e6, launcher_to_worker_approx=(worker['worker.enter']['unix_ns']-cli['cli.worker_spawn.begin']['unix_ns'])/1e6, after_context_to_reply_approx=(cli['cli.load.reply']['unix_ns']-worker['worker.context.end']['unix_ns'])/1e6, after_run_approx=(end-cli['cli.run.return']['unix_ns'])/1e6)
                        require(all(-.1 <= v <= elapsed+5 for v in phases.values()), 'Diagnostic clock/timeline mismatch')
                    else:
                        require(not stderr, 'Normal pair must not emit startup diagnostics')
                    samples.append(dict(engine=engine, task=task['name'], delay_ms=delay, trial=trial, correct=True, elapsed_ms=elapsed, phases_ms=phases, marks=marks, stderr=stderr.decode('utf-8', 'replace')))
        if args.profile:
            # Check argument rejection outside the timed samples.
            rejected_source = subprocess.run(
                [str(binaries['profile']), 'open', origin+'/'+tasks[0]['fixture'], '--eval', 'x'*65537,
                 '--allow-loopback-origin', origin, '--result-only', '--json'],
                capture_output=True, text=True, timeout=10)
            rejected_page = json.loads(rejected_source.stdout)
            rejected_marks = [json.loads(line) for line in rejected_source.stderr.splitlines()
                              if MARKER in line]
            require(rejected_source.returncode != 0 and not rejected_page['ok']
                    and 'source byte limit' in rejected_page['error'], 'Oversized source unexpectedly accepted')
            require([record['label'] for record in rejected_marks] == ['cli.enter', 'cli.run.return']
                    and len({record['pid'] for record in rejected_marks}) == 1,
                    'Oversized source entered broker/worker startup')
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=2)
    require(len(requests) == len(cases)*args.runs*len(binaries), 'Exact diagnostic HTTP request count')
    require(all(digest(Path(n)) == h for group in pins.values() for n, h in group.items()) and frozen() == before, 'Profile inputs/pair drift')
    path = R/args.output
    path.parent.mkdir(parents=True, exist_ok=True)
    if args.record_normal:
        evidence = dict(source_files_sha256=before, input_sha256=pins['normal'], inputs_unchanged=True,
                        normal_trace_bytes_absent=True, runs_per_case=args.runs, samples=samples,
                        http_requests=requests)
        check_normal_evidence(evidence, before, cases, args.runs)
        path.write_text(json.dumps(evidence, indent=2)+'\n')
        print(f'All {len(samples)} ordinary startup outputs correct and trace-free')
        return
    if recorded is not None:
        samples = recorded['samples'] + samples
        requests = recorded['http_requests'] + requests
        pins['normal'] = recorded['input_sha256']
    summary = []
    for task, delay in cases:
        group = [r for r in samples if r['task'] == task['name'] and r['delay_ms'] == delay]
        phases = [r['phases_ms'] for r in group if r['engine'] == 'profile']
        summary.append(dict(task=task['name'], delay_ms=delay, normal_p50_ms=statistics.median(r['elapsed_ms'] for r in group if r['engine'] == 'normal'), instrumented_p50_ms=statistics.median(r['elapsed_ms'] for r in group if r['engine'] == 'profile'), phase_p50_ms={k: statistics.median(r[k] for r in phases) for k in phases[0]}, phase_p95_ms={k: percentile([r[k] for r in phases], .95) for k in phases[0]}))
    report = dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(), scope='Compile-time-only startup diagnostics on owned HTTP fixtures with the original pre-exec deny-default sandbox launcher. Instrumentation and fixture/host contention have overhead; intervals overlap. Cross-process Unix times are approximate alignment. No speed win, CPU/RSS comparison, isolated attribution or security equivalence claim.', instrumented_not_benchmark=True, source_files_sha256=before, input_sha256=pins['normal'], diagnostic_pair_sha256=pins['profile'], diagnostic_build_proof=proof, inputs_unchanged=True, normal_trace_bytes_absent=True, runs_per_case=args.runs, summary=summary, samples=samples, http_requests=requests,
                  oversized_source_rejected=dict(returncode=rejected_source.returncode, error=rejected_page['error'], marks=rejected_marks))
    report['observation_order'] = 'ordinary-then-diagnostic' if recorded is not None else 'alternating'
    if recorded is not None:
        report['ordinary_recording_sha256'] = digest(R/args.normal_evidence)
    path.write_text(json.dumps(report, indent=2)+'\n')
    print('All '+str(len(samples))+' startup diagnostics correct; normal pair has no trace bytes')

if __name__ == '__main__':
    main()
