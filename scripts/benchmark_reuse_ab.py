#!/usr/bin/env python3
"""Interleaved executable-pair A/B: equal cold outputs and warm AI round trips."""
import argparse
import datetime
import functools
import hashlib
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
import json
from pathlib import Path
import platform
import psutil
import select
import statistics
import subprocess
import sys
import threading
import tomllib
import time
sys.dont_write_bytecode=True
from benchmark_browsers import measure,percentile
ROOT=Path(__file__).resolve().parents[1]
HTML='<title>Warm API</title><p id=out>0</p><script>globalThis.counter=0</script>'
SOURCE='counter++;document.getElementById("out").textContent=String(counter);JSON.stringify({counter,text:document.getElementById("out").textContent})'
PROFILES=[{'name':'text-replace','source':SOURCE},{'name':'text-append','source':'counter++;document.getElementById("out").append(String(counter));JSON.stringify({counter,text:document.getElementById("out").textContent})'}]


class Agent:
    def __init__(self,binary):
        self.proc=subprocess.Popen([str(binary),'agent'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE);self.seq=0
        self.session=self.call('session.create')['session']
    def call(self,method,**params):
        self.seq+=1;self.proc.stdin.write((json.dumps({'id':self.seq,'method':method,'params':params})+'\n').encode());self.proc.stdin.flush()
        if not select.select([self.proc.stdout],[],[],10)[0]:raise RuntimeError('warm API timeout')
        reply=json.loads(self.proc.stdout.readline(512*1024));assert reply['id']==self.seq and reply['ok'],reply
        return reply['result']
    def close(self):
        try:
            if self.proc.poll() is None:self.call('session.close',session=self.session);self.proc.stdin.close();assert self.proc.wait(timeout=5)==0
        finally:
            if self.proc.poll() is None:self.proc.kill();self.proc.wait()


def main():
    parser=argparse.ArgumentParser();parser.add_argument('--old',required=True);parser.add_argument('--new',required=True);parser.add_argument('--baseline-record',default='reports/latest/validation.json');parser.add_argument('--output',default='reports/latest/reuse-ab.json');parser.add_argument('--runs',type=int,default=30);parser.add_argument('--operations',type=int,default=100);args=parser.parse_args()
    assert 1<=args.runs<=100 and 1<=args.operations<=500
    binaries={key:Path(path).resolve() for key,path in [('old',args.old),('new',args.new)]};assert binaries['old']!=binaries['new']
    tasks=[task for task in json.loads((ROOT/'benchmarks/tasks.json').read_text()) if task['name'] in ['static-extract','inline-dom','create-query-150-nodes','fill-click-events','dynamic-inline-ordered']]
    def inputs():
        paths=[ROOT/'Cargo.toml',ROOT/'Cargo.lock',Path(__file__),ROOT/'scripts/benchmark_browsers.py',ROOT/'benchmarks/tasks.json',ROOT/'build/html-entities.json',ROOT/'build/unicode-editing.json',ROOT/'scripts/generate_unicode_editing.py',ROOT/'crates/rook-dom/data/emoji-data.txt',ROOT/'crates/rook-dom/data/DerivedGeneralCategory.txt',ROOT/'licenses/UNICODE-LICENSE-V3.txt',ROOT/'licenses/unicode-segmentation-1.13.3-MIT.txt',ROOT/'scripts/generate_entities.py',ROOT/'scripts/build.sh',ROOT/'crates/rook-dom/data/entities.json']+sorted(p for p in (ROOT/'crates').rglob('*') if p.is_file() and p.suffix in ['.rs','.js','.toml'])+sorted(p for p in (ROOT/'benchmarks/fixtures').rglob('*') if p.is_file())
        paths+=sorted(p for p in (ROOT/'vendor').rglob('*') if p.is_file())+[ROOT/'build/reqwest-source.json',ROOT/'build/tls-fixtures.json',ROOT/'scripts/verify_reqwest.py']
        return {'executables_sha256':{key:{part:hashlib.sha256((binary.parent/part).read_bytes()).hexdigest() for part in ['rook','rook-worker']} for key,binary in binaries.items()},'source_files_sha256':{str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}}
    before=inputs();baseline=ROOT/args.baseline_record;baseline_bytes=baseline.read_bytes();old=json.loads(baseline_bytes)
    recorded=old['executables'];recorded=recorded.get('strict',recorded)
    assert before['executables_sha256']['old']=={key:value['sha256'] for key,value in recorded.items()},'Old pair does not match retained validated checkpoint'
    class Handler(SimpleHTTPRequestHandler):
        def log_message(self,*args):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(ROOT/'benchmarks/fixtures')));thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
    rows=[];warm=[];realms=[];idle=[];agents={};commands={}
    try:
        for task in tasks:
            commands[task['name']]={key:[str(binary),'open',origin+'/'+task['fixture'],'--eval',task['expression'],'--allow-loopback-origin',origin,'--result-only','--json'] for key,binary in binaries.items()}
            for key in binaries:measure(commands[task['name']][key])
            for trial in range(args.runs):
                for key in (['old','new'] if trial%2==0 else ['new','old']):
                    row=measure(commands[task['name']][key]);row.update(engine=key,task=task['name'],trial=trial)
                    payload=json.loads(row['stdout']);row['actual']=json.loads(payload['result']);row['correct']=row['exit_code']==0 and payload['ok'] and row['actual']==task['expected'];rows.append(row)
            print(task['name'],'paired cold trials complete',flush=True)
        for key,binary in binaries.items():agents[key]=Agent(binary)
        for profile in PROFILES:
            for trial in range(args.runs):
                for key in (['old','new'] if trial%2==0 else ['new','old']):
                    agent=agents[key];agent.call('load',session=agent.session,html=HTML);agent.call('evaluate',session=agent.session,source='0')
                    samples=[];actual=[];expected_text='0';start=time.perf_counter_ns()
                    for count in range(1,args.operations+1):
                        called=time.perf_counter_ns();payload=agent.call('evaluate',session=agent.session,source=profile['source']);samples.append((time.perf_counter_ns()-called)/1e6)
                        expected_text=expected_text+str(count) if profile['name']=='text-append' else str(count)
                        value=json.loads(payload['page']['result']);assert value=={'counter':count,'text':expected_text},value;actual.append(value)
                    elapsed=(time.perf_counter_ns()-start)/1e6
                    warm.append({'engine':key,'profile':profile['name'],'trial':trial,'operations':args.operations,'correct_operations':len(actual),'batch_elapsed_ms':elapsed,'operations_per_second':args.operations*1000/elapsed,'roundtrip_ms':samples,'last_output':actual[-1]})
        print('paired warm batches complete',flush=True)
        for trial in range(args.runs):
            for key in (['old','new'] if trial%2==0 else ['new','old']):
                agent=agents[key];started=time.perf_counter_ns()
                agent.call('load',session=agent.session,html=HTML)
                elapsed=(time.perf_counter_ns()-started)/1e6
                checked=agent.call('evaluate',session=agent.session,source='JSON.stringify([counter,document.getElementById("out").textContent])')
                actual=json.loads(checked['page']['result']);assert actual==[0,'0'],actual
                realms.append({'engine':key,'trial':trial,'elapsed_ms':elapsed,'correct':True,'actual':actual})
        # Settled idle topology observation, separate from every timing sample.
        # No network jobs or page timers in HTML; RSS here is diagnostic only.
        for key,agent in agents.items():
            parent=psutil.Process(agent.proc.pid)
            idle.append({'engine':key,'processes':[{'name':p.name(),'threads':p.num_threads(),'rss_bytes':p.memory_info().rss} for p in [parent,*parent.children(recursive=True)]]})
        print('paired realm recreation and idle thread observations complete',flush=True)
    finally:
        for agent in agents.values():agent.close()
        server.shutdown();server.server_close();thread.join()
    after=inputs();summary=[]
    for task in tasks:
        for key in binaries:
            data=[r for r in rows if r['engine']==key and r['task']==task['name']]
            summary.append({'task':task['name'],'engine':key,'correct':sum(r['correct'] for r in data),'trials':len(data),'p50_ms':statistics.median(r['elapsed_ms'] for r in data),'p95_ms':percentile([r['elapsed_ms'] for r in data],.95),'median_wait4_cpu_ms':1000*statistics.median(r['wait4_user_s']+r['wait4_system_s'] for r in data)})
    warm_summary={}
    for profile in PROFILES:
        warm_summary[profile['name']]={}
        for key in binaries:
            data=[r for r in warm if r['engine']==key and r['profile']==profile['name']];latencies=[x for r in data for x in r['roundtrip_ms']]
            warm_summary[profile['name']][key]={'batches':len(data),'correct_operations':sum(r['correct_operations'] for r in data),'p50_roundtrip_ms':statistics.median(latencies),'p95_roundtrip_ms':percentile(latencies,.95),'median_batch_operations_per_second':statistics.median(r['operations_per_second'] for r in data),'p50_batch_ms':statistics.median(r['batch_elapsed_ms'] for r in data),'p95_batch_ms':percentile([r['batch_elapsed_ms'] for r in data],.95)}
    realm_summary={}
    for key in binaries:
        data=[r for r in realms if r['engine']==key]
        realm_summary[key]={'correct':sum(r['correct'] for r in data),'trials':len(data),'p50_ms':statistics.median(r['elapsed_ms'] for r in data),'p95_ms':percentile([r['elapsed_ms'] for r in data],.95)}
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'host':platform.platform(),'scope':'version A/B only, five equal cold tasks and two serial warm public AI DOM profiles (replace text and append text) per round trip; no Obscura warm result or broad speed/memory win',**before,'inputs_unchanged':before==after,'old_validation_checkpoint':old.get('checkpoint_commit',old.get('git_commit')),'old_version':old['version'],'new_workspace_version':tomllib.loads((ROOT/'Cargo.toml').read_text())['workspace']['package']['version'],'tasks':tasks,'commands':commands,'warm_html':HTML,'warm_profiles':PROFILES,'runs':args.runs,'operations_per_warm_batch':args.operations,'notes':['Alternating order per trial/batch. Warm agents retain broker/worker processes, fresh realm per batch, load plus one warmup excluded.','Warm batch timer includes Python JSON IPC/output validation and serial driver overhead. No concurrent throughput, CPU or RSS claim for warm batches.','Individual operations in one batch are correlated. Host is not isolated; no statistical significance or causal attribution to one individual change claimed.','Cold CPU uses wait4; see host accounting probe. No RSS polling. Source, harness and both binary pairs fingerprinted before/after.'],'cold_summary':summary,'warm_summary':warm_summary,'cold_samples':rows,'warm_samples':warm}
    report.update(realm_recreate_html=HTML,realm_recreate_samples=realms,realm_recreate_summary=realm_summary,idle_topology=idle)
    report['baseline_record']={'path':str(baseline),'sha256':hashlib.sha256(baseline_bytes).hexdigest(),'source_commit':old.get('source_commit')}
    report['scope']+='; fresh realm load in reused warm workers; settled idle thread topology observation'
    report['notes']+=['Realm recreation times load round trip only, with output validation in a separate untimed evaluate. Already-warm worker; not cold V8 or page render time.','Idle topology is one settled observation per version, outside timing; not peak threads/RSS or hard OS CPU/RAM quotas. V8 background pool is a per-worker job-concurrency setting.']
    output=Path(args.output);output=output if output.is_absolute() else ROOT/output;output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(report,indent=2)+'\n');print(json.dumps({'cold':summary,'warm':warm_summary,'realm_recreate':realm_summary,'idle_topology':idle},indent=2));assert before==after and baseline.read_bytes()==baseline_bytes and all(r['correct'] for r in rows)


if __name__=='__main__':main()
