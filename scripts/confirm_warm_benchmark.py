#!/usr/bin/env python3
"""Retain two independent frozen warm runs in one latest confirmation report."""
import argparse
import datetime
import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def require(condition, message):
    if not condition: raise SystemExit(message)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--previous',default='reports/latest/warm-browser-benchmark.json')
    parser.add_argument('--new',default='target/warm-confirmation.json')
    parser.add_argument('--output',default='reports/latest/warm-browser-benchmark.json')
    args = parser.parse_args()
    old_bytes=(ROOT/args.previous).read_bytes();new_bytes=(ROOT/args.new).read_bytes()
    old=json.loads(old_bytes);new=json.loads(new_bytes)
    require('confirmation' not in old and 'confirmation' not in new,'Use exactly two independent raw runs, not nested confirmations')
    require(old['generated_utc']!=new['generated_utc'],'Independent run timestamps required')
    require(old['inputs_unchanged'] and new['inputs_unchanged'],'Changed benchmark inputs')
    require(old['source_files_sha256']==new['source_files_sha256'] and old['executables_sha256']==new['executables_sha256'],'Confirmation must use identical source/harness/pairs')
    require(old['contract']==new['contract'] and old['host']==new['host'] and old['psutil']==new['psutil'],'Different host/contract/sampler version')
    require(old['minimum_measurement_counts_met'] and new['minimum_measurement_counts_met'],'Full trial counts required for confirmation')
    for key in ['runs','memory_runs','batches','batch_size']:require(old['settings'][key]==new['settings'][key],'Different measurement counts')
    for name,digest in new['source_files_sha256'].items():require(hashlib.sha256((ROOT/name).read_bytes()).hexdigest()==digest,'Current source differs: '+name)
    differences={}
    for profile in new['contract']['profiles']:
        name=profile['name'];comparisons={}
        for metric,key,higher in [('p50_latency','timing_p50_ms',False),('p95_latency','timing_p95_ms',False),('serial_throughput','median_serial_workflows_per_second',True)]:
            values=[]
            for run in [old,new]:
                rows={s['engine']:s for s in run['summary'] if s['profile']==name}
                valid=run['comparison_eligibility'][name]['serial_throughput' if higher else 'timing']
                a,b=rows['rook'][key],rows['obscura'][key]
                values.append({'eligible':valid,'rook':a,'obscura':b,'rook_delta_percent':100*(a/b-1) if valid else None})
            valid=all(v['eligible'] for v in values)
            better=valid and all((v['rook']>v['obscura'] if higher else v['rook']<v['obscura']) for v in values)
            worse=valid and all((v['rook']<v['obscura'] if higher else v['rook']>v['obscura']) for v in values)
            comparisons[metric]={'runs':values,'direction':'rook_better_both' if better else 'rook_worse_both' if worse else 'mixed_or_ineligible'}
        differences[name]=comparisons
    new['confirmation']={'assembled_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'two separate invocations, freshly started servers per profile in each run; all raw results retained here, no pooling or significance/causal/broad browser claim',
                         'consolidator_sha256':hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),'previous_raw_sha256':hashlib.sha256(old_bytes).hexdigest(),'latest_raw_sha256':hashlib.sha256(new_bytes).hexdigest(),
                         'profiles':differences,'previous_run':old}
    (ROOT/args.output).write_text(json.dumps(new,indent=2)+'\n')
    print(json.dumps(differences,indent=2))


if __name__=='__main__':main()
