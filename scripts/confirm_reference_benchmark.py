#!/usr/bin/env python3
"""Retain two complete independent reference runs, never pool/select trials."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,hashlib,json
from pathlib import Path
R=Path(__file__).resolve().parents[1]
def require(ok,message):
    if not ok:raise RuntimeError(message)
def main():
    p=argparse.ArgumentParser();p.add_argument('--previous',default='reports/latest/reference-browser-benchmark.json');p.add_argument('--new',default='target/reference-confirmation.json');p.add_argument('--output',default='reports/latest/reference-browser-benchmark.json');a=p.parse_args();raw_old=(R/a.previous).read_bytes();raw_new=(R/a.new).read_bytes();old=json.loads(raw_old);new=json.loads(raw_new)
    require('confirmation' not in old and 'confirmation' not in new and old['generated_utc']!=new['generated_utc'],'Exactly two independent raw runs required')
    for key in ['source_files_sha256','code_sha256','executables_sha256','contract','settings','host','cpu_backend']:require(old[key]==new[key],'Reference confirmation mismatch '+key)
    require(old['inputs_unchanged'] and new['inputs_unchanged'] and not old['discovery_only'] and not new['discovery_only'] and not old['fatal_error'] and not new['fatal_error'],'Incomplete reference run')
    require(new['settings']==dict(timing_trials=30,memory_trials=5,throughput_batches=5,batch_size=10),'Full reference counts required')
    for name,digest in {**new['source_files_sha256'],**new['code_sha256']}.items():
        path=Path(name);path=path if path.is_absolute() else R/path;require(hashlib.sha256(path.read_bytes()).hexdigest()==digest,'Current reference input drift '+str(path))
    differences={}
    for task in new['contract']['tasks']:
        name=task['name'];differences[name]={}
        for opponent in ['chrome','firefox']:
            metrics={}
            for metric,key,eligibility,higher in [('p50','timing_p50_ms','timing',False),('p95','timing_p95_ms','timing',False),('CPU','median_tree_cpu_ms','CPU',False),('RSS','median_sampled_peak_tree_rss_bytes','sampled_memory',False),('throughput','median_serial_workflows_per_second','serial_throughput',True)]:
                values=[]
                for run in [old,new]:
                    rows={x['engine']:x for x in run['summary'] if x['task']==name};valid=run['comparison_eligibility'][name][eligibility];r,o=rows['rook'][key],rows[opponent][key];values.append(dict(eligible=valid,rook=r,opponent=o,rook_better=bool(valid and (r>o if higher else r<o))))
                metrics[metric]=dict(runs=values,eligible_in_both=all(x['eligible'] for x in values),rook_better_in_both=all(x['rook_better'] for x in values))
            differences[name][opponent]=metrics
    new['confirmation']=dict(assembled_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Two independent complete frozen runs retained separately. No pooling, trial selection, statistical significance or browser-wide parity/superiority claim.',consolidator_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),previous_raw_sha256=hashlib.sha256(raw_old).hexdigest(),latest_raw_sha256=hashlib.sha256(raw_new).hexdigest(),tasks=differences,previous_run=old)
    (R/a.output).write_text(json.dumps(new,indent=2)+'\n');print('Two independent reference runs retained; shared metric coverage and both-run observations recorded')
if __name__=='__main__':main()
