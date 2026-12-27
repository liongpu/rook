#!/usr/bin/env python3
"""Paired MCP benchmark for actual back/forward with identical GETs and outputs."""

import argparse
from contextlib import ExitStack
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
import os
from pathlib import Path
import platform
from statistics import median
import subprocess
import sys
import time

sys.dont_write_bytecode = True

from benchmark_browsers import percentile, probe_memory_sampler
from benchmark_warm_browsers import Browser, Mismatch, trial
from check_session_open import require, server
from checkpoint import frozen

ROOT = Path(__file__).resolve().parents[1]
ENGINES = ('rook', 'obscura')
STEPS = [('navigate','/a','A'),('navigate','/b','B'),('browser_back','/a','A'),('browser_forward','/b','B')]
EXPRESSION = 'JSON.stringify([location.pathname, document.title, document.querySelector("h1").textContent])'


class HistoryBrowser(Browser):
    def __init__(self, engine, binary, origin, requests):
        super().__init__(engine, binary, origin, {})
        self.requests = requests

    def workflow(self, _profile, origin):
        start = len(self.requests)
        outputs = []
        for operation, path, title in STEPS:
            if self.engine == 'rook':
                if operation == 'navigate':
                    self.rook('navigate', url=origin+path, capture_snapshot=False)
                else:
                    self.rook('history', delta=-1 if operation=='browser_back' else 1, capture_snapshot=False)
                result = self.rook('evaluate', source=EXPRESSION, capture_snapshot=False)
                actual = json.loads(result['page']['result'])
            else:
                if operation == 'navigate':
                    self.navigate(origin+path)
                else:
                    self.client.tool(operation)
                actual = self.evaluate(EXPRESSION)
            if actual != [path,title,title]:
                raise Mismatch(operation+' semantic output',actual,[path,title,title])
            outputs.append(actual)
        requests = self.requests[start:]
        expected = [['GET',path,200] for _,path,_ in STEPS]
        if requests != expected:
            raise Mismatch('HTTP method, destination and status for each visit',requests,expected)
        return dict(actual=outputs, http_requests=requests)


def fixture(delay, requests):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*_):
            pass

        def do_GET(self):
            if self.path not in ('/a','/b'):
                self.send_error(404)
                return
            title = self.path[1].upper()
            content = f'<!doctype html><title>{title}</title><h1>{title}</h1>'.encode()
            if delay:
                time.sleep(delay/1000)
            requests.append(['GET',self.path,200])
            self.send_response(200)
            self.send_header('Content-Type','text/html; charset=utf-8')
            self.send_header('Cache-Control','no-store')
            self.send_header('Content-Length',str(len(content)))
            self.end_headers()
            self.wfile.write(content)
    return server(Handler)


def measure(binaries, delay, runs, reverse, *, profile_name='back-forward', browser_factory=HistoryBrowser,
            fixture_factory=fixture, requests_per_workflow=4, memory_minimums=None, engines=ENGINES):
    order = engines[::-1] if reverse else engines
    profile = {'name':f'{profile_name}-{delay}ms'}
    raw = {engine: [] for engine in engines}
    batches = {engine: [] for engine in engines}
    requests = {engine: [] for engine in engines}
    browsers, origins, warmups, versions, cleanup = {}, {}, {}, {}, {}

    def close(engine, browser):
        browser.close()
        cleanup[engine] = browser.client.proc.returncode

    def perform(engine, track, index):
        row = trial(browsers[engine],profile,origins[engine],track,index,
                    memory_minimum=(memory_minimums or {}).get(engine))
        row['engine'] = engine
        return row

    with ExitStack() as stack:
        for engine in order:
            origins[engine] = stack.enter_context(fixture_factory(delay,requests[engine]))
            browser = browser_factory(engine,binaries[engine],origins[engine],requests[engine])
            stack.callback(close,engine,browser)
            browsers[engine] = browser
            versions[engine] = browser.info['initialize']['serverInfo']
            warmups[engine] = perform(engine,'warmup',0)
        for track,count in (('timing',runs),('memory',5),('throughput',5)):
            for index in range(count):
                for engine in order if index%2 == 0 else order[::-1]:
                    if track != 'throughput':
                        raw[engine].append(perform(engine,track,index))
                        continue
                    started = time.perf_counter_ns()
                    samples = [perform(engine,track,index*10+i) for i in range(10)]
                    elapsed = (time.perf_counter_ns()-started)/1e9
                    batches[engine].append(dict(samples=samples,workflows_per_second=10/elapsed))

    summary = {}
    for engine in engines:
        timed = [row for row in raw[engine] if row['track']=='timing']
        memory = [row['memory']['sampled_peak_tree_rss_bytes'] for row in raw[engine]
                  if row['correct'] and row.get('memory',{}).get('coverage_met')]
        cpu = [row['tree_cpu_ms'] for row in timed if row['correct'] and row.get('cpu_tree_coverage_met')]
        outcomes = [warmups[engine],*raw[engine],*(row for batch in batches[engine] for row in batch['samples'])]
        correct = len(outcomes)==runs+56 and all(row['correct'] for row in outcomes)
        eligible = correct and len(requests[engine])==requests_per_workflow*len(outcomes) and cleanup[engine]==0
        times = [row['elapsed_ms'] for row in timed] if eligible else []
        summary[engine] = dict(eligible=eligible, correct_workflows=sum(row['correct'] for row in outcomes),
                               p50_ms=median(times) if times else None,p95_ms=percentile(times,.95) if times else None,
                               median_tree_cpu_ms=median(cpu) if eligible and len(cpu)==runs else None,
                               median_sampled_peak_tree_rss_bytes=median(memory) if eligible and len(memory)==5 else None,
                               serial_workflows_per_s=median(batch['workflows_per_second'] for batch in batches[engine]) if eligible else None,
                               median_response_bytes=median(row['response_bytes'] for row in timed) if eligible else None,
                               median_rpc_count=median(len(row['rpc']) for row in timed) if eligible else None,
                               cpu_coverage_trials=len(cpu),memory_coverage_trials=len(memory))
    return dict(summary=summary,samples=raw,batches=batches,warmups=warmups,http_requests=requests,
                server_info=versions,cleanup=cleanup)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rook',type=Path,required=True)
    parser.add_argument('--obscura',type=Path,default=ROOT/'target/obscura-baseline/obscura')
    parser.add_argument('--runs',type=int,default=30)
    parser.add_argument('--reverse',action='store_true')
    parser.add_argument('--output',type=Path,required=True)
    args = parser.parse_args()
    require(1<=args.runs<=100,'Timing trials must be in [1,100]')
    binaries = dict(rook=args.rook.resolve(),obscura=args.obscura.resolve())

    def inputs():
        files = {*binaries.values(),binaries['rook'].with_name('rook-worker')}
        return dict(source_files_sha256=frozen(),executables_sha256={path.name:sha256(path.read_bytes()).hexdigest() for path in sorted(files)})

    before = inputs()
    expected_obscura = 'f38b86b84c97e679f20ef814eeb26198bfbd6451fe7a7fcadf4c3049395b012f'
    require(before['executables_sha256'].get('obscura')==expected_obscura,'Obscura v0.2.9 binary pin mismatch')
    load = os.getloadavg()
    memory = probe_memory_sampler()
    require(memory['verified'],'Memory sampler could not identify a delayed descendant')
    results = {}
    for delay in (25,0) if args.reverse else (0,25):
        results[delay] = measure(binaries,delay,args.runs,args.reverse)
        print(f'{delay} ms response-header delay complete',flush=True)
    unchanged = before==inputs()
    report = dict(generated_utc=datetime.now(timezone.utc).isoformat(),host=platform.platform(),
                  git_commit=subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip(),
                  scope='Already initialized MCP sessions. Eight calls per workflow: four visits (navigate, navigate, back, forward) and four matching semantic reads. Identical HTTP GET methods, paths and statuses required. Wire output and isolation models differ.',
                  load_averages=dict(before=load,after=os.getloadavg()),reverse=args.reverse, timing_runs=args.runs,
                  memory_runs=5,throughput_batches=5,batch_size=10,inputs_unchanged=unchanged,memory_probe=memory,
                  results=results,**before)
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(report,indent=2)+'\n')
    require(unchanged,'Frozen benchmark inputs changed')
    require(all(row['eligible'] for case in results.values() for row in case['summary'].values()),
            'One or more engine profiles are ineligible; see captured samples')


if __name__ == '__main__':
    main()
