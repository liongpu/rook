#!/usr/bin/env python3
"""Default-headless public automation comparison on all existing task contracts.

Task outputs/configuration are shared, not complete rendering/browser parity.
Rook MCP includes extra native snapshots; Chrome CDP/Firefox BiDi use different
payloads/transports. Record these costs, never label this raw JS engine speed.
"""
import sys
sys.dont_write_bytecode=True
import argparse,collections,datetime,json,platform,statistics,time
from pathlib import Path
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures,inputs,expression,CONFIG,require
from benchmark_browsers import percentile,probe_memory_sampler
from benchmark_warm_browsers import Memory
from tree_cpu import collect,delta,CpuCoverageError,backend
R=Path(__file__).resolve().parents[1]
ENGINES=['rook','chrome','firefox']
def workflow(browser,task,origin):
    browser.navigate(origin+'/'+task['fixture'])
    if task.get('wait_ms'):time.sleep(task['wait_ms']/1000)
    actual=json.loads(browser.evaluate(expression(task)));expected=dict(config=CONFIG,value=task['expected'])
    return dict(actual=actual,expected=expected,correct=actual==expected,status='completed' if actual==expected else 'semantic_mismatch')
def trial(browser,task,origin,track,index,fixtures=None,required=(),*,workflow_fn=workflow,memory_minimum=2):
    row=dict(engine=browser.engine,task=task['name'],track=track,trial=index,correct=False,status='not_run_after_transport_failure')
    if not browser.healthy:return row
    browser.metrics.clear();before=None;memory=Memory(browser.proc.pid,memory_minimum) if track=='memory' else None;http_before=fixtures.counts(browser.engine) if fixtures else {}
    if track=='timing':
        try:before=collect(browser.proc.pid)
        except Exception as error:row.update(cpu_coverage=False,cpu_error=repr(error))
    if memory:memory.thread.start()
    started=time.perf_counter_ns()
    try:row.update(workflow_fn(browser,task,origin))
    except Exception as error:row.update(status='transport_or_adapter_error',error=repr(error),timeout=isinstance(error,TimeoutError));browser.healthy=False
    finally:
        row.update(elapsed_ms=(time.perf_counter_ns()-started)/1e6,rpc=list(browser.metrics),request_bytes=sum(x['request_bytes'] for x in browser.metrics),response_bytes=sum(x['response_bytes'] for x in browser.metrics))
        if memory:row['memory']=memory.finish()
        if fixtures:
            after_http=fixtures.counts(browser.engine);counts={path:after_http.get('/'+path,0)-http_before.get('/'+path,0) for path in required};row.update(HTTP_transfers=counts,HTTP_required_verified=all(n>=1 for n in counts.values()) and bool(counts))
            if not row['HTTP_required_verified']:
                row['correct']=False
                if row['status']=='completed':row['status']='required_HTTP_body_missing'
    if before is not None:
        try:
            after=collect(browser.proc.pid);row.update(cpu_coverage=True,tree_cpu_ms=delta(before,after),cpu_before=before,cpu_after=after)
        except Exception as error:row.update(cpu_coverage=False,cpu_error=repr(error))
    return row
def summarize(tasks,rows,batches,cleanup,settings,unchanged,warmups):
    summary=[];eligibility={}
    for task in tasks:
        selected=[]
        for engine in ENGINES:
            data=[x for x in rows if x['engine']==engine and x['task']==task['name']];timing=[x for x in data if x['track']=='timing'];memory=[x for x in data if x['track']=='memory'];rates=[x for x in batches if x['engine']==engine and x['task']==task['name']];all_rows=data+[s for b in rates for s in b['samples']];valid_time=[x['elapsed_ms'] for x in timing if x.get('elapsed_ms') is not None];cpu=[x['tree_cpu_ms'] for x in timing if x.get('cpu_coverage')];rss=[x['memory']['sampled_peak_tree_rss_bytes'] for x in memory if x.get('memory',{}).get('coverage_met')]
            record=dict(engine=engine,task=task['name'],correct_workflows=sum(x['correct'] for x in all_rows),planned_workflows=settings['timing_trials']+settings['memory_trials']+settings['throughput_batches']*settings['batch_size'],output_eligible=all(x['correct'] for x in all_rows) and len(all_rows)==settings['timing_trials']+settings['memory_trials']+settings['throughput_batches']*settings['batch_size'],timing_trials=len(timing),timing_p50_ms=statistics.median(valid_time) if valid_time else None,timing_p95_ms=percentile(valid_time,.95) if valid_time else None,cpu_coverage_trials=len(cpu),median_tree_cpu_ms=statistics.median(cpu) if cpu else None,memory_trials=len(memory),memory_coverage_trials=len(rss),median_sampled_peak_tree_rss_bytes=statistics.median(rss) if rss else None,throughput_batches=len(rates),correct_throughput_batches=sum(x['correct'] for x in rates),median_serial_workflows_per_second=statistics.median(x['workflows_per_second'] for x in rates if x['correct']) if any(x['correct'] for x in rates) else None,median_timing_RPCs=statistics.median(len(x.get('rpc',[])) for x in timing) if timing else None,median_timing_request_bytes=statistics.median(x.get('request_bytes',0) for x in timing) if timing else None,median_timing_response_bytes=statistics.median(x.get('response_bytes',0) for x in timing) if timing else None)
            summary.append(record);selected.append(record)
        closed=all(x['clean_exit'] and x.get('profile_removed',True) for x in cleanup if x['task']==task['name']) and len([x for x in cleanup if x['task']==task['name']])==3
        prepared=[x for x in warmups if x['task']==task['name']];warm= len(prepared)==3 and all(x['correct'] for x in prepared)
        base=unchanged and closed and warm and all(x['output_eligible'] for x in selected)
        full_counts=settings==dict(timing_trials=30,memory_trials=5,throughput_batches=5,batch_size=10)
        eligibility[task['name']]=dict(timing=base and full_counts,CPU=base and full_counts and all(x['cpu_coverage_trials']==30 for x in selected),sampled_memory=base and full_counts and all(x['memory_coverage_trials']==5 for x in selected),serial_throughput=base and full_counts and all(x['correct_throughput_batches']==5 for x in selected))
    return summary,eligibility
def main():
    parser=argparse.ArgumentParser();parser.add_argument('--rook',required=True);parser.add_argument('--output',default='reports/latest/reference-browser-benchmark.json');parser.add_argument('--smoke',action='store_true');args=parser.parse_args();binary=Path(args.rook).resolve();tasks=json.loads((R/'benchmarks/tasks.json').read_text());settings=dict(timing_trials=2,memory_trials=1,throughput_batches=1,batch_size=2) if args.smoke else dict(timing_trials=30,memory_trials=5,throughput_batches=5,batch_size=10)
    before=inputs(binary);fixtures=Fixtures();probe=probe_memory_sampler();require(probe['verified'],'Continued descendant RSS discovery probe failed');rows=[];warmups=[];batches=[];metadata=[];cleanup=[];fatal=None;graph=json.loads((R/'benchmarks/reference-task-resources.json').read_text())['tasks']
    def progress(task,track,index,engine=None):
        value=dict(utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),output=args.output,task=task,track=track,index=index,engine=engine,recorded_trials=len(rows),recorded_batches=len(batches));path=R/'target/reference-progress.next';path.write_text(json.dumps(value)+'\n');path.replace(R/'target/reference-progress.json')
    try:
        for task_index,task in enumerate(tasks):
            browsers={}
            try:
                order=ENGINES[task_index%3:]+ENGINES[:task_index%3]
                for engine in order:
                    b=ReferenceBrowser(engine,binary,fixtures.origin);browsers[engine]=b;row=trial(b,task,fixtures.origin,'warmup',0,fixtures,graph[task['name']]);warmups.append(row);metadata.append(dict(engine=engine,task=task['name'],version=b.metadata,viewport=b.viewport,stderr_tail=b.client.stderr_tail.decode(errors='replace')))
                for track,count in [('timing',settings['timing_trials']),('memory',settings['memory_trials'])]:
                    for index in range(count):
                        order=ENGINES[(index+task_index)%3:]+ENGINES[:(index+task_index)%3]
                        for engine in order:rows.append(trial(browsers[engine],task,fixtures.origin,track,index,fixtures,graph[task['name']]))
                        progress(task['name'],track,index)
                for index in range(settings['throughput_batches']):
                    order=ENGINES[(index+task_index)%3:]+ENGINES[:(index+task_index)%3]
                    for engine in order:
                        started=time.perf_counter_ns();samples=[trial(browsers[engine],task,fixtures.origin,'throughput',item,fixtures,graph[task['name']]) for item in range(settings['batch_size'])];elapsed=(time.perf_counter_ns()-started)/1e6;correct=all(x['correct'] for x in samples);batches.append(dict(engine=engine,task=task['name'],trial=index,correct=correct,elapsed_ms=elapsed,workflows_per_second=len(samples)*1000/elapsed if correct else None,samples=samples))
                        progress(task['name'],'throughput',index,engine)
            finally:
                for engine,b in browsers.items():
                    try:cleanup.append(dict(engine=engine,task=task['name'],**b.close()))
                    except Exception as error:cleanup.append(dict(engine=engine,task=task['name'],clean_exit=False,error=repr(error)))
            print(task['name'],'completed',flush=True)
    except BaseException as error:fatal=repr(error)
    finally:fixtures.close()
    try:after=inputs(binary)
    except Exception as error:after=None;fatal=repr(error)
    summary,eligibility=summarize(tasks,rows,batches,cleanup,settings,before==after,warmups)
    # no-store response bodies and every declared resource must actually transfer
    # at least once per complete workflow, including the recorded warmup.
    per_engine=1+settings['timing_trials']+settings['memory_trials']+settings['throughput_batches']*settings['batch_size'];expected=collections.Counter()
    for task in tasks:
        for path in graph[task['name']]:expected['/'+path]+=per_engine
    observed={engine:fixtures.counts(engine) for engine in ENGINES};http_verified={engine:all(observed[engine].get(path,0)>=count for path,count in expected.items()) for engine in ENGINES}
    if not all(http_verified.values()):
        for flags in eligibility.values():
            for key in flags:flags[key]=False
    report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Warm fresh-document navigation and synchronous JSON-evaluate over public Rook MCP/Chrome CDP/Firefox BiDi. All27 fixture bodies (26 retained and one native clone task), task expressions, original fixed settle and common checked viewport. Task/config equivalence only; default browser rendering/history/site isolation differ, no pixel/parity/security or raw-engine-speed claim.',host=platform.platform(),**before,inputs_unchanged=before==after,discovery_only=args.smoke,contract=dict(tasks=tasks,viewport=CONFIG,evaluation='identical JSON wrapper, indirect evaluation of the unmodified task expression, synchronous completion; no promise awaiting',HTTP_cache='Cache-Control: no-store on every fixture response',minimum=dict(timing_trials=30,memory_trials=5,throughput_batches=5,batch_size=10)),settings=settings,memory_sampler_probe=probe,cpu_backend=dict(API='Darwin proc_pid_rusage flavor4, own+waited-child inclusive counters, stable bracketing',Mach_timebase=dict(zip(['numer','denom'],backend()[1]))),metadata=metadata,warmups=warmups,summary=summary,comparison_eligibility=eligibility,samples=rows,throughput_batches=batches,cleanup=cleanup,http_requests=fixtures.requests,expected_HTTP_path_counts=dict(expected),HTTP_minimum_transfers_verified=http_verified,notes=['One untimed full workflow per engine/profile; every warmup and formal trial, including outliers/failures, retained. Cyclic engine order rotates by profile/trial/batch. Fresh browser/profile per task; reused processes within that task, fresh document each navigation. No automatic transport retry or restart.','Timing includes public protocol round trips, document completion, original equal fixed settle and JSON/output checks. Chrome polls the new loader ID plus complete state; Firefox BiDi waits complete; Rook uses its native complete navigation. RPC counts and protocol JSON payload bytes are reported. WS framing overhead is excluded; CDP/MCP delimiters are included.','Rook returns additional native snapshots/metadata on navigate/evaluate, while CDP/BiDi differ in envelopes and extra readiness calls. These are configured end-to-end automation measurements, not equal wire work or a JS engine microbenchmark.','CPU is observed outside the latency timer. Inclusive snapshots retain reaped transient descendants and reject observed reap/inventory/PID races; finite collection spans, unreaped/escaped helpers and async work remain limits, not an atomic total or hard CPU quota.','RSS polling is separate from timing/throughput, sums all discovered owned descendants and continues discovery beyond the minimum. Shared pages may be counted multiple times and short peaks/processes missed; not PSS/physical footprint or a hard maximum.','Serial throughput includes driver IPC/validation, excludes browser setup and contains no CPU/RSS polling. No concurrency throughput claim. Common fixture server/driver CPU/RSS is outside engine process trees.','Mature browsers keep their default render/history/site-isolation work; only specific task outputs/configuration are shared. Default sandboxes are requested without disable flags; TLS validation is not relaxed. Launch settings/owned probes do not establish security equivalence, full render/browser parity or production readiness.','Nonisolated host, no fixed CPU governor. No significance, isolated causality or browser-wide superiority claim. Only common correct outputs with full counts, cleanup and coverage for each metric can support a scoped observation.'])
    report.update(fatal_error=fatal,required_dependency_graph='benchmarks/reference-task-resources.json',successful_full_body_HTTP_counts=observed)
    (R/args.output).write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(dict(correct={e:sum(x['correct_workflows'] for x in summary if x['engine']==e) for e in ENGINES},eligible={k:sum(x[k] for x in eligibility.values()) for k in ['timing','CPU','sampled_memory','serial_throughput']},HTTP=http_verified),indent=2));require(before==after,'Reference measurement inputs changed');require(fatal is None,'Reference measurement failed; raw partial report retained: '+str(fatal))
if __name__=='__main__':main()
