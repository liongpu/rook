#!/usr/bin/env python3
"""Equal-output cold version A/B at controlled HTTP response-header delays."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,hashlib,json,platform,socket,statistics,subprocess,threading,time,tomllib
from collections import Counter,defaultdict
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs,urlsplit
from benchmark_browsers import measure,percentile
R=Path(__file__).resolve().parents[1]
SOURCE='JSON.stringify([document.title,document.getElementById("status").textContent])'
EXPECTED=['Ready','Ready 20']
DELAYS=[0,25,100]
def require(ok,message):
    if not ok:raise RuntimeError(message)
def main():
    parser=argparse.ArgumentParser();parser.add_argument('--old',required=True);parser.add_argument('--new',required=True);parser.add_argument('--output',default='reports/latest/startup-benchmark.json');parser.add_argument('--baseline-record',default='reports/latest/validation.json');parser.add_argument('--redirects',type=int,choices=range(6),default=0)
    parser.add_argument('--keep-alive',action='store_true',help='Serve bounded responses over persistent HTTP/1.1')
    args=parser.parse_args()
    binaries={k:Path(p).resolve() for k,p in [('old',args.old),('new',args.new)]};require(binaries['old']!=binaries['new'],'Distinct retained/current pairs required')
    paths=[R/'Cargo.toml',R/'Cargo.lock',Path(__file__),R/'scripts/benchmark_browsers.py',R/'benchmarks/fixtures/inline-dom.html',R/'benchmarks/requirements.txt',R/'build/v8-artifacts.json',R/'build/reqwest-source.json']+sorted(p for d in ['crates','vendor'] for p in (R/d).rglob('*') if p.is_file())
    paths += [R/'scripts/prepare_v8_heap_sandbox.py', R/'build/v8-heap-sandbox.json',
              R/'build/v8-heap-probe.Cargo.lock', R/'build/v8-patches/page-backing-store-budget.patch']
    def pins():return dict(source_files_sha256={str(p.relative_to(R)):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths},executables_sha256={k:{n:hashlib.sha256((p.parent/n).read_bytes()).hexdigest() for n in ['rook','rook-worker']} for k,p in binaries.items()})
    before=pins()
    baseline_path=R/args.baseline_record
    baseline=json.loads(baseline_path.read_text())
    recorded=baseline.get('executables') or baseline.get('candidate') or baseline.get('builds', {}).get('strict')
    if isinstance(recorded,dict) and 'strict' in recorded:
        recorded=recorded['strict']
    require(isinstance(recorded,dict) and before['executables_sha256']['old']=={n:x['sha256'] for n,x in recorded.items()},'Old pair does not match retained validation')
    body=(R/'benchmarks/fixtures/inline-dom.html').read_bytes();capture=[];active={};lock=threading.Lock()
    class Handler(BaseHTTPRequestHandler):
        protocol_version='HTTP/1.1' if args.keep_alive else 'HTTP/1.0'
        def setup(self):
            super().setup()
            if args.keep_alive:
                self.connection.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
        def log_message(self,*args):pass
        def do_GET(self):
            parsed=urlsplit(self.path);delay=int(parse_qs(parsed.query)['delay'][0])
            left = 0 if parsed.path == '/document' else int(parsed.path.removeprefix('/redirect/'))
            require(delay in DELAYS and 0 <= left <= args.redirects,'Unexpected fixture request')
            with lock:label=dict(active,connected_from=self.client_address[1])
            if left:
                next_path = f'/redirect/{left-1}' if left>1 else '/document'
                location = f'{next_path}?delay={delay}'
                with lock:capture.append(dict(**label,delay_ms=delay,redirects_remaining=left,status=302,location=location))
                self.send_response(302);self.send_header('Location',location);self.send_header('Content-Length','0');self.end_headers()
                return
            require(parsed.path=='/document','Unexpected final path')
            started=time.perf_counter_ns();time.sleep(delay/1000);actual=(time.perf_counter_ns()-started)/1e6
            with lock:capture.append(dict(**label,delay_ms=delay,redirects_remaining=0,status=200,actual_header_wait_ms=actual,body_sha256=hashlib.sha256(body).hexdigest(),body_bytes=len(body)))
            self.send_response(200);self.send_header('Content-Type','text/html; charset=utf-8');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin='http://127.0.0.1:'+str(server.server_port);rows=[];warmups=[];batches=[]
    first_path = f'/redirect/{args.redirects}' if args.redirects else '/document'
    commands={str(delay):{k:[str(p),'open',origin+first_path+'?delay='+str(delay),'--eval',SOURCE,'--allow-loopback-origin',origin,'--result-only','--json'] for k,p in binaries.items()} for delay in DELAYS}
    def one(key,delay,track,trial,item=None):
        with lock:active.clear();active.update(engine=key,track=track,trial=trial,item=item)
        row=measure(commands[str(delay)][key],memory=track=='memory',expected_processes=2);row.update(engine=key,delay_ms=delay,track=track,trial=trial,item=item)
        try:
            payload=json.loads(row['stdout']);row['actual']=json.loads(payload['result']);row['correct']=row['exit_code']==0 and payload['ok'] and row['actual']==EXPECTED
        except (ValueError,KeyError,TypeError):row['correct']=False
        require(row['correct'],('Startup output mismatch',row));return row
    try:
        for delay in DELAYS:
            for key in binaries:warmups.append(one(key,delay,'warmup',0))
            for track,count in [('timing',30),('memory',5)]:
                for trial in range(count):
                    for key in (list(binaries) if trial%2==0 else list(reversed(binaries))):rows.append(one(key,delay,track,trial))
            for trial in range(5):
                for key in (list(binaries) if trial%2==0 else list(reversed(binaries))):
                    started=time.perf_counter_ns();samples=[one(key,delay,'throughput',trial,item) for item in range(10)];elapsed=(time.perf_counter_ns()-started)/1e6
                    batches.append(dict(engine=key,delay_ms=delay,trial=trial,correct=all(x['correct'] for x in samples),elapsed_ms=elapsed,workflows_per_second=10000/elapsed,samples=samples))
            print('Paired header delay',delay,'completed',flush=True)
    finally:server.shutdown();server.server_close();thread.join()
    after=pins();require(before==after,'Startup measurement inputs changed');summary=[]
    for delay in DELAYS:
        for key in binaries:
            selected=[x for x in rows if x['delay_ms']==delay and x['engine']==key];timing=[x for x in selected if x['track']=='timing'];memory=[x for x in selected if x['track']=='memory'];throughput=[x for x in batches if x['delay_ms']==delay and x['engine']==key]
            require(all(x['tree_sampling_coverage_met'] for x in memory),'Incomplete whole-tree memory coverage')
            summary.append(dict(engine=key,delay_ms=delay,correct_workflows=len(selected)+sum(len(b['samples']) for b in throughput),timing_trials=len(timing),memory_trials=len(memory),throughput_batches=len(throughput),timing_p50_ms=statistics.median(x['elapsed_ms'] for x in timing),timing_p95_ms=percentile([x['elapsed_ms'] for x in timing],.95),median_waited_tree_CPU_ms=statistics.median(1000*(x['wait4_user_s']+x['wait4_system_s']) for x in timing),median_sampled_peak_tree_RSS_bytes=statistics.median(x['sampled_peak_tree_rss_bytes'] for x in memory),memory_complete_tree_trials=sum(x['tree_sampling_coverage_met'] for x in memory),median_serial_workflows_per_second=statistics.median(x['workflows_per_second'] for x in throughput)))
    routes = defaultdict(list)
    connections = defaultdict(set)
    for request in capture:
        identity = tuple(request[k] for k in ('engine','delay_ms','track','trial','item'))
        routes[identity].append(request['redirects_remaining'])
        connections[identity].add(request['connected_from'])
    expected_route = list(range(args.redirects,-1,-1))
    require(len(routes)==516 and all(route==expected_route for route in routes.values()),'HTTP route differs from measured/warmup contract')
    report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Version A/B of cold CLI navigations to the same owned inline-DOM document, at equal controlled response-header delays. Same output, sandbox and request flags; separate timing/memory/serial-throughput tracks. This is not an Obscura, network/real-site or broad browser win.',host=platform.platform(),**before,inputs_unchanged=True,old_version=baseline.get('version'),new_version=tomllib.loads((R/'Cargo.toml').read_text())['workspace']['package']['version'],contract=dict(delays_ms=DELAYS,source=SOURCE,expected=EXPECTED,fixture='benchmarks/fixtures/inline-dom.html',timing_trials=30,memory_trials=5,throughput_batches=5,batch_size=10),commands=commands,warmups=warmups,summary=summary,samples=rows,throughput_batches=batches,http_capture=capture,notes=['One recorded untimed warmup per pair/delay, identical to both versions. Every formal trial, including outliers, is retained. Alternating order per timing/memory trial and throughput batch.','Each workflow starts fresh broker and OS-sandboxed worker processes, downloads and executes the same complete inline DOM script, validates output, and reaps the worker. No persistent process pool or isolation bypass.','wait4 includes waited descendants on this host, checked separately by the accounting probe. RSS is sampled summed process-tree RSS, not physical footprint/PSS or a hard peak. Memory polling is outside timing/throughput.','Serial throughput includes driver and output-validation overhead. Host is not isolated; no significance or isolated causal attribution. Controlled header wait is a fixture, not an internet performance claim.'])
    report['baseline_record']=dict(path=str(baseline_path),sha256=hashlib.sha256(baseline_path.read_bytes()).hexdigest(),source_commit=baseline.get('source_commit', baseline.get('source_git_base')))
    report['contract']['same_origin_redirects']=args.redirects
    report['contract']['http_version']=Handler.protocol_version
    report['tcp_connections_per_workflow']={
        key:dict(Counter(len(ports) for identity,ports in connections.items() if identity[0]==key))
        for key in binaries
    }
    output=R/args.output;output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(summary,indent=2))
if __name__=='__main__':main()
