#!/usr/bin/env python3
"""Cold CLI task benchmark. Reports narrow scope and actual correctness failures.

Requires psutil==7.2.2. No external sites are load-tested. Rook retains its OS
sandbox. Obscura is the pinned upstream no-render CLI with its default process
boundary, explicitly a different isolation architecture.
"""
import argparse
import ctypes
import errno
import functools
import datetime
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys
import threading
import time
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import psutil

ROOT=Path(__file__).resolve().parents[1]


# Darwin SDK libproc.h: proc_listchildpids returns a PID count, not bytes.
# Query only descendants of the owned benchmark process; bounded buffers grow
# on truncation. This avoids a system-wide psutil PPID scan at every discovery.
_CHILD_PIDS=None
if sys.platform=='darwin':
    _LIBPROC=ctypes.CDLL('/usr/lib/libproc.dylib',use_errno=True)
    _CHILD_PIDS=_LIBPROC.proc_listchildpids
    _CHILD_PIDS.argtypes=[ctypes.c_int,ctypes.c_void_p,ctypes.c_int]
    _CHILD_PIDS.restype=ctypes.c_int


def descendants(pid):
    if _CHILD_PIDS is None:return psutil.Process(pid).children(recursive=True)
    queue=[pid];seen={pid};result=[]
    while queue:
        parent=queue.pop();capacity=32
        while True:
            buffer=(ctypes.c_int*capacity)();ctypes.set_errno(0)
            count=_CHILD_PIDS(parent,buffer,ctypes.sizeof(buffer));error=ctypes.get_errno()
            if count<0 or (count==0 and error not in [0,errno.ESRCH]):raise OSError(error,'child PID discovery failed')
            if count<capacity:break
            capacity*=2
            if capacity>4096:raise RuntimeError('descendant discovery capacity exceeded')
        for child in list(buffer)[:count]:
            if child<=0 or child in seen:continue
            try:
                item=psutil.Process(child)
                if item.ppid()!=parent:continue
            except psutil.Error:continue
            seen.add(child);queue.append(child);result.append(item)
            if len(seen)>4096:raise RuntimeError('descendant tree capacity exceeded')
    return result


def measure(command,timeout=5,memory=False,expected_processes=1):
    started=time.monotonic_ns()
    process=subprocess.Popen(command,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    stdout=[];stderr=[]
    def drain(pipe,storage):
        with pipe:storage.append(pipe.read(2*1024*1024+1))
    readers=[threading.Thread(target=drain,args=(process.stdout,stdout)),threading.Thread(target=drain,args=(process.stderr,stderr))]
    for reader in readers:reader.start()
    peak=0;samples=0;observed={};timed_out=False;discoveries=0;discovery_errors=[]
    if not memory:
        # No process-list scan or RSS polling on the timing path.
        def hard_kill():
            nonlocal timed_out
            timed_out=True
            try:
                for child in descendants(process.pid):
                    try:child.kill()
                    except psutil.Error:pass
            except (psutil.Error,OSError,RuntimeError):pass
            try:process.kill()
            except ProcessLookupError:pass
        timer=threading.Timer(timeout,hard_kill);timer.start()
        try:_,status,usage=os.wait4(process.pid,0)
        finally:timer.cancel();timer.join()
    else:
        root=psutil.Process(process.pid);known={process.pid:root};next_discovery=0.0
        while True:
            # Continue discovery after the expected minimum is met: an opaque
            # comparator may start helpers later. Cached PIDs retain RSS cadence.
            if len(known)<expected_processes or time.monotonic()>=next_discovery:
                discoveries+=1;next_discovery=time.monotonic()+.002
                try:
                    for item in descendants(process.pid):known[item.pid]=item
                except (psutil.Error,OSError,RuntimeError) as error:
                    if len(discovery_errors)<16:discovery_errors.append(str(error))
            rss=0
            for item in known.values():
                try:rss+=item.memory_info().rss;observed[item.pid]=item
                except psutil.Error:pass
            peak=max(peak,rss);samples+=1
            pid,status,usage=os.wait4(process.pid,os.WNOHANG)
            if pid:break
            if (time.monotonic_ns()-started)/1e9>timeout:
                timed_out=True
                for item in observed.values():
                    try:item.kill()
                    except psutil.Error:pass
                try:process.kill()
                except ProcessLookupError:pass
                _,status,usage=os.wait4(process.pid,0)
                break
            time.sleep(.0005)
    process.returncode=os.waitstatus_to_exitcode(status)
    for reader in readers:reader.join(timeout=2)
    elapsed=(time.monotonic_ns()-started)/1e6
    return {'elapsed_ms':elapsed,'sampled_peak_tree_rss_bytes':peak if memory else None,'rss_samples':samples,'expected_processes':expected_processes,'tree_sampling_coverage_met':bool(memory and not discovery_errors and len(observed)>=expected_processes),'track':'memory' if memory else 'timing',
            'wait4_user_s':usage.ru_utime,'wait4_system_s':usage.ru_stime,'wait4_maxrss_native_units':usage.ru_maxrss,'observed_processes':len(observed),'observed_pids':sorted(observed),'rss_discovery_scans':discoveries,'rss_discovery_errors':discovery_errors[:16],'rss_discovery_backend':'libproc proc_listchildpids' if _CHILD_PIDS else 'psutil recursive children',
            'exit_code':process.returncode,'timeout':timed_out,
            'stdout':(stdout[0] if stdout else b'').decode(errors='replace'),
            'stderr':(stderr[0] if stderr else b'').decode(errors='replace')}


def percentile(values,p):
    values=sorted(values);position=(len(values)-1)*p;low=int(position);high=min(low+1,len(values)-1)
    return values[low]+(values[high]-values[low])*(position-low)


def probe_memory_sampler():
    # Fork only owned children. The delayed forks occur after the expected
    # minimum (one root) is already met, testing continued recursive discovery.
    code="""import os,time
print(os.getpid(),flush=True)
time.sleep(.03)
child=os.fork()
if child==0:
 print(os.getpid(),flush=True);time.sleep(.03)
 grandchild=os.fork()
 if grandchild==0:
  print(os.getpid(),flush=True);data=bytearray(8*1024*1024);time.sleep(.12);os._exit(0)
 os.waitpid(grandchild,0);os._exit(0)
os.waitpid(child,0)
"""
    row=measure([sys.executable,'-c',code],memory=True,expected_processes=1)
    expected=sorted(int(line) for line in row['stdout'].splitlines())
    verified=len(expected)==3 and row['observed_pids']==expected and row['exit_code']==0 and not row['timeout']
    return {'scope':'owned delayed child/grandchild discovery beyond expected minimum; does not prove exact peaks/PSS or capture every short-lived process','verified':verified,'expected_pids':expected,'sample':row}


def main():
    parser=argparse.ArgumentParser();parser.add_argument('--rook',default='target/release/rook');parser.add_argument('--obscura',default='target/obscura-baseline/obscura');parser.add_argument('--runs',type=int,default=30);parser.add_argument('--output',default='reports/latest/browser-benchmark.json');args=parser.parse_args()
    if not 1<=args.runs<=100:raise SystemExit('runs must be 1..100')
    memory_probe=probe_memory_sampler()
    if not memory_probe['verified']:raise SystemExit('Memory sampler failed delayed descendant discovery probe')
    engines={'rook':str(Path(args.rook).resolve()),'obscura':str(Path(args.obscura).resolve())}
    tasks=json.loads((ROOT/'benchmarks/tasks.json').read_text())
    def inputs():
        return {'engine_sha256':{**{name:hashlib.sha256(Path(path).read_bytes()).hexdigest() for name,path in engines.items()},'rook-worker':hashlib.sha256(Path(engines['rook']).with_name('rook-worker').read_bytes()).hexdigest()},
                'tasks_sha256':hashlib.sha256((ROOT/'benchmarks/tasks.json').read_bytes()).hexdigest(),
                'fixtures_sha256':{name:hashlib.sha256((ROOT/'benchmarks/fixtures'/name).read_bytes()).hexdigest() for name in sorted({asset for task in tasks for asset in [task['fixture']]+task.get('assets',[])})},
                'source_files_sha256':{str(path.relative_to(ROOT)):hashlib.sha256(path.read_bytes()).hexdigest() for path in [ROOT/'Cargo.toml',ROOT/'Cargo.lock',ROOT/'scripts/benchmark_browsers.py',ROOT/'build/v8-artifacts.json',ROOT/'build/html-entities.json',ROOT/'build/unicode-editing.json',ROOT/'scripts/generate_unicode_editing.py',ROOT/'crates/rook-dom/data/emoji-data.txt',ROOT/'crates/rook-dom/data/DerivedGeneralCategory.txt',ROOT/'licenses/UNICODE-LICENSE-V3.txt',ROOT/'licenses/unicode-segmentation-1.13.3-MIT.txt',ROOT/'scripts/generate_entities.py',ROOT/'scripts/build.sh',ROOT/'crates/rook-dom/data/entities.json']+sorted(path for path in (ROOT/'crates').rglob('*') if path.is_file() and path.suffix in ['.rs','.js','.toml','.cc'])+sorted(path for path in (ROOT/'vendor').rglob('*') if path.is_file())+[ROOT/'build/reqwest-source.json',ROOT/'build/tls-fixtures.json',ROOT/'scripts/verify_reqwest.py']}}
    before=inputs()
    class Handler(SimpleHTTPRequestHandler):
        def log_message(self,*args):pass
    handler=functools.partial(Handler,directory=str(ROOT/'benchmarks/fixtures'))
    server=ThreadingHTTPServer(('127.0.0.1',0),handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
    origin=f'http://127.0.0.1:{server.server_port}'
    rows=[];commands={}
    try:
        for task in tasks:
            url=origin+'/'+task['fixture'];expression=task['expression']
            commands[task['name']]={
                'rook':[engines['rook'],'open',url,'--eval',expression,'--allow-loopback-origin',origin,'--result-only','--json'],
                'obscura':[engines['obscura'],'fetch',url,'--allow-private-network','--wait','0','--eval',expression,'--quiet']}
            if task.get('wait_ms',0):
                if task['wait_ms']%1000:raise ValueError('Obscura CLI requires integer-second wait; use a common representable settle interval')
                commands[task['name']]['rook'][-1:-1]=['--wait-ms',str(task['wait_ms'])]
                wait_index=commands[task['name']]['obscura'].index('--wait')+1
                commands[task['name']]['obscura'][wait_index]=str(task['wait_ms']//1000)
            # Preflight warms OS filesystem/code-sign caches, not browser state.
            # Every timed invocation below starts a fresh process/JS realm.
            for engine in engines:measure(commands[task['name']][engine])
            for index in range(args.runs+5):
                order=['rook','obscura'] if index%2==0 else ['obscura','rook']
                for engine in order:
                    row=measure(commands[task['name']][engine],memory=index>=args.runs,expected_processes=2 if engine=='rook' else 1);row.update(task=task['name'],engine=engine,trial=index)
                    try:
                        payload=json.loads(row['stdout'])
                        if engine=='rook':
                            if not payload['ok']:raise ValueError(payload.get('error'))
                            value=json.loads(payload['result'])
                        else:value=payload
                        row['correct']=row['exit_code']==0 and value==task['expected'];row['actual']=value
                    except (ValueError,TypeError,KeyError) as error:row['correct']=False;row['validation_error']=str(error)
                    rows.append(row)
            print(task['name'],'completed',flush=True)
    finally:server.shutdown();server.server_close();thread.join()
    cpu_path=ROOT/'reports/latest/cpu-accounting.json'
    cpu_probe=json.loads(cpu_path.read_text()) if cpu_path.exists() else None
    summary=[]
    for task in tasks:
        for engine in engines:
            selected=[row for row in rows if row['task']==task['name'] and row['engine']==engine]
            data=[row for row in selected if row['track']=='timing'];memory=[row for row in selected if row['track']=='memory']
            summary.append({'task':task['name'],'engine':engine,'successes':sum(row['correct'] for row in data),'trials':len(data),
                'memory_trials':len(memory),'memory_successes':sum(row['correct'] for row in memory),
                'p50_elapsed_ms':statistics.median(row['elapsed_ms'] for row in data),'p95_elapsed_ms':percentile([row['elapsed_ms'] for row in data],.95),
                'median_sampled_peak_tree_rss_bytes':statistics.median(row['sampled_peak_tree_rss_bytes'] for row in memory),
                'memory_complete_tree_trials':sum(row['tree_sampling_coverage_met'] for row in memory),'output_eligible':all(row['correct'] for row in selected),'memory_min_samples':min(row['rss_samples'] for row in memory),'memory_min_processes':min(row['observed_processes'] for row in memory),
                'median_wait4_cpu_s':statistics.median(row['wait4_user_s']+row['wait4_system_s'] for row in data)})
    after=inputs();unchanged=before==after
    hashes=before['engine_sha256']
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'source_git_base':subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip(),'source_worktree_dirty':bool(subprocess.check_output(['git','status','--porcelain'],cwd=ROOT,text=True).strip()),'scope':f'cold CLI, {len(tasks)} owned local HTML tasks including classic/module scripts, import maps/JSON modules, timers, Fetch, fragments/templates, DOM mutations, namespaces, entities and CSS cascade; UTF-8, computed CSS subset only, no layout/XHR; result-only extraction; timer/fetch tasks use equal 1000 ms fixed settle',
        'host':platform.platform(),'cpu_accounting_probe':cpu_probe,'memory_sampler_probe':memory_probe,'psutil':psutil.__version__,'timing_runs_per_engine_per_task':args.runs,'memory_runs_per_engine_per_task':5,'engine_sha256':hashes,'inputs_unchanged':unchanged,'tasks_sha256':before['tasks_sha256'],'inputs_after_if_changed':after if not unchanged else None,
        'obscura_artifact':json.loads((ROOT/'benchmarks/obscura-artifact.json').read_text()),
        'fixtures_sha256':before['fixtures_sha256'],
        'measurement_notes':['Rook keeps mandatory macOS OS-sandboxed JS worker; Obscura uses published default CLI boundaries. These are different isolation architectures.',
            'Each invocation is cold; filesystem/code-sign caches were preflighted. No warm session/throughput claim.',
            'Timing/CPU trials have no RSS sampler. Five separate memory trials cache child PIDs, continue recursive discovery at nominal 2 ms intervals and sample known processes at nominal 0.5 ms intervals; RSS is not PSS, shared pages may be counted twice and short-lived peaks missed.',
            'CPU fields are Unix wait4 child user/system time. See the included host probe for waited-descendant aggregation; Rook reaps its worker before exit. Unjoined/external processes are not covered.',
            'Correctness checked for every trial. Latency percentiles include failures; do not compare a failed task as a performance win.',
            f'{len(tasks)} fixtures do not establish broad real-world compatibility, standards conformance or browser/security superiority. Timer fixture uses the same explicit fixed 1000 ms settle for both engines.'],
        'commands':commands,'tasks':tasks,'source_files_sha256':before['source_files_sha256'],'summary':summary,'samples':rows}
    output=Path(args.output);output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    print(json.dumps(summary,indent=2))
    if not unchanged:raise SystemExit('Benchmark inputs changed during the run; recorded samples are ineligible')


if __name__=='__main__':main()
