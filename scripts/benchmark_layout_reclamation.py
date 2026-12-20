#!/usr/bin/env python3
"""Measure a matched page after large decoded images leave its layout."""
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
import struct
import subprocess
import sys
import time
import zlib

import psutil

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'scripts'))
from benchmark_browsers import descendants, percentile
from check_session_open import require, server
from checkpoint import frozen
from mcp_client import McpClient
from tree_cpu import collect, delta

WIDTH, HEIGHT = 1536, 1024
COLORS = (b'\x25\x52\x9b\xff', b'\x91\x57\x54\xff', b'\x31\x72\x2e\xff')
DOCUMENT = (b'<!doctype html><title>Decoded images</title>'
            b'<style>img{display:block;width:180px;height:120px}</style>'
            b'<p id=status>Still active</p><img src=/image-1.png><img src=/image-2.png><img src=/image-3.png>'
            b'<script>window.addEventListener("load",()=>document.body.dataset.ready="yes")</script>')
PATHS = ['/page', '/image-1.png', '/image-2.png', '/image-3.png',
         '/replacement-1.png', '/replacement-2.png']
REPLACE = """
const replacement = [...document.querySelectorAll('img')].slice(0, 2);
let loaded = 0;
for (const [i, image] of replacement.entries()) {
    image.onload = () => { if (++loaded === 2) document.body.dataset.replaced = 'yes'; };
    image.src = '/replacement-' + (i + 1) + '.png';
}
JSON.stringify('armed')
"""
NATURAL = 'JSON.stringify(Array.from(document.querySelectorAll("img"), i => [i.naturalWidth,i.naturalHeight]))'
MOUNTED = 'JSON.stringify(Array.from(document.querySelectorAll("img"), i => [i.naturalWidth,i.naturalHeight,i.getBoundingClientRect().width,i.getBoundingClientRect().height]))'
RELEASE = 'const images=Array.from(document.querySelectorAll("img"));for(const image of images)image.removeAttribute("src");JSON.stringify([document.querySelector("#status").textContent,images.map(i=>[i.complete,i.naturalWidth])])'


def png(color):
    def chunk(name, data):
        return struct.pack('>I',len(data)) + name + data + struct.pack('>I',zlib.crc32(name+data))
    return (b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',WIDTH,HEIGHT,8,6,0,0,0))
            +chunk(b'IDAT',zlib.compress((b'\0'+color*WIDTH)*HEIGHT))
            +chunk(b'IEND',b''))


def measure_memory(pid):
    broker = psutil.Process(pid)
    children = list(descendants(pid))
    require(len(children) == 1 and children[0].name() == 'rook-worker', 'Missing owned worker')
    return sum(process.memory_info().rss for process in [broker,*children])


def exercise(client, url, hits, track):
    def tool(name, **args):
        return json.loads(client.tool('rook_'+name,args))
    client.metrics.clear()
    pid = client.proc.pid
    before_cpu = collect(pid) if track == 'timing' else None
    before_requests = len(hits)
    before = time.perf_counter_ns()
    opened = tool('session_create',url=url,capture_snapshot=False)
    require(opened['page']['ok'] and opened['page']['http_status']==200, opened)
    sid = opened['session']
    try:
        require(tool('wait',session=sid,selector='[data-ready=yes]',timeout_ms=2000)['condition_met'],
                'Images did not complete')
        def evaluate(source):
            return json.loads(tool('evaluate',session=sid,source=source,capture_snapshot=False)['page']['result'])
        require(evaluate(MOUNTED)==[[WIDTH,HEIGHT,180,120]]*len(COLORS), 'Unexpected decoded geometry')
        if track == 'memory':
            loaded_rss = [measure_memory(pid) for _ in range(5)]
        started = time.perf_counter_ns()
        actual = evaluate(RELEASE)
        released = time.perf_counter_ns()
        require(actual==['Still active',[[True,0]]*len(COLORS)], actual)
        if track == 'memory':
            after_rss = []
            for _ in range(5):
                after_rss.append(measure_memory(pid))
                time.sleep(.006)
        require(evaluate(REPLACE)=='armed','Replacement image handlers were not prepared')
        require(tool('wait',session=sid,selector='[data-replaced=yes]',timeout_ms=2000)['condition_met'],
                'Replacement images did not complete')
        require(evaluate(NATURAL)==[[WIDTH,HEIGHT],[WIDTH,HEIGHT],[0,0]],'Replacement image dimensions differ')
        if track == 'memory':
            replacement_rss = [measure_memory(pid) for _ in range(5)]
        require(evaluate(MOUNTED)==[[WIDTH,HEIGHT,180,120],[WIDTH,HEIGHT,180,120],[0,0,180,120]],
                'Geometry could not rebuild around the replacement images')
    finally:
        require(tool('session_close',session=sid)=={'closed':sid}, 'Session did not close')
    ended = time.perf_counter_ns()
    require(Counter(hits[before_requests:])==Counter(PATHS),hits[before_requests:])
    require(not list(descendants(pid)), 'Worker survived close')
    row = dict(correct=True, release_ms=(released-started)/1e6, lifecycle_ms=(ended-before)/1e6)
    if track == 'timing':
        after_cpu = collect(pid)
        require(len(before_cpu['processes'])==len(after_cpu['processes'])==1,'Incomplete CPU coverage')
        row['tree_cpu_ms'] = delta(before_cpu,after_cpu)
    if track == 'memory':
        row.update(loaded_rss_bytes=loaded_rss, after_release_rss_bytes=after_rss,
                   replacement_before_layout_rss_bytes=replacement_rss)
    return row


def compare(binaries, runs, reverse):
    hits = []
    bodies = {path:png(COLORS[index%len(COLORS)]) for index,path in enumerate(PATHS[1:])}
    bodies['/page'] = DOCUMENT
    require(all(len(web) < 192*1024 for web in bodies.values()), 'Image fixture exceeds decoder input cap')
    order = tuple(binaries)[::-1] if reverse else tuple(binaries)

    class Fixture(BaseHTTPRequestHandler):
        def log_message(self,*_):
            pass

        def do_GET(self):
            hits.append(self.path)
            data = bodies.get(self.path)
            if data is None:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header('Content-Type','text/html; charset=utf-8' if self.path=='/page' else 'image/png')
            self.send_header('Content-Length',str(len(data)))
            self.send_header('Cache-Control','no-store')
            self.end_headers()
            self.wfile.write(data)

    with ExitStack() as stack:
        origin = stack.enter_context(server(Fixture))
        clients = {}
        for engine in order:
            client = McpClient([binaries[engine], 'mcp', '--allow-loopback-origin', origin])
            stack.callback(client.close)
            client.initialize()
            clients[engine] = client

        def one(engine, track):
            return exercise(clients[engine],origin+'/page',hits,track)

        warmups = {engine:one(engine,'warmup') for engine in order}
        records = {engine:{'timing':[],'memory':[],'batches':[]} for engine in order}
        for track,count in [('timing',runs),('memory',5),('batches',5)]:
            for index in range(count):
                for engine in order if index%2 == 0 else order[::-1]:
                    if track=='batches':
                        start = time.perf_counter_ns()
                        samples = [one(engine,track) for _ in range(10)]
                        records[engine][track].append(dict(samples=samples,workflows_per_s=1e10/(time.perf_counter_ns()-start)))
                    else:
                        records[engine][track].append(one(engine,track))
    attempted = 1+runs+5+50
    require(Counter(hits)==Counter(dict.fromkeys(PATHS,2*attempted)),hits)
    summary = {}
    for engine, tracks in records.items():
        timing, memory, batches = tracks['timing'], tracks['memory'], tracks['batches']
        summary[engine] = dict(correct_workflows=attempted,
                               p50_release_ms=median(row['release_ms'] for row in timing),
                               p95_release_ms=percentile([row['release_ms'] for row in timing],.95),
                               p50_lifecycle_ms=median(row['lifecycle_ms'] for row in timing),
                               p95_lifecycle_ms=percentile([row['lifecycle_ms'] for row in timing],.95),
                               median_tree_lifecycle_cpu_ms=median(row['tree_cpu_ms'] for row in timing),
                               loaded_tree_rss_bytes=median(median(row['loaded_rss_bytes']) for row in memory),
                               released_tree_rss_bytes=median(median(row['after_release_rss_bytes']) for row in memory),
                               replacement_tree_rss_bytes=median(median(row['replacement_before_layout_rss_bytes']) for row in memory),
                               median_serial_workflows_per_second=median(row['workflows_per_s'] for row in batches))
    return dict(summary=summary,warmups=warmups,samples=records,request_counts=dict(Counter(hits)),
                fixture_hashes={path:sha256(body).hexdigest() for path,body in bodies.items()})


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline',type=Path,required=True)
    parser.add_argument('--rook',type=Path,required=True)
    parser.add_argument('--runs',type=int,default=30)
    parser.add_argument('--reverse', action='store_true')
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args()
    require(1 <= args.runs <= 100, 'Invalid sample count')
    binaries=dict(baseline=args.baseline.resolve(),rook=args.rook.resolve())

    def pins():
        return dict(source_files_sha256=frozen(), driver_sha256=sha256(Path(__file__).read_bytes()).hexdigest(),
                    executables_sha256={
                        engine:{name:sha256(binary.with_name(name).read_bytes()).hexdigest() for name in ('rook','rook-worker')}
                        for engine,binary in binaries.items()})

    before=pins()
    result=compare(binaries,args.runs,args.reverse)
    require(pins()==before,'Inputs changed during measurement')
    document=dict(generated_utc=datetime.now(timezone.utc).isoformat(),host=platform.platform(),inputs_unchanged=True,
                  git_commit=subprocess.check_output(['git','rev-parse','HEAD'],text=True,cwd=ROOT).strip(),
                  scope='Same three bounded PNG images, then two replacements; equal initial and rebuilt geometry and HTTP transcript. '
                  'Memory is settled summed tree RSS while the same page stays live. CPU and throughput include teardown.',
                  timing_runs=args.runs, reverse=args.reverse, **before, **result)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(document, indent=2)+'\n')
    print(json.dumps(result['summary'],indent=2))


if __name__=='__main__':
    main()
