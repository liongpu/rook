#!/usr/bin/env python3
"""Exact packaged DOM/AI boundary and optional separate CPU/RSS cost tracks."""
import argparse
import datetime
import hashlib
import json
from pathlib import Path
import statistics
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit, parse_qs

sys.dont_write_bytecode = True
from checkpoint import frozen
from mcp_client import McpClient, McpToolError

ROOT = Path(__file__).resolve().parents[1]
CAPACITY_MANIFEST = ROOT / 'benchmarks/dom-capacity.json'


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def body(nodes, limit):
    # Document/html/head/body/doctype are five native nodes. No hidden text or
    # title nodes; the last input occupies exactly nodes-1 in the arena.
    require(6<=nodes<=limit+1,'Owned capacity fixture bound')
    return b'<!doctype html>'+b'<i></i>'*(nodes-6)+b'<input id=tail>'


def main():
    p = argparse.ArgumentParser()
    p.add_argument('rook')
    p.add_argument('--measure',action='store_true')
    p.add_argument('--output')
    p.add_argument('--profile', type=int, action='append', help='Measure only selected sizes from the capacity manifest')
    args = p.parse_args()
    cfg = json.loads(CAPACITY_MANIFEST.read_text())
    limit = cfg['node_limit']
    profiles = args.profile or cfg['profiles']
    require(len(profiles)==len(set(profiles)) and set(profiles)<=set(cfg['profiles']),'Owned capacity profiles')
    binary = Path(args.rook).resolve()
    before = frozen()
    pair = {str(binary.parent/n):hashlib.sha256((binary.parent/n).read_bytes()).hexdigest() for n in ['rook','rook-worker']}
    rows, hits, cleanup, samples, batches, summary = [], [], [], [], [], []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*_):
            pass

        def do_GET(self):
            path = urlsplit(self.path)
            if path.path=='/wide':
                nodes = int(parse_qs(path.query)['nodes'][0])
                data = body(nodes, limit)
            elif path.path=='/bytes-over':
                data = b'x'*(cfg['body_bytes']+1)
            elif path.path=='/work-over':
                data = b'<div>'*100 + b'</never>'*6000
            else:
                data = b'<!doctype html><p id=out>Fresh</p>'
            hits.append(dict(path=self.path,bytes=len(data),sha256=hashlib.sha256(data).hexdigest()))
            self.send_response(200)
            self.send_header('Content-Type','text/html;charset=utf-8')
            self.send_header('Content-Length',str(len(data)))
            self.send_header('Cache-Control','no-store')
            self.end_headers()
            try:
                self.wfile.write(data)
            except (BrokenPipeError,ConnectionResetError):
                pass

    server = ThreadingHTTPServer(('127.0.0.1',0),Handler)
    thread = threading.Thread(target=server.serve_forever)
    thread.start()
    origin = 'http://127.0.0.1:'+str(server.server_port)
    report = dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  scope='Exact native node arena, highest-ID AI fill/dataset, overflow/realm recovery and independent document-byte and variadic-argument bounds. Optional Rook-only capacity costs.',
                  source_files_sha256=before,executables_sha256=pair,limits=cfg,
                  results=rows,HTTP_transfers=hits,cleanup=cleanup,
                  samples=samples,throughput_batches=batches,summary=summary,fatal_error=None)

    class Session:
        def __init__(self):
            self.c = McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
            self.c.initialize()
            self.sid = self.tool('session_create')['session']

        def tool(self,name,**kw):
            if name!='session_create':
                kw.setdefault('session',self.sid)
            return json.loads(self.c.tool('rook_'+name,kw))

        def ev(self,source):
            return self.tool('evaluate',source=source)['page']['result']

        def workflow(self,nodes):
            page = self.tool('navigate',url=origin+'/wide?nodes='+str(nodes))['page']
            require(page['document_complete'] and page['realm_valid'],'Wide document not complete/valid')
            node = next(n for n in page['snapshot']['nodes'] if n['attributes'].get('id')=='tail')
            if 'id' in node:
                require(node['id']==nodes-1,'Highest native ID mismatch')
            self.tool('fill',ref=node['ref'],value='Hello Rook')
            value = json.loads(self.ev('''JSON.stringify((()=>{const n=document.getElementById('tail');
n.dataset.capacity='''+json.dumps(str(nodes))+''';return [n.value,n.dataset.capacity,document.querySelectorAll('*').length];})())'''))
            expected = ['Hello Rook',str(nodes),nodes-2]
            require(value==expected,dict(nodes=nodes,actual=value,expected=expected))
            return dict(correct=True,actual=value,native_last_id=node.get('id'))

        def close(self):
            try:
                self.tool('session_close')
                self.c.close()
            finally:
                if self.c.proc.poll() is None:
                    self.c.abort()
            cleanup.append(dict(root_pid=self.c.proc.pid,exit_code=self.c.proc.returncode,clean_exit=self.c.proc.returncode==0))

    def check(name,actual,expected=True):
        row = dict(name=name,actual=actual,expected=expected,correct=actual==expected)
        rows.append(row)
        require(row['correct'],row)
        print(name,'correct',flush=True)

    def expect_fail(session,name,**kw):
        try:
            session.tool(name,**kw)
        except McpToolError as e:
            return str(e)
        raise RuntimeError('Capacity call unexpectedly succeeded: '+name)

    try:
        if not args.measure:
            s = Session()
            try:
                value = s.workflow(limit)
                check('exact-node-boundary-high-ID-AI-fill-and-dataset',value['actual'],['Hello Rook',str(limit),limit-2])
                check('native-final-node-ID',value['native_last_id'],limit-1)
                error = expect_fail(s,'evaluate',source='try{document.createElement("overflow")}catch{};globalThis.afterQuota=true')
                check('one-node-over-boundary-fatally-rejects','DOM node limit exceeded' in error)
                check('node-overflow-retires-realm',bool(expect_fail(s,'snapshot')))
                s.tool('navigate',url=origin+'/tiny')
                check('node-overflow-fresh-document-recovers',s.ev('document.getElementById("out").textContent'),'Fresh')
                error = expect_fail(s,'navigate',url=origin+'/wide?nodes='+str(limit+1))
                check('HTML-over-node-boundary-rejects','DOM node limit exceeded' in error)
                error = expect_fail(s,'navigate',url=origin+'/bytes-over')
                check('network-document-byte-boundary-rejects','document body limit exceeded' in error)
                error = expect_fail(s,'navigate',url=origin+'/work-over')
                check('parser-work-boundary-independent-of-node-count','HTML tree construction work limit exceeded' in error)
                s.tool('navigate',url=origin+'/tiny')
                error = expect_fail(s,'evaluate',source='try{document.body.append(...Array('+str(cfg['mutation_arguments']+1)+').fill(""))}catch{};globalThis.afterQuota=true')
                check('independent-4096-variadic-argument-bound-remains','DOM argument count limit exceeded' in error)
                s.tool('navigate',url=origin+'/tiny')
                check('all-capacity-errors-recover-with-valid-realm',s.ev('6*7'),'42')
            finally:
                s.close()
            require(len(rows)==10,'Capacity correctness inventory changed')
        else:
            from benchmark_warm_browsers import Memory
            from benchmark_browsers import percentile
            from tree_cpu import collect,delta
            for nodes in profiles:
                s = Session()
                try:
                    report.setdefault('warmups',[]).append(dict(nodes=nodes,**s.workflow(nodes)))
                    for track,count in [('timing',cfg['timing_trials']),('memory',cfg['memory_trials'])]:
                        for index in range(count):
                            row = dict(nodes=nodes,track=track,trial=index,correct=False)
                            memory = Memory(s.c.proc.pid,2) if track=='memory' else None
                            cpu = collect(s.c.proc.pid) if track=='timing' else None
                            if memory:
                                memory.thread.start()
                            started = time.perf_counter_ns()
                            try:
                                row.update(s.workflow(nodes))
                            finally:
                                row['elapsed_ms'] = (time.perf_counter_ns()-started)/1e6
                                if memory:
                                    row['memory'] = memory.finish()
                            if cpu is not None:
                                after = collect(s.c.proc.pid)
                                row.update(cpu_coverage=True,tree_cpu_ms=delta(cpu,after),cpu_before=cpu,cpu_after=after)
                            samples.append(row)
                    for index in range(cfg['throughput_batches']):
                        batch = []
                        started = time.perf_counter_ns()
                        for _ in range(cfg['batch_size']):
                            batch.append(s.workflow(nodes))
                        elapsed = (time.perf_counter_ns()-started)/1e9
                        batches.append(dict(nodes=nodes,batch=index,samples=batch,correct=all(x['correct'] for x in batch),elapsed_s=elapsed,workflows_per_second=len(batch)/elapsed))
                    timing = [x for x in samples if x['nodes']==nodes and x['track']=='timing']
                    memory = [x for x in samples if x['nodes']==nodes and x['track']=='memory']
                    rates = [x for x in batches if x['nodes']==nodes]
                    require(len(timing)==30 and len(memory)==5 and all(x['memory']['coverage_met'] for x in memory) and len(rates)==5,'Full capacity measurement coverage required')
                    summary.append(dict(nodes=nodes,correct_workflows=len(timing)+len(memory)+sum(len(x['samples']) for x in rates),timing_p50_ms=statistics.median(x['elapsed_ms'] for x in timing),timing_p95_ms=percentile([x['elapsed_ms'] for x in timing],.95),median_tree_cpu_ms=statistics.median(x['tree_cpu_ms'] for x in timing),median_sampled_peak_tree_RSS_bytes=statistics.median(x['memory']['sampled_peak_tree_rss_bytes'] for x in memory),median_serial_workflows_per_second=statistics.median(x['workflows_per_second'] for x in rates)))
                finally:
                    s.close()
            trials = cfg['timing_trials'] + cfg['memory_trials'] + cfg['throughput_batches'] * cfg['batch_size']
            require(sum(x['correct_workflows'] for x in summary)==len(profiles)*trials,'Capacity measurement incomplete')
    except Exception as error:
        report['fatal_error'] = repr(error)
        raise
    finally:
        server.shutdown()
        server.server_close()
        thread.join()
        report['inputs_unchanged'] = frozen()==before and all(hashlib.sha256(Path(n).read_bytes()).hexdigest()==d for n,d in pair.items())
        out = ROOT/(args.output or ('reports/latest/dom-capacity-benchmark.json' if args.measure else 'reports/latest/dom-capacity.json'))
        out.parent.mkdir(parents=True,exist_ok=True)
        out.write_text(json.dumps(report,indent=2)+'\n')
    require(report['inputs_unchanged'] and all(x['clean_exit'] for x in cleanup),'Capacity input/owned exit gate')
    print(dict(checks=len(rows),measured_correct=sum(x['correct_workflows'] for x in summary)),flush=True)


if __name__ == '__main__':
    main()
