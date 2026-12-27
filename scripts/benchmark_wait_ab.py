#!/usr/bin/env python3
"""Interleaved cold wait A/B of two explicitly selected executable pairs."""
import argparse
import datetime
import functools
import hashlib
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
import json
from pathlib import Path
import platform
import statistics
import sys
import threading
sys.dont_write_bytecode=True
from benchmark_browsers import measure,percentile

ROOT=Path(__file__).resolve().parents[1]


def main():
    parser=argparse.ArgumentParser();parser.add_argument('--old',required=True);parser.add_argument('--new',default='artifacts/rook');parser.add_argument('--runs',type=int,default=30);args=parser.parse_args()
    assert 1<=args.runs<=100
    task=next(t for t in json.loads((ROOT/'benchmarks/tasks.json').read_text()) if t['name']=='timers-fixed-settle')
    assert task['wait_ms']==1000
    class Handler(SimpleHTTPRequestHandler):
        def log_message(self,*args):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(ROOT/'benchmarks/fixtures')))
    thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
    binaries={'old':Path(args.old).resolve(),'new':Path(args.new).resolve()};commands={name:[str(path),'open',origin+'/'+task['fixture'],'--eval',task['expression'],'--allow-loopback-origin',origin,'--result-only','--wait-ms','1000','--json'] for name,path in binaries.items()}
    if binaries['old']==binaries['new']:raise SystemExit('Select different old/new executable pairs')
    rows=[]
    try:
        for name in binaries:measure(commands[name])
        for index in range(args.runs):
            for name in (['old','new'] if index%2==0 else ['new','old']):
                row=measure(commands[name]);row.update(engine=name,trial=index)
                try:payload=json.loads(row['stdout']);row['actual']=json.loads(payload['result']);row['correct']=payload['ok'] and row['exit_code']==0 and row['actual']==task['expected']
                except (ValueError,KeyError,TypeError):row['correct']=False
                rows.append(row)
            if (index+1)%10==0:print(f'{index+1}/{args.runs} paired trials complete',flush=True)
    finally:server.shutdown();server.server_close();thread.join()
    summary={}
    for name in binaries:
        selected=[r for r in rows if r['engine']==name]
        summary[name]={'correct':sum(r['correct'] for r in selected),'trials':len(selected),'p50_ms':statistics.median(r['elapsed_ms'] for r in selected),'p95_ms':percentile([r['elapsed_ms'] for r in selected],.95),'median_wait4_cpu_ms':1000*statistics.median(r['wait4_user_s']+r['wait4_system_s'] for r in selected)}
    hashes={name:{part:hashlib.sha256((path.parent/part).read_bytes()).hexdigest() for part in ['rook','rook-worker']} for name,path in binaries.items()}
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'host':platform.platform(),'scope':'same owned timer fixture/output, fixed 1000 ms settle, cold process, interleaved version A/B; no RSS polling','cpu_accounting_probe':json.loads((ROOT/'reports/latest/cpu-accounting.json').read_text()) if (ROOT/'reports/latest/cpu-accounting.json').exists() else None,'cpu_caveat':'wait4 child user+system time; host probe verifies waited descendant aggregation. Rook reaps its worker; unjoined/external processes are not covered.','task':task,'commands':commands,'executables_sha256':hashes,'harness_sha256':hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),'summary':summary,'samples':rows}
    (ROOT/'reports/latest/wait-ab.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps(summary,indent=2))
    if not all(row['correct'] for row in rows):raise SystemExit(1)


if __name__=='__main__':main()
