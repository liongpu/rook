#!/usr/bin/env python3
"""Actual workflow/output recovery plus strict count/warmup/cleanup eligibility."""
import sys
sys.dont_write_bytecode=True
import copy,datetime,hashlib,json
from pathlib import Path
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures,require,inputs
from benchmark_reference_browsers import trial,summarize,ENGINES
R=Path(__file__).resolve().parents[1]
def main():
    require(len(sys.argv)==2,'Usage: check_reference_benchmark.py <rook>');binary=Path(sys.argv[1]).resolve();before=inputs(binary);fixtures=Fixtures();rows=[];task=next(x for x in json.loads((R/'benchmarks/tasks.json').read_text()) if x['name']=='inline-dom');graph=json.loads((R/'benchmarks/reference-task-resources.json').read_text())['tasks'][task['name']]
    def check(name,condition):require(condition,'Reference harness failed: '+name);rows.append(dict(name=name,correct=True))
    browser=ReferenceBrowser('rook',binary,fixtures.origin)
    try:
        wrong=copy.deepcopy(task);wrong['expected']=['wrong output'];bad=trial(browser,wrong,fixtures.origin,'timing',0,fixtures,graph);check('wrong-output-cannot-pass',not bad['correct'] and bad['status']=='semantic_mismatch');check('failed-output-keeps-latency-RPC-and-actual',bad['elapsed_ms']>0 and bad['rpc'] and 'actual' in bad and bad['request_bytes']>0)
        valid=trial(browser,task,fixtures.origin,'timing',1,fixtures,graph);check('fresh-navigation-recovers-after-mismatch',valid['correct'] and valid['HTTP_required_verified']);check('actual-inclusive-CPU-covered',valid['cpu_coverage'] and valid['tree_cpu_ms']>=0)
        missing=trial(browser,task,fixtures.origin,'timing',2,fixtures,[*graph,'owned-does-not-exist.js']);check('missing-resource-cannot-pass',not missing['correct'] and missing['status']=='required_HTTP_body_missing')
        valid=trial(browser,task,fixtures.origin,'memory',3,fixtures,graph);check('independent-whole-tree-RSS-track',valid['correct'] and valid['memory']['coverage_met'] and 'tree_cpu_ms' not in valid)
    finally:cleanup=browser.close();fixtures.close()
    check('owned-peer-cleanup',cleanup['clean_exit'])
    settings=dict(timing_trials=30,memory_trials=5,throughput_batches=5,batch_size=10);samples=[];batches=[];warmups=[];closed=[]
    # A controlled complete eligibility fixture verifies the decision algorithm;
    # these rows are never performance evidence. Native measurements above are
    # independent of the constructed timing values below.
    for engine in ENGINES:
        warmups.append(dict(engine=engine,task=task['name'],correct=True));closed.append(dict(engine=engine,task=task['name'],clean_exit=True,profile_removed=True))
        for index in range(30):samples.append(dict(engine=engine,task=task['name'],track='timing',correct=True,elapsed_ms=1,cpu_coverage=True,tree_cpu_ms=1,rpc=[]))
        for index in range(5):samples.append(dict(engine=engine,task=task['name'],track='memory',correct=True,memory=dict(coverage_met=True,sampled_peak_tree_rss_bytes=1)))
        for index in range(5):batches.append(dict(engine=engine,task=task['name'],correct=True,workflows_per_second=1,samples=[dict(correct=True)]*10))
    def eligible(s=samples,b=batches,c=closed,config=settings,frozen=True,w=warmups):return summarize([task],s,b,c,config,frozen,w)[1][task['name']]
    check('complete-contract-eligible',all(eligible().values()));check('source-drift-ineligible',not any(eligible(frozen=False).values()))
    changed=copy.deepcopy(warmups);changed[0]['correct']=False;check('failed-warmup-ineligible',not any(eligible(w=changed).values()))
    changed=copy.deepcopy(closed);changed[1]['clean_exit']=False;check('unclean-browser-ineligible',not any(eligible(c=changed).values()))
    changed=copy.deepcopy(samples);changed[0]['correct']=False;check('one-wrong-output-ineligible',not any(eligible(s=changed).values()))
    changed=copy.deepcopy(samples);changed[0]['cpu_coverage']=False;flags=eligible(s=changed);check('CPU-gap-excludes-CPU-only',not flags['CPU'] and flags['timing'] and flags['sampled_memory'])
    changed=copy.deepcopy(samples);next(x for x in changed if x['track']=='memory')['memory']['coverage_met']=False;flags=eligible(s=changed);check('RSS-gap-excludes-RSS-only',not flags['sampled_memory'] and flags['CPU'] and flags['timing'])
    check('missing-trial-ineligible',not any(eligible(s=samples[1:]).values()))
    check('smoke-counts-cannot-authorize-formal-comparison',not any(eligible(config=dict(timing_trials=2,memory_trials=1,throughput_batches=1,batch_size=2)).values()))
    require(inputs(binary)==before,'Reference harness inputs changed')
    report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Actual owned Rook wrong-output/resource/recovery/CPU/RSS checks plus constructed eligibility-decision tests. Constructed samples are unit fixtures only and never performance measurements.',**before,inputs_unchanged=True,results=rows)
    (R/'reports/latest/reference-benchmark-checks.json').write_text(json.dumps(report,indent=2)+'\n');print(str(len(rows))+' reference benchmark decision gates passed')
if __name__=='__main__':main()
